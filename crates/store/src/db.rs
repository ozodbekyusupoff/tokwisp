use crate::{
    ensure_home, now_ms, private_dir, private_file, redact, Config, Event, Filter, Memory, Reach,
    Store, Usage,
};
use rusqlite::{
    config::DbConfig, named_params, params, Connection, OptionalExtension, Row, TransactionBehavior,
};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{Duration, Instant};

const DAY_MS: i64 = 86_400_000;
const OPEN_LIMIT: Duration = Duration::from_millis(200);
const WRITE_LIMIT: Duration = Duration::from_millis(1000);
const KINDS: [&str; 7] = [
    "decision",
    "task",
    "location",
    "preference",
    "constraint",
    "state",
    "error",
];

/// Every entry upgrades the schema by one version. Never edit a released entry, add a new one.
const MIGRATIONS: [&str; 2] = ["
CREATE TABLE originals (
  ref TEXT PRIMARY KEY, project TEXT NOT NULL, hash BLOB NOT NULL, data BLOB NOT NULL,
  created INTEGER NOT NULL, expires INTEGER NOT NULL);
CREATE INDEX originals_created ON originals (created);
CREATE TABLE events (
  id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, session TEXT NOT NULL, project TEXT NOT NULL,
  agent TEXT NOT NULL, model TEXT, source TEXT NOT NULL, tool TEXT NOT NULL, kind TEXT NOT NULL,
  mode TEXT NOT NULL, reach TEXT, original_tokens INTEGER NOT NULL, optimized_tokens INTEGER NOT NULL,
  overhead_tokens INTEGER NOT NULL, method TEXT NOT NULL, latency_us INTEGER NOT NULL,
  reference TEXT, techniques TEXT NOT NULL);
CREATE INDEX events_ts ON events (ts);
CREATE INDEX events_session ON events (session, ts);
CREATE TABLE usage (
  session TEXT NOT NULL, message_id TEXT NOT NULL, ts INTEGER NOT NULL, project TEXT NOT NULL,
  agent TEXT NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL, input INTEGER NOT NULL,
  output INTEGER NOT NULL, cache_read INTEGER NOT NULL, cache_write_5m INTEGER NOT NULL,
  cache_write_1h INTEGER NOT NULL, reasoning INTEGER, PRIMARY KEY (session, message_id)) WITHOUT ROWID;
CREATE INDEX usage_ts ON usage (ts);
CREATE INDEX usage_session ON usage (session, ts);
CREATE TABLE seen (
  session TEXT NOT NULL, key TEXT NOT NULL, hash TEXT NOT NULL, ref TEXT NOT NULL,
  ts INTEGER NOT NULL, PRIMARY KEY (session, key)) WITHOUT ROWID;
CREATE TABLE compactions (session TEXT NOT NULL, ts INTEGER NOT NULL);
CREATE INDEX compactions_session ON compactions (session);
CREATE TABLE memory (
  id INTEGER PRIMARY KEY, project TEXT NOT NULL, kind TEXT NOT NULL, text TEXT NOT NULL,
  created INTEGER NOT NULL, expires INTEGER, UNIQUE (project, kind, text));
", "
ALTER TABLE events ADD COLUMN call TEXT;
CREATE UNIQUE INDEX events_call ON events (session, call) WHERE call IS NOT NULL;
"];

const EVENT_COLUMNS: &str =
    "id, ts, session, project, agent, model, source, tool, kind, mode, reach,
  original_tokens, optimized_tokens, overhead_tokens, method, latency_us, reference, techniques";

/// An event without a model belongs to the model that answered next in its session, or else last.
/// `analytics` attributes money the same way.
const EVENT_FILTER: &str = "(:from IS NULL OR ts >= :from) AND (:to IS NULL OR ts <= :to)
  AND (:project IS NULL OR project = :project) AND (:agent IS NULL OR agent = :agent)
  AND (:session IS NULL OR session = :session)
  AND (:model IS NULL OR :model = COALESCE(model,
    (SELECT u.model FROM usage u WHERE u.session = events.session AND u.ts > events.ts
      ORDER BY u.ts, u.message_id LIMIT 1),
    (SELECT u.model FROM usage u WHERE u.session = events.session
      ORDER BY u.ts DESC, u.message_id DESC LIMIT 1)))";

fn text(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

fn busy(e: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked};
    matches!(e.sqlite_error_code(), Some(DatabaseBusy | DatabaseLocked))
}

fn event(r: &Row) -> rusqlite::Result<Event> {
    Ok(Event {
        id: r.get(0)?,
        ts: r.get(1)?,
        session: r.get(2)?,
        project: r.get(3)?,
        agent: r.get(4)?,
        model: r.get(5)?,
        source: r.get(6)?,
        tool: r.get(7)?,
        kind: r.get(8)?,
        mode: r.get(9)?,
        reach: match r.get::<_, Option<String>>(10)?.as_deref() {
            Some("model") => Some(Reach::Model),
            Some("printed") => Some(Reach::Printed),
            _ => None,
        },
        original_tokens: r.get(11)?,
        optimized_tokens: r.get(12)?,
        overhead_tokens: r.get(13)?,
        method: r.get(14)?,
        latency_us: r.get(15)?,
        reference: r.get(16)?,
        techniques: serde_json::from_str(&r.get::<_, String>(17)?).unwrap_or_default(),
        call: None,
    })
}

impl Store {
    pub fn open() -> Result<Self, String> {
        Self::open_at(&ensure_home()?.join("tokwisp.db"))
    }

    pub fn open_at(db: &Path) -> Result<Self, String> {
        if let Some(dir) = db.parent().filter(|d| !d.as_os_str().is_empty()) {
            private_dir(dir)?;
        }
        // Created by us and not by SQLite, so that it is never readable by others, not even briefly.
        // SQLite gives the -wal and -shm files the same permissions.
        match private_file().create_new(true).open(db) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(format!("{}: {e}", db.display()))
            }
            _ => {}
        }
        let start = Instant::now();
        let conn = Connection::open(db).map_err(text)?;
        loop {
            // Short waits: SQLite's own back-off sleeps up to 100 ms at a time, and switching to WAL
            // reports "busy" without waiting at all.
            match Self::prepare(&conn) {
                Ok(()) => break,
                Err(e) if busy(&e) && start.elapsed() < OPEN_LIMIT => {
                    std::thread::sleep(Duration::from_millis(3))
                }
                Err(e) => return Err(text(e)),
            }
        }
        let version = Self::version(&conn).map_err(text)?;
        if version > MIGRATIONS.len() {
            return Err(format!(
                "database: made by a newer TokWisp (schema {version}): run `tokwisp update`"
            ));
        }
        conn.busy_timeout(WRITE_LIMIT).map_err(text)?;
        Ok(Store {
            conn,
            path: db.to_path_buf(),
        })
    }

    fn version(c: &Connection) -> rusqlite::Result<usize> {
        c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .map(|v| v.max(0) as usize)
    }

    fn prepare(c: &Connection) -> rusqlite::Result<()> {
        c.busy_timeout(Duration::from_millis(10))?;
        // Hooks open and close all the time. Folding the log into the database at every close would
        // lock out the others; SQLite still does it whenever the log reaches 4 MB.
        c.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        c.pragma_update(None, "synchronous", "NORMAL")?;
        // Overwrites deleted rows, so that cleared originals and memories cannot be recovered.
        c.pragma_update_and_check(None, "secure_delete", "ON", |_| Ok(()))?;
        if Self::version(c)? >= MIGRATIONS.len() {
            return Ok(());
        }
        // Only has an effect before the first table exists.
        c.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        c.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
        let tx = rusqlite::Transaction::new_unchecked(c, TransactionBehavior::Immediate)?;
        // Another process may have done the work while this one waited for the lock.
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(Self::version(&tx)?) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", i as i64 + 1)?;
        }
        tx.commit()
    }

    /// All statements or none. Takes the write lock first, so it can wait instead of failing.
    pub(crate) fn write<T>(
        &self,
        f: impl FnOnce(&Connection) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(text)?;
        let out = f(&tx).map_err(text)?;
        tx.commit().map_err(text)?;
        Ok(out)
    }

    /// Stores an original (redacted if configured, zstd-compressed, content-addressed) and returns "tw_" + 10 base32 chars. Same content in the same project returns the same reference.
    pub fn put(&self, project: &str, text: &str, cfg: &Config) -> Result<String, String> {
        let redacted;
        let text = if cfg.redact {
            redacted = redact(text);
            &redacted
        } else {
            text
        };
        let mut hasher = Sha256::new();
        hasher.update(project);
        hasher.update([0]);
        hasher.update(text);
        let hash: [u8; 32] = hasher.finalize().into();
        let data = zstd::encode_all(text.as_bytes(), 3).map_err(|e| e.to_string())?;
        let now = now_ms();
        let expires = now + cfg.retention_days.max(1) as i64 * DAY_MS;
        // 50 bits per reference. If two originals ever share one, the next 50 bits of the hash decide.
        for part in hash.as_chunks::<7>().0 {
            let reference = reference(part);
            let stored = self.write(|c| {
                c.execute(
                    "INSERT INTO originals VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT (ref) DO UPDATE SET created = ?5, expires = ?6 WHERE hash = ?3",
                    params![reference, project, hash.as_slice(), data, now, expires],
                )
            })?;
            if stored == 1 {
                return Ok(reference);
            }
        }
        Err("no free reference".into())
    }

    /// None when unknown, expired, or owned by another project.
    pub fn get(&self, project: &str, reference: &str) -> Result<Option<String>, String> {
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT data FROM originals WHERE ref = ?1 AND project = ?2 AND expires > ?3",
                params![reference, project, now_ms()],
                |r| r.get(0),
            )
            .optional()
            .map_err(text)?;
        data.map(|d| {
            let bytes = zstd::decode_all(d.as_slice()).map_err(|e| format!("{reference}: {e}"))?;
            String::from_utf8(bytes).map_err(|e| format!("{reference}: {e}"))
        })
        .transpose()
    }

    /// Returns the id. An event whose `call` this session already has is not added again; the id is that of the first.
    pub fn add_event(&self, e: &Event) -> Result<i64, String> {
        self.write(|c| insert_event(c, e))
    }

    /// Upsert by (session, message_id).
    pub fn add_usage(&self, usage: &[Usage]) -> Result<(), String> {
        self.write(|c| usage.iter().try_for_each(|u| insert_usage(c, u)))
    }

    /// Last content hash + reference this session saw for a key ("file:/abs/path", "cmd:<hash>").
    ///
    /// None as well when the referenced original is gone, because then nothing could be expanded.
    pub fn seen(&self, session: &str, key: &str) -> Result<Option<(String, String)>, String> {
        self.conn
            .query_row(
                "SELECT hash, ref FROM seen WHERE session = ?1 AND key = ?2 AND (ref = '' OR EXISTS
                   (SELECT 1 FROM originals o WHERE o.ref = seen.ref AND o.expires > ?3))",
                params![session, key, now_ms()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(text)
    }

    pub fn mark_seen(
        &self,
        session: &str,
        key: &str,
        hash: &str,
        reference: &str,
    ) -> Result<(), String> {
        self.write(|c| {
            c.execute(
                "INSERT OR REPLACE INTO seen VALUES (?1, ?2, ?3, ?4, ?5)",
                params![session, key, hash, reference, now_ms()],
            )
        })
        .map(drop)
    }

    /// After a compaction or /clear the model no longer has what it saw.
    pub fn forget_seen(&self, session: &str) -> Result<(), String> {
        self.write(|c| {
            c.execute("DELETE FROM seen WHERE session = ?1", [session])?;
            // From here on earlier savings are no longer re-read; see `analytics`.
            c.execute(
                "INSERT INTO compactions VALUES (?1, ?2)",
                params![session, now_ms()],
            )
        })
        .map(drop)
    }

    /// kind: decision | task | location | preference | constraint | state | error. Redacted before writing.
    ///
    /// Repeating a memory keeps its id and renews it. Redaction does not depend on `cfg.redact`.
    pub fn remember(
        &self,
        project: &str,
        kind: &str,
        memory: &str,
        cfg: &Config,
    ) -> Result<i64, String> {
        if !KINDS.contains(&kind) {
            return Err(format!(
                "kind \"{kind}\" is not one of {}",
                KINDS.join(", ")
            ));
        }
        let memory = redact(memory.trim());
        if memory.is_empty() {
            return Err("nothing to remember".into());
        }
        let now = now_ms();
        self.write(|c| {
            c.query_row(
                "INSERT INTO memory (project, kind, text, created, expires) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (project, kind, text) DO UPDATE SET created = ?4, expires = ?5 RETURNING id",
                params![project, kind, memory, now, now + cfg.memory_days.max(1) as i64 * DAY_MS],
                |r| r.get(0),
            )
        })
    }

    /// Newest first, or best match first when there is a query.
    pub fn recall(
        &self,
        project: &str,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Memory>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, kind, text, created, expires FROM memory
                 WHERE project = ?1 AND (expires IS NULL OR expires > ?2) ORDER BY created DESC, id DESC",
            )
            .map_err(text)?;
        let mut found: Vec<Memory> = stmt
            .query_map(params![project, now_ms()], |r| {
                Ok(Memory {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    text: r.get(2)?,
                    created: r.get(3)?,
                    expires: r.get(4)?,
                })
            })
            .and_then(Iterator::collect)
            .map_err(text)?;
        if let Some(query) = query.filter(|q| !q.trim().is_empty()) {
            found = rank(found, query);
        }
        found.truncate(limit);
        Ok(found)
    }

    pub fn forget(&self, project: &str, id: Option<i64>) -> Result<usize, String> {
        let n = self.write(|c| {
            c.execute(
                "DELETE FROM memory WHERE project = ?1 AND (?2 IS NULL OR id = ?2)",
                params![project, id],
            )
        })?;
        self.empty_log()?;
        Ok(n)
    }

    /// Newest first.
    pub fn events(&self, f: &Filter, limit: usize) -> Result<Vec<Event>, String> {
        let sql = format!("SELECT {EVENT_COLUMNS} FROM events WHERE {EVENT_FILTER} ORDER BY ts DESC, id DESC LIMIT :limit");
        let mut stmt = self.conn.prepare(&sql).map_err(text)?;
        stmt.query_map(
            named_params! {":from": f.from, ":to": f.to, ":project": f.project, ":agent": f.agent,
                ":session": f.session, ":model": f.model, ":limit": i64::try_from(limit).unwrap_or(i64::MAX)},
            event,
        )
        .and_then(Iterator::collect)
        .map_err(text)
    }

    /// Events in time order, each with its local calendar day.
    pub(crate) fn events_by_day(&self, f: &Filter) -> Result<Vec<(Event, String)>, String> {
        let sql = format!(
            "SELECT {EVENT_COLUMNS}, date(ts / 1000, 'unixepoch', 'localtime') FROM events WHERE {EVENT_FILTER} ORDER BY ts, id"
        );
        let mut stmt = self.conn.prepare(&sql).map_err(text)?;
        stmt.query_map(
            named_params! {":from": f.from, ":to": f.to, ":project": f.project, ":agent": f.agent,
            ":session": f.session, ":model": f.model},
            |r| {
                Ok((
                    event(r)?,
                    r.get::<_, Option<String>>(18)?.unwrap_or_default(),
                ))
            },
        )
        .and_then(Iterator::collect)
        .map_err(text)
    }

    /// Responses in time order. The end of the period, the project and the model are left to the caller:
    /// a response outside them can still re-read what an event inside them saved.
    pub(crate) fn usage_since(
        &self,
        from: Option<i64>,
        session: Option<&str>,
    ) -> Result<Vec<Usage>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT session, message_id, ts, project, agent, provider, model, input, output, cache_read,
                   cache_write_5m, cache_write_1h, reasoning FROM usage
                 WHERE ts >= ?1 AND (?2 IS NULL OR session = ?2) ORDER BY ts, session, message_id",
            )
            .map_err(text)?;
        stmt.query_map(params![from.unwrap_or(i64::MIN), session], |r| {
            Ok(Usage {
                session: r.get(0)?,
                message_id: r.get(1)?,
                ts: r.get(2)?,
                project: r.get(3)?,
                agent: r.get(4)?,
                provider: r.get(5)?,
                model: r.get(6)?,
                input: r.get(7)?,
                output: r.get(8)?,
                cache_read: r.get(9)?,
                cache_write_5m: r.get(10)?,
                cache_write_1h: r.get(11)?,
                reasoning: r.get(12)?,
            })
        })
        .and_then(Iterator::collect)
        .map_err(text)
    }

    pub(crate) fn compactions(&self) -> Result<Vec<(String, i64)>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT session, ts FROM compactions ORDER BY ts")
            .map_err(text)?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .and_then(Iterator::collect)
            .map_err(text)
    }

    /// Applies retention. Cheap; called at session start.
    pub fn sweep(&self, cfg: &Config) -> Result<(), String> {
        let now = now_ms();
        let oldest = now - cfg.retention_days.max(1) as i64 * DAY_MS;
        self.write(|c| {
            c.execute("DELETE FROM originals WHERE expires <= ?1 OR created < ?2", [now, oldest])?;
            c.execute("DELETE FROM memory WHERE expires <= ?1", [now])?;
            c.execute("DELETE FROM seen WHERE ts < ?1", [oldest])?;
            // Newest originals stay until the budget is used up, the rest goes.
            c.execute(
                "DELETE FROM originals WHERE ref IN (SELECT ref FROM (SELECT ref,
                   SUM(LENGTH(data)) OVER (ORDER BY created DESC, ref) AS total FROM originals) WHERE total > ?1)",
                [cfg.max_store_mb.max(1) as i64 * 1024 * 1024],
            )
        })?;
        self.shrink(256)
    }

    /// Gives up to `pages` free pages back to the disk; 0 means all.
    fn shrink(&self, pages: u32) -> Result<(), String> {
        let mut stmt = self
            .conn
            .prepare(&format!("PRAGMA incremental_vacuum({pages})"))
            .map_err(text)?;
        let mut rows = stmt.query([]).map_err(text)?;
        while rows.next().map_err(text)?.is_some() {}
        Ok(())
    }

    /// Deletes stored originals and what sessions have seen; returns the number of originals.
    pub fn clear_cache(&self, project: Option<&str>) -> Result<usize, String> {
        let n = self.write(|c| {
            let n = c.execute(
                "DELETE FROM originals WHERE ?1 IS NULL OR project = ?1",
                [project],
            )?;
            c.execute(
                "DELETE FROM seen WHERE ref NOT IN (SELECT ref FROM originals)",
                [],
            )?;
            Ok(n)
        })?;
        self.shrink(0)?;
        self.empty_log()?;
        Ok(n)
    }

    /// Deleted text must not live on in the write-ahead log.
    fn empty_log(&self) -> Result<(), String> {
        self.conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
            .map_err(text)
    }

    /// Deletes the memories of every project.
    pub fn clear_memory(&self) -> Result<usize, String> {
        let n = self.write(|c| c.execute("DELETE FROM memory", []))?;
        self.shrink(0)?;
        self.empty_log()?;
        Ok(n)
    }

    /// Deletes events and provider usage; returns the number of events.
    pub fn clear_analytics(&self) -> Result<usize, String> {
        let n = self.write(|c| {
            c.execute("DELETE FROM usage", [])?;
            c.execute("DELETE FROM compactions", [])?;
            c.execute("DELETE FROM events", [])
        })?;
        self.shrink(0)?;
        self.empty_log()?;
        Ok(n)
    }

    /// Deletes every row and vacuums.
    pub fn wipe(&self) -> Result<(), String> {
        self.write(|c| {
            c.execute_batch(
                "DELETE FROM originals; DELETE FROM events; DELETE FROM usage; DELETE FROM seen;
                 DELETE FROM compactions; DELETE FROM memory;",
            )
        })?;
        self.conn.execute_batch("VACUUM").map_err(text)?;
        self.empty_log()
    }

    /// Payload of `GET /api/privacy`.
    pub fn privacy(&self) -> Result<serde_json::Value, String> {
        let size = |suffix: &str| {
            let mut p = self.path.clone().into_os_string();
            p.push(suffix);
            std::fs::metadata(p).map_or(0, |m| m.len())
        };
        self.conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM originals), (SELECT COALESCE(SUM(LENGTH(data)), 0) FROM originals),
                   (SELECT COUNT(*) FROM memory), (SELECT MIN(t) FROM (SELECT MIN(created) t FROM originals
                     UNION ALL SELECT MIN(ts) FROM events UNION ALL SELECT MIN(ts) FROM usage
                     UNION ALL SELECT MIN(created) FROM memory))",
                [],
                |r| {
                    Ok(serde_json::json!({
                        "home": self.path.parent().unwrap_or(Path::new("")).to_string_lossy(),
                        "db_bytes": size("") + size("-wal"),
                        "references": r.get::<_, i64>(0)?,
                        "reference_bytes": r.get::<_, i64>(1)?,
                        "memories": r.get::<_, i64>(2)?,
                        "oldest": r.get::<_, Option<i64>>(3)?,
                    }))
                },
            )
            .map_err(text)
    }

    /// The demo database carries a mark of its own, so invented data is always labelled.
    pub(crate) fn is_demo(&self) -> Result<bool, String> {
        self.conn
            .pragma_query_value(None, "application_id", |r| r.get::<_, i32>(0))
            .map(|id| id == DEMO_ID)
            .map_err(text)
    }
}

pub(crate) const DEMO_ID: i32 = 0x7457_4445;

fn reference(bits: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let n = bits.iter().fold(0u64, |n, b| n << 8 | *b as u64);
    let digits = (0..10).map(|i| ALPHABET[(n >> (5 * i) & 31) as usize] as char);
    "tw_".chars().chain(digits).collect()
}

pub(crate) fn insert_event(c: &Connection, e: &Event) -> rusqlite::Result<i64> {
    let reach = e.reach.map(|r| match r {
        Reach::Model => "model",
        Reach::Printed => "printed",
    });
    let added = c.prepare_cached(
        "INSERT INTO events (ts, session, project, agent, model, source, tool, kind, mode, reach, original_tokens,
           optimized_tokens, overhead_tokens, method, latency_us, reference, techniques, call)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
         ON CONFLICT DO NOTHING RETURNING id",
    )?
    .query_row(params![
        if e.ts > 0 { e.ts } else { now_ms() },
        e.session,
        e.project,
        e.agent,
        e.model,
        e.source,
        redact(&e.tool),
        e.kind,
        e.mode,
        reach,
        e.original_tokens,
        e.optimized_tokens,
        e.overhead_tokens,
        e.method,
        e.latency_us,
        e.reference,
        serde_json::to_string(&e.techniques).unwrap_or_else(|_| "{}".into()),
        e.call,
    ], |r| r.get(0)).optional()?;
    match added {
        Some(id) => Ok(id),
        None => c.query_row(
            "SELECT id FROM events WHERE session = ?1 AND call = ?2",
            params![e.session, e.call],
            |r| r.get(0),
        ),
    }
}

pub(crate) fn insert_usage(c: &Connection, u: &Usage) -> rusqlite::Result<()> {
    c.prepare_cached("INSERT OR REPLACE INTO usage VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)")?
        .execute(params![
            u.session, u.message_id, u.ts, u.project, u.agent, u.provider, u.model, u.input, u.output,
            u.cache_read, u.cache_write_5m, u.cache_write_1h, u.reasoning
        ])
        .map(drop)
}

/// Rare query words weigh more, a whole word more than a part of one. Memories without any are left out.
fn rank(memories: Vec<Memory>, query: &str) -> Vec<Memory> {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect()
    };
    let docs: Vec<Vec<String>> = memories
        .iter()
        .map(|m| words(&format!("{} {}", m.kind, m.text)))
        .collect();
    let mut score = vec![0.0; docs.len()];
    for q in words(query) {
        let hits: Vec<f64> = docs
            .iter()
            .map(|d| {
                if d.contains(&q) {
                    1.0
                } else if q.chars().count() >= 3 && d.iter().any(|w| w.contains(&q)) {
                    0.5
                } else {
                    0.0
                }
            })
            .collect();
        let n = hits.iter().filter(|h| **h > 0.0).count() as f64;
        let weight = (1.0 + docs.len() as f64 / n.max(1.0)).ln();
        score
            .iter_mut()
            .zip(hits)
            .for_each(|(s, h)| *s += h * weight);
    }
    let mut ranked: Vec<(f64, Memory)> = score
        .into_iter()
        .zip(memories)
        .filter(|(s, _)| *s > 0.0)
        .collect();
    // Stable, so equally good matches stay newest first.
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.into_iter().map(|(_, m)| m).collect()
}
