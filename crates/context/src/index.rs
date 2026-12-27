//! Incremental index of one project in its own SQLite file.
use crate::graph::{Graph, Node};
use crate::syntax::{self, clip, parent_matches, qualified, range, slice_lines, symbol_lines};
use crate::{Hit, IndexStats, Lang, Symbol};
use rayon::prelude::*;
use rusqlite::{params, Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior};
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tokwisp_tokens::estimate;

/// Raise when the tables or anything derived from sources changes: old files are rebuilt.
const SCHEMA: i64 = 2;
const MAX_FILE: u64 = 1 << 20;
/// shortcut: files after this many are not indexed, so opening a home folder by mistake stays bounded.
const MAX_FILES: usize = 50_000;
/// Files parsed and written at a time, to bound memory.
const BATCH: usize = 256;
/// Longest wait for another process that builds the first index, and for one that refreshes an existing one.
const WAIT_FIRST: Duration = Duration::from_secs(60);
const WAIT_REFRESH: Duration = Duration::from_millis(1500);
const TABLES: &str = "
    CREATE TABLE files(
        id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
        hash INTEGER NOT NULL, indexed INTEGER NOT NULL, family TEXT, symbols INTEGER NOT NULL,
        modules TEXT NOT NULL, idents TEXT NOT NULL);
    CREATE TABLE symbols(
        id INTEGER PRIMARY KEY, file INTEGER NOT NULL, name TEXT NOT NULL, folded TEXT NOT NULL, kind TEXT NOT NULL,
        start INTEGER NOT NULL, end INTEGER NOT NULL, doc INTEGER NOT NULL, signature TEXT NOT NULL,
        parent TEXT, exported INTEGER NOT NULL, local INTEGER NOT NULL);
    CREATE INDEX symbols_folded ON symbols(folded);
    CREATE INDEX symbols_file ON symbols(file, start);
    CREATE VIRTUAL TABLE texts USING fts5(path, body, content='', contentless_delete=1,
        tokenize=\"unicode61 remove_diacritics 0 tokenchars '_'\");
    CREATE VIRTUAL TABLE names USING fts5(words, content='', contentless_delete=1,
        tokenize=\"unicode61 remove_diacritics 0 tokenchars '_'\");";

/// Incremental index of one project, kept in its own SQLite file. Honours .gitignore, skips binaries, huge and secret files.
pub struct Index {
    root: PathBuf,
    db: PathBuf,
    conn: RefCell<Connection>,
    stats: IndexStats,
    graph: OnceCell<Graph>,
}

struct Entry {
    path: String,
    size: i64,
    mtime: i64,
}

/// What one source file contributes to the index.
struct Record {
    hash: i64,
    /// None: binary, minified or unreadable.
    content: Option<Content>,
}

struct Content {
    family: Option<&'static str>,
    text: String,
    parsed: syntax::Parsed,
    idents: String,
}

impl Index {
    /// Opens the index and refreshes only files whose size or mtime changed.
    /// A missing, damaged or outdated index file is rebuilt.
    pub fn open(root: &Path, db: &Path) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|e| format!("{}: {e}", root.display()))?;
        if !root.is_dir() {
            return Err(format!("{}: not a directory", root.display()));
        }
        if let Some(dir) = db.parent().filter(|d| !d.as_os_str().is_empty()) {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let db = std::path::absolute(db).map_err(|e| e.to_string())?;
        let (conn, stats) =
            match connect(&db).and_then(|mut c| refresh(&mut c, &root, &db).map(|s| (c, s))) {
                Err(e) if damaged(&e) => rebuild(&root, &db)?,
                other => other.map_err(|e| e.to_string())?,
            };
        Ok(Index {
            root,
            db,
            conn: conn.into(),
            stats,
            graph: OnceCell::new(),
        })
    }

    pub fn stats(&self) -> IndexStats {
        self.stats
    }

    /// Runs a query; damage found on the way rebuilds the index once.
    fn query<T>(&self, f: impl Fn(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let first = f(&self.conn.borrow());
        match first {
            Err(e) if damaged(&e) => {
                *self.conn.borrow_mut() = rebuild(&self.root, &self.db)?.0;
                f(&self.conn.borrow()).map_err(|e| e.to_string())
            }
            other => other.map_err(|e| e.to_string()),
        }
    }

    fn source(&self, path: &str) -> Option<String> {
        source(&self.root, path)
    }

    /// Exact symbol names first, then names that start with or contain the words, then BM25 over the text.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>, String> {
        let words = query_words(query);
        let tokens: Vec<&str> = query
            .split(|c: char| !(c.is_alphanumeric() || "_.:#$".contains(c)))
            .map(|t| t.trim_matches(['.', ':']))
            .filter(|t| !t.is_empty())
            .take(24)
            .collect();
        if limit == 0 || (words.is_empty() && tokens.is_empty()) {
            return Ok(vec![]);
        }
        let ranked = self.ranked(&words)?;
        let mut found: BTreeMap<String, Vec<Window>> = BTreeMap::new();
        for (path, s, score) in self.symbol_hits(&tokens, &words, &ranked)? {
            let end = s.symbol.end.min(s.symbol.start + 4);
            let window = Window {
                start: s.symbol.start,
                end,
                score,
                symbol: Some(s.symbol.name),
            };
            found.entry(path).or_default().push(window);
        }
        let mut sources: HashMap<String, Option<String>> = HashMap::new();
        for (path, windows) in self.text_hits(query, &words, &ranked, &mut sources)? {
            found.entry(path).or_default().extend(windows);
        }
        let wants_tests = words
            .iter()
            .any(|w| matches!(w.as_str(), "test" | "spec" | "fixture"));
        let mut all: Vec<(String, Window)> = vec![];
        for (path, windows) in found {
            // Tests repeat the words of the code they test.
            let factor = if is_test(&path) && !wants_tests {
                0.7
            } else {
                1.0
            };
            all.extend(merge(windows).into_iter().map(|w| {
                (
                    path.clone(),
                    Window {
                        score: w.score * factor,
                        ..w
                    },
                )
            }));
        }
        all.sort_by(|a, b| {
            b.1.score
                .total_cmp(&a.1.score)
                .then_with(|| (&a.0, a.1.start).cmp(&(&b.0, b.1.start)))
        });
        let mut hits = vec![];
        for (path, mut w) in all {
            if hits.len() == limit {
                break;
            }
            let source = sources
                .entry(path.clone())
                .or_insert_with(|| self.source(&path));
            let Some(source) = source else { continue };
            let lines: Vec<&str> = source
                .lines()
                .skip(w.start - 1)
                .take(w.end + 1 - w.start)
                .collect();
            let filled = |l: &&str| !l.trim().is_empty();
            // None: the file changed after it was indexed.
            let (Some(first), Some(last)) = (
                lines.iter().position(filled),
                lines.iter().rposition(filled),
            ) else {
                continue;
            };
            (w.start, w.end) = (w.start + first, w.start + last);
            let text: Vec<String> = lines[first..=last]
                .iter()
                .map(|l| clip(l.trim_end(), 300))
                .collect();
            let text = text.join("\n");
            if w.symbol.is_none() {
                w.symbol = self
                    .enclosing(&path, w.start.midpoint(w.end))?
                    .map(|s| s.symbol.name);
            }
            hits.push(Hit {
                path: path.into(),
                line: w.start,
                end: w.end,
                score: w.score,
                text,
                symbol: w.symbol,
            });
        }
        Ok(hits)
    }

    /// Files by BM25 over path and text, and how telling each word is in this project.
    fn ranked(&self, words: &[String]) -> Result<Ranked, String> {
        if words.is_empty() {
            return Ok(Ranked::default());
        }
        let any = any_of(words, "");
        self.query(|c| {
            let mut q = c.prepare_cached(
                "SELECT f.path, -bm25(texts, 4.0, 1.0) AS score FROM texts JOIN files f ON f.id = texts.rowid
                 WHERE texts MATCH ?1 ORDER BY score DESC, f.path LIMIT 40",
            )?;
            let mut files: Vec<(String, f64)> = q.query_map([&any], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
            let top = files.first().map_or(1.0, |f| f.1.max(1e-9));
            files.iter_mut().for_each(|f| f.1 /= top);
            let total: f64 = c.query_row("SELECT count(*) FROM files WHERE indexed", [], |r| r.get(0))?;
            let mut q = c.prepare_cached("SELECT count(*) FROM texts WHERE texts MATCH ?1")?;
            let mut weights = vec![];
            for w in words {
                let n: f64 = q.query_row([any_of(std::slice::from_ref(w), "body: ")], |r| r.get(0))?;
                weights.push((1.0 + total / (1.0 + n)).ln());
            }
            let whole = weights.iter().sum::<f64>().max(1e-9);
            weights.iter_mut().for_each(|w| *w /= whole);
            Ok(Ranked { files, weights })
        })
    }

    fn symbol_hits(
        &self,
        tokens: &[&str],
        words: &[String],
        ranked: &Ranked,
    ) -> Result<Vec<(String, Stored, f64)>, String> {
        let prior: HashMap<&str, f64> = ranked.files.iter().map(|f| (f.0.as_str(), f.1)).collect();
        let mut best: HashMap<i64, (String, Stored, f64)> = HashMap::new();
        let mut add = |rows: Vec<(String, Stored)>, score: &dyn Fn(&str, &Stored) -> f64| {
            for (path, s) in rows {
                let score = score(&path, &s) - if s.local { 5.0 } else { 0.0 };
                let slot = best.entry(s.id).or_insert_with(|| (path, s, score));
                slot.2 = slot.2.max(score);
            }
        };
        for token in tokens {
            let (parent, name) = qualified(token);
            let folded = name.to_lowercase();
            // A plain word of a sentence is not a name: it only counts with the other words below.
            let strong = tokens.len() == 1
                || parent.is_some()
                || name.contains('_')
                || name.chars().skip(1).any(char::is_uppercase);
            if !strong {
                continue;
            }
            let exact = self.query(|c| select(c, "s.folded = ?1", params![folded]))?;
            add(exact, &|path, s| {
                let case = if s.symbol.name.trim_start_matches('#') == name {
                    100.0
                } else {
                    90.0
                };
                let outside = parent
                    .as_deref()
                    .is_some_and(|p| !owned_by(path, &s.symbol, p));
                case - if outside { 20.0 } else { 0.0 }
            });
            if folded.chars().count() >= 3 {
                let after = format!("{folded}\u{10FFFF}");
                let rows = self.query(|c| select(c, "s.folded > ?1 AND s.folded < ?2 ORDER BY length(s.folded), f.path, s.start LIMIT 200", params![folded, after]))?;
                add(rows, &|_, s| {
                    60.0 + 20.0 * folded.len() as f64 / s.symbol.name.len().max(1) as f64
                });
            }
        }
        if !words.is_empty() {
            let any = any_of(words, "");
            let paths =
                serde_json::to_string(&ranked.files.iter().map(|f| &f.0).collect::<Vec<_>>())
                    .map_err(|e| e.to_string())?;
            // The best names anywhere, and every matching name in the best files.
            let filter = "s.id IN (SELECT rowid FROM names WHERE names MATCH ?1 ORDER BY bm25(names), rowid LIMIT 400)
                OR (f.path IN (SELECT value FROM json_each(?2)) AND s.id IN (SELECT rowid FROM names WHERE names MATCH ?1))";
            let rows = self.query(|c| select(c, filter, params![any, paths]))?;
            add(rows, &|path, s| {
                let own = subwords(&s.symbol.name);
                let hit = |w: &String| own.iter().any(|o| o.starts_with(w.as_str()));
                let all = words.iter().all(hit);
                let asked: f64 = words
                    .iter()
                    .zip(&ranked.weights)
                    .filter(|(w, _)| hit(w))
                    .map(|(_, v)| v)
                    .sum();
                let used = own
                    .iter()
                    .filter(|o| words.iter().any(|w| o.starts_with(w.as_str())))
                    .count() as f64;
                let used = used / own.len().max(1) as f64;
                // In a longer query the file has to fit the other words.
                let file = if words.len() > 1 {
                    25.0 * prior.get(path).unwrap_or(&0.0)
                } else {
                    0.0
                };
                file + if all {
                    50.0 + 20.0 * used
                } else {
                    35.0 * asked + 10.0 * used * asked
                }
            });
        }
        let mut out: Vec<_> = best.into_values().collect();
        out.sort_by(|a, b| {
            b.2.total_cmp(&a.2).then_with(|| {
                (&a.0, a.1.symbol.start, a.1.id).cmp(&(&b.0, b.1.symbol.start, b.1.id))
            })
        });
        Ok(out)
    }

    fn text_hits(
        &self,
        query: &str,
        words: &[String],
        ranked: &Ranked,
        sources: &mut HashMap<String, Option<String>>,
    ) -> Result<Vec<(String, Vec<Window>)>, String> {
        let phrase = query.trim().to_lowercase();
        let phrase = (phrase.chars().count() >= 4).then_some(phrase);
        let mut out = vec![];
        for (path, prior) in ranked.files.iter().cloned() {
            let Some(source) = sources
                .entry(path.clone())
                .or_insert_with(|| self.source(&path))
                .as_deref()
            else {
                continue;
            };
            let count = source.lines().count();
            // (line, matched words, literal match)
            let mut lines: Vec<(usize, u32, bool)> = vec![];
            for (i, line) in source.lines().enumerate() {
                let mut mask = 0;
                for token in idents(line) {
                    for part in subwords(token) {
                        for (w, word) in words.iter().enumerate() {
                            mask |= u32::from(part.starts_with(word.as_str())) << w;
                        }
                    }
                }
                let literal = phrase
                    .as_deref()
                    .is_some_and(|p| line.to_lowercase().contains(p));
                if mask != 0 || literal {
                    lines.push((i + 1, mask, literal));
                }
            }
            // Only the path matches: its first lines stand for the file.
            if lines.is_empty() && count > 0 {
                lines.push((1, 0, false));
            }
            let weight = |mask: u32| {
                (0..words.len())
                    .filter(|w| mask >> w & 1 == 1)
                    .map(|w| ranked.weights[w])
                    .sum::<f64>()
            };
            let mut order: Vec<usize> = (0..lines.len()).collect();
            order.sort_by(|a, b| {
                let key = |i: usize| (lines[i].2, weight(lines[i].1));
                let (a_key, b_key) = (key(*a), key(*b));
                b_key
                    .0
                    .cmp(&a_key.0)
                    .then(b_key.1.total_cmp(&a_key.1))
                    .then(a.cmp(b))
            });
            let mut windows: Vec<Window> = vec![];
            for i in order {
                let (line, _, literal) = lines[i];
                if windows.len() == 3 || windows.iter().any(|w| w.start <= line && line <= w.end) {
                    if windows.len() == 3 {
                        break;
                    } else {
                        continue;
                    }
                }
                let (start, end) = (line.saturating_sub(2).max(1), (line + 2).min(count));
                let near = lines
                    .iter()
                    .filter(|l| l.0 >= start && l.0 <= end)
                    .fold(0, |m, l| m | l.1);
                let score = 45.0 * (0.4 * prior + 0.6 * weight(near));
                let score = if literal { score.max(48.0) } else { score };
                windows.push(Window {
                    start,
                    end,
                    score,
                    symbol: None,
                });
            }
            if !windows.is_empty() {
                out.push((path, windows));
            }
        }
        Ok(out)
    }

    /// Definitions of a symbol. `Class.method` narrows it to one owner.
    pub fn definitions(&self, name: &str) -> Result<Vec<(PathBuf, Symbol)>, String> {
        let (parent, short) = qualified(name);
        let mut rows = self.query(|c| select(c, "s.folded = ?1", params![short.to_lowercase()]))?;
        rows.retain(|(path, s)| {
            s.symbol.name.trim_start_matches('#') == short
                && parent
                    .as_deref()
                    .is_none_or(|p| owned_by(path, &s.symbol, p))
        });
        rows.sort_by(|(p, a), (q, b)| {
            (a.local, !a.symbol.exported, is_test(p), p, a.symbol.start).cmp(&(
                b.local,
                !b.symbol.exported,
                is_test(q),
                q,
                b.symbol.start,
            ))
        });
        Ok(rows
            .into_iter()
            .map(|(p, s)| (p.into(), s.symbol))
            .collect())
    }

    /// Lines that use a symbol, definition excluded. Matches whole identifiers; in parsed languages
    /// comments and strings do not count.
    pub fn references(&self, name: &str, limit: usize) -> Result<Vec<Hit>, String> {
        let name = qualified(name).1;
        if limit == 0 || idents(name).next() != Some(name) {
            return Ok(vec![]);
        }
        let quoted = format!("body: \"{}\"", name.to_lowercase());
        let mut files: Vec<(String, bool)> = self.query(|c| {
            let mut q = c.prepare_cached(
                "SELECT path, family IS NULL FROM files WHERE id IN (SELECT rowid FROM texts WHERE texts MATCH ?1)",
            )?;
            let rows = q.query_map([&quoted], |r| Ok((r.get(0)?, r.get(1)?)))?.collect();
            rows
        })?;
        files.sort_by(|a, b| (a.1, is_test(&a.0), &a.0).cmp(&(b.1, is_test(&b.0), &b.0)));
        let mut hits: Vec<Hit> = vec![];
        for batch in files.chunks(32) {
            // The connection stays on this thread; reading and parsing do not need it.
            let root = self.root.as_path();
            hits.par_extend(
                batch
                    .par_iter()
                    .flat_map_iter(|(path, _)| uses_in(root, path, name)),
            );
            if hits.len() >= limit {
                break;
            }
        }
        hits.truncate(limit);
        Ok(hits)
    }

    fn enclosing(&self, path: &str, line: usize) -> Result<Option<Stored>, String> {
        let filter = "f.path = ?1 AND s.local = 0 AND s.doc <= ?2 AND s.end >= ?2 ORDER BY s.end - s.start, s.start LIMIT 1";
        Ok(self
            .query(|c| select(c, filter, params![path, line as i64]))?
            .pop()
            .map(|(_, s)| s))
    }

    fn outline_of(&self, path: &str) -> Result<Vec<Symbol>, String> {
        let rows = self.query(|c| {
            select(
                c,
                "f.path = ?1 AND s.local = 0 ORDER BY s.start, s.id",
                params![path],
            )
        })?;
        Ok(rows.into_iter().map(|(_, s)| s.symbol).collect())
    }

    fn graph(&self) -> Result<&Graph, String> {
        if let Some(g) = self.graph.get() {
            return Ok(g);
        }
        let nodes = self.query(|c| {
            let mut nodes: Vec<Node> = vec![];
            let mut at: HashMap<i64, usize> = HashMap::new();
            let mut q = c.prepare("SELECT id, path, family, modules, idents FROM files WHERE family IS NOT NULL ORDER BY path")?;
            let mut rows = q.query([])?;
            while let Some(r) = rows.next()? {
                at.insert(r.get(0)?, nodes.len());
                nodes.push(Node { path: r.get(1)?, family: r.get(2)?, modules: r.get(3)?, idents: r.get(4)?, defs: vec![] });
            }
            let mut q = c.prepare("SELECT file, name FROM symbols WHERE local = 0 AND kind <> 'module' ORDER BY id")?;
            let mut rows = q.query([])?;
            while let Some(r) = rows.next()? {
                if let Some(i) = at.get(&r.get(0)?) {
                    nodes[*i].defs.push(r.get(1)?);
                }
            }
            Ok(nodes)
        })?;
        Ok(self.graph.get_or_init(|| Graph::new(nodes)))
    }

    /// Files ranked by how much the rest of the project depends on them, with key symbols, within a token budget.
    pub fn map(&self, budget_tokens: usize) -> Result<String, String> {
        let graph = self.graph()?;
        let mut order: Vec<usize> = (0..graph.nodes.len()).collect();
        order.sort_by(|a, b| graph.rank[*b].total_cmp(&graph.rank[*a]).then(a.cmp(b)));
        let mut parts = vec![format!(
            "{} files, {} symbols, most depended-on first",
            self.stats.files, self.stats.symbols
        )];
        // Leaves room for the closing "more files" line.
        let mut left = budget_tokens.saturating_sub(estimate(&parts[0]) + 12);
        let mut shown = 0;
        for i in &order {
            let path = &graph.nodes[*i].path;
            let mut symbols = self.outline_of(path)?;
            let uses = |s: &Symbol| graph.uses.get(&(*i, s.name.clone())).copied().unwrap_or(0);
            symbols.sort_by_key(|s| {
                (
                    std::cmp::Reverse(uses(s)),
                    !s.exported,
                    s.parent.is_some(),
                    s.start,
                )
            });
            // Fewer symbols when space runs out, then only the path.
            let block = [8, 3, 0].into_iter().find_map(|n| {
                let mut key: Vec<&Symbol> = symbols.iter().take(n).collect();
                key.sort_by_key(|s| s.start);
                let lines: Vec<String> = symbol_lines(key)
                    .iter()
                    .map(|l| format!("\n  {}", clip(l, 160)))
                    .collect();
                let block = format!("{path}{}", lines.concat());
                (estimate(&block) < left).then_some(block)
            });
            let Some(block) = block else { break };
            left -= estimate(&block) + 1;
            parts.push(block);
            shown += 1;
        }
        if order.is_empty() {
            let paths = self.query(|c| {
                let mut q =
                    c.prepare("SELECT path FROM files WHERE indexed ORDER BY path LIMIT 2000")?;
                let paths: rusqlite::Result<Vec<String>> = q.query_map([], |r| r.get(0))?.collect();
                paths
            })?;
            for path in paths {
                if estimate(&path) + 1 > left {
                    break;
                }
                left -= estimate(&path) + 1;
                parts.push(path);
            }
        }
        loop {
            let more = order.len() - shown.min(order.len());
            let tail = if more > 0 {
                format!("\n{more} more source files not shown")
            } else {
                String::new()
            };
            let text = parts.join("\n") + &tail;
            if estimate(&text) <= budget_tokens {
                return Ok(text);
            }
            if parts.pop().is_none() || parts.is_empty() {
                return Ok(String::new());
            }
            shown = shown.saturating_sub(1);
        }
    }

    /// Outline + the most relevant code for a task description, within a token budget.
    pub fn context(&self, task: &str, budget_tokens: usize) -> Result<String, String> {
        let hits = self.search(task, 60)?;
        let graph = self.graph()?;
        let mut scores: BTreeMap<String, f64> = BTreeMap::new();
        let mut seen: HashMap<&Path, usize> = HashMap::new();
        for h in &hits {
            let nth = seen.entry(&h.path).or_default();
            // Hits come best first: the best one counts whole, a few more support it.
            let share = match nth {
                0 => 1.0,
                1..=4 => 0.05,
                _ => 0.0,
            };
            *nth += 1;
            *scores
                .entry(h.path.to_string_lossy().into_owned())
                .or_default() += share * h.score;
        }
        for path in self.mentioned(task)? {
            *scores.entry(path).or_default() += 100.0;
        }
        if scores.is_empty() {
            let intro = "No file matches the task words. Project map:\n";
            let map = self.map(budget_tokens.saturating_sub(estimate(intro) + 1))?;
            let text = format!("{intro}{map}");
            return Ok(if estimate(&text) <= budget_tokens && !map.is_empty() {
                text
            } else {
                String::new()
            });
        }
        let mut seeds: Vec<(String, f64)> = scores.clone().into_iter().collect();
        seeds.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        // A link never adds to a score: a file that everything uses would beat the best matches.
        let mut linked: BTreeMap<&str, f64> = BTreeMap::new();
        for (path, score) in seeds.iter().take(6) {
            // What a file uses explains it better than what uses the file.
            for (near, share) in graph.neighbours(path) {
                let best = linked.entry(near).or_default();
                *best = best.max(0.35 * score * share);
            }
        }
        for (path, score) in linked {
            let own = scores.entry(path.to_string()).or_default();
            *own = own.max(score);
        }
        let mut files: Vec<(String, f64)> = scores.into_iter().collect();
        files.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let best = files[0].1;
        files.retain(|f| f.1 >= 0.2 * best);
        files.truncate(12);

        let words = query_words(task);
        let mut plan = Plan {
            files: files
                .into_iter()
                .map(|f| Section {
                    path: f.0,
                    ..Default::default()
                })
                .collect(),
        };
        // Outlines first, in rank order, within 40% of the budget.
        for i in 0..plan.files.len() {
            let symbols = self.outline_of(&plan.files[i].path)?;
            let mut order: Vec<&Symbol> = symbols.iter().collect();
            let relevant = |s: &Symbol| {
                subwords(&s.name)
                    .iter()
                    .filter(|o| words.iter().any(|w| o.starts_with(w.as_str())))
                    .count()
            };
            order.sort_by_key(|s| {
                (
                    std::cmp::Reverse(relevant(s)),
                    !s.exported,
                    s.parent.is_some(),
                    s.start,
                )
            });
            for keep in [if i < 3 { 30 } else { 12 }, 5, 0] {
                let mut key = order.iter().take(keep).copied().collect::<Vec<_>>();
                key.sort_by_key(|s| s.start);
                let lines: Vec<String> = symbol_lines(key).iter().map(|l| clip(l, 200)).collect();
                plan.files[i].outline = lines.join("\n");
                plan.files[i].hidden = symbols.len().saturating_sub(keep);
                plan.files[i].shown = true;
                if estimate(&plan.render()) <= budget_tokens.saturating_mul(2) / 5 {
                    break;
                }
                plan.files[i].shown = false;
            }
            if !plan.files[i].shown {
                plan.files.truncate(i.max(1));
                break;
            }
        }
        plan.files[0].shown = true;
        let mut left = budget_tokens.saturating_sub(estimate(&plan.render()));
        let enough = hits.first().map_or(0.0, |h| 0.4 * h.score);
        for h in hits.iter().filter(|h| h.score >= enough) {
            let path = h.path.to_string_lossy();
            let Some(i) = plan.files.iter().position(|f| f.path == path) else {
                continue;
            };
            // The whole symbol when it is small enough, else its beginning, else the lines around the match.
            let symbol = self.enclosing(&path, h.line.midpoint(h.end))?;
            let source = self.source(&path).unwrap_or_default();
            let mut bodies = vec![];
            if let Some(s) = symbol {
                let mut body =
                    |end, limit| bodies.push((s.doc, end, slice_lines(&source, s.doc, end), limit));
                body(s.symbol.end, left / 2);
                if h.symbol.as_ref() == Some(&s.symbol.name)
                    && s.symbol.end > s.symbol.start + 30
                    && h.line <= s.symbol.start
                {
                    body(s.symbol.start + 30, left / 3);
                }
            }
            bodies.push((h.line, h.end, h.text.clone(), left));
            for (mut start, mut end, mut text, limit) in bodies {
                if plan.files[i]
                    .code
                    .iter()
                    .any(|c| c.0 <= start && end <= c.1)
                {
                    break;
                }
                // Grow over the sections it overlaps, so that no line is shown twice.
                let within = (start, end);
                for c in &plan.files[i].code {
                    if start <= c.1 && c.0 <= end {
                        (start, end) = (start.min(c.0), end.max(c.1));
                    }
                }
                if (start, end) != within {
                    text = slice_lines(&source, start, end);
                }
                let cost =
                    estimate(&text) + estimate(&format!("[lines {}]", range(start, end))) + 2;
                if text.is_empty() || cost > limit {
                    continue;
                }
                let code = &mut plan.files[i].code;
                code.retain(|c| !(start <= c.0 && c.1 <= end));
                code.push((start, end, text));
                left -= cost;
                break;
            }
        }
        // Counting parts is not exactly additive: drop the last file's extras until the whole fits.
        loop {
            let text = plan.render();
            if estimate(&text) <= budget_tokens {
                return Ok(text);
            }
            let Some(last) = plan.files.last_mut() else {
                return Ok(String::new());
            };
            if last.code.pop().is_none() && std::mem::take(&mut last.outline).is_empty() {
                plan.files.pop();
            }
        }
    }

    /// Indexed files whose path or name is written in the text.
    fn mentioned(&self, text: &str) -> Result<Vec<String>, String> {
        let mut out = vec![];
        for word in text
            .split(|c: char| c.is_whitespace() || "\"'`(),;:<>".contains(c))
            .take(400)
        {
            let word = word
                .trim_start_matches("./")
                .trim_end_matches(['.', '?', '!'])
                .replace('\\', "/");
            if !word.contains('.') || word.len() < 4 {
                continue;
            }
            let tail = format!("/{word}");
            out.extend(self.query(|c| {
                let mut q = c.prepare_cached(
                    "SELECT path FROM files WHERE indexed AND (path = ?1 OR substr(path, -length(?2)) = ?2) ORDER BY path LIMIT 5",
                )?;
                let rows: rusqlite::Result<Vec<String>> = q.query_map([&word, &tail], |r| r.get(0))?.collect();
                rows
            })?);
        }
        out.sort();
        out.dedup();
        Ok(out)
    }
}

/// `Class.method`, or a name with the module or package it is in: `json.dumps`, `exec.Cmd.Wait`.
fn owned_by(path: &str, s: &Symbol, wanted: &str) -> bool {
    let parent = s.parent.as_deref();
    let module = path.rsplit_once('.').map_or(path, |p| p.0);
    let folder = path.rsplit_once('/').map_or("", |p| p.0);
    parent_matches(parent, wanted)
        || [module, folder].iter().any(|m| {
            let m = m.replace('/', ".");
            parent_matches(
                Some(&parent.map_or(m.clone(), |p| format!("{m}.{p}"))),
                wanted,
            )
        })
}

/// Source of an indexed file. Refuses anything that has become a link out of the project.
fn source(root: &Path, path: &str) -> Option<String> {
    if Path::new(path)
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return None;
    }
    let full = root
        .join(path)
        .canonicalize()
        .ok()
        .filter(|p| p.starts_with(root))?;
    let bytes = read(&full).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn uses_in(root: &Path, path: &str, name: &str) -> Vec<Hit> {
    let Some(source) = source(root, path) else {
        return vec![];
    };
    let parsed = syntax::parse(Path::new(path), &source);
    let mut lines: Vec<usize> = if parsed.lang.is_some() && !parsed.idents.is_empty() {
        let defined: HashSet<usize> = parsed.defs.iter().map(|d| d.name_at).collect();
        let uses = parsed
            .idents
            .iter()
            .filter(|i| source[i.at.clone()].trim_start_matches(['#', '$']) == name);
        uses.filter(|i| !defined.contains(&i.at.start))
            .map(|i| i.line)
            .collect()
    } else {
        source
            .lines()
            .enumerate()
            .filter(|(_, l)| idents(l).any(|i| i == name))
            .map(|(i, _)| i + 1)
            .collect()
    };
    lines.sort_unstable();
    lines.dedup();
    let all: Vec<&str> = source.lines().collect();
    let hit = |line: usize| {
        let text = clip(all.get(line - 1).unwrap_or(&"").trim(), 200);
        let around = parsed
            .defs
            .iter()
            .filter(|d| !d.local && d.symbol.start <= line && line <= d.symbol.end);
        let symbol = around
            .min_by_key(|d| d.symbol.end - d.symbol.start)
            .map(|d| d.symbol.name.clone());
        Hit {
            path: path.into(),
            line,
            end: line,
            score: 1.0,
            text,
            symbol,
        }
    };
    lines.into_iter().map(hit).collect()
}

#[derive(Default)]
struct Section {
    path: String,
    shown: bool,
    outline: String,
    hidden: usize,
    code: Vec<(usize, usize, String)>,
}

struct Plan {
    files: Vec<Section>,
}

impl Plan {
    fn render(&self) -> String {
        let mut out = String::new();
        for f in self.files.iter().filter(|f| f.shown) {
            if !out.is_empty() {
                out += "\n\n";
            }
            out += &format!("## {}", f.path);
            if !f.outline.is_empty() {
                out += &format!("\n{}", f.outline);
                if f.hidden > 0 {
                    out += &format!("\n({} more symbols)", f.hidden);
                }
            }
            let mut code: Vec<_> = f.code.iter().collect();
            code.sort();
            for (start, end, text) in code {
                out += &format!("\n[lines {}]\n{text}", range(*start, *end));
            }
        }
        out
    }
}

#[derive(Default)]
struct Ranked {
    /// Path and score, the best file has 1.
    files: Vec<(String, f64)>,
    /// One per word, 1 in total: rare words weigh more.
    weights: Vec<f64>,
}

struct Window {
    start: usize,
    end: usize,
    score: f64,
    symbol: Option<String>,
}

/// Joins windows that touch, unless the result would stop being a small one.
fn merge(mut windows: Vec<Window>) -> Vec<Window> {
    windows.sort_by_key(|w| (w.start, w.end));
    let mut out: Vec<Window> = vec![];
    for w in windows {
        match out.last_mut() {
            Some(last)
                if w.start <= last.end + 1 && (w.end <= last.end || w.end - last.start < 30) =>
            {
                last.end = last.end.max(w.end);
                if w.score > last.score || last.symbol.is_none() {
                    last.symbol = w.symbol.or(last.symbol.take());
                }
                last.score = last.score.max(w.score);
            }
            _ => out.push(w),
        }
    }
    out
}

pub(crate) fn is_test(path: &str) -> bool {
    path.split(['/', '.', '_', '-']).any(|p| {
        matches!(
            p,
            "test" | "tests" | "spec" | "__tests__" | "fixtures" | "testdata"
        )
    }) || path
        .split('/')
        .next_back()
        .is_some_and(|f| f.contains("Test."))
}

/// Maximal identifier-like runs of a text.
fn idents(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

/// Lowercase parts of an identifier: `parseHTTPUrl_v2` -> parse, http, url, v2.
fn subwords(ident: &str) -> Vec<String> {
    let mut out = vec![];
    for part in ident
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
    {
        let chars: Vec<(usize, char)> = part.char_indices().collect();
        let mut from = 0;
        for i in 1..chars.len() {
            let (before, c) = (chars[i - 1].1, chars[i].1);
            let next_lower = chars.get(i + 1).is_some_and(|n| n.1.is_lowercase());
            if c.is_uppercase() && (!before.is_uppercase() || next_lower) {
                out.push(part[from..chars[i].0].to_lowercase());
                from = chars[i].0;
            }
        }
        out.push(part[from..].to_lowercase());
    }
    out
}

const STOP_WORDS: &str = " a an and are as at be but by can do does for from has have how i if in into is it its me my \
    need not of on or our please should so that the their them then there these this to use using want was we what \
    when where which who why will with would you your ";

/// Search words of a query: subwords without filler, cut to a stem so `loading` also finds `load`.
fn query_words(query: &str) -> Vec<String> {
    let all: Vec<String> = idents(query).flat_map(subwords).collect();
    let mut words: Vec<String> = all
        .iter()
        .filter(|w| !STOP_WORDS.contains(&format!(" {w} ")))
        .map(|w| stem(w))
        .collect();
    if words.is_empty() {
        words = all;
    }
    let mut seen = HashSet::new();
    words.retain(|w| seen.insert(w.clone()));
    words.truncate(24);
    words
}

fn stem(word: &str) -> String {
    for (suffix, keep) in [("ing", 4), ("ies", 3), ("ed", 4), ("es", 4), ("s", 3)] {
        if let Some(s) = word.strip_suffix(suffix) {
            if s.chars().count() >= keep && !(suffix == "s" && s.ends_with('s')) {
                return s.to_string();
            }
        }
    }
    word.to_string()
}

/// FTS5 expression that matches any of the words as a prefix. Words are alphanumeric, so quoting is enough.
fn any_of(words: &[String], column: &str) -> String {
    let terms: Vec<String> = words
        .iter()
        // One or two letters as a prefix would match half of the vocabulary.
        .map(|w| {
            if w.chars().count() < 3 {
                format!("\"{w}\"")
            } else {
                format!("\"{w}\" *")
            }
        })
        .collect();
    format!("{column}({})", terms.join(" OR "))
}

struct Stored {
    id: i64,
    symbol: Symbol,
    doc: usize,
    local: bool,
}

fn select(
    c: &Connection,
    filter: &str,
    args: impl rusqlite::Params,
) -> rusqlite::Result<Vec<(String, Stored)>> {
    let mut q = c.prepare_cached(&format!(
        "SELECT f.path, s.id, s.name, s.kind, s.start, s.end, s.doc, s.signature, s.parent, s.exported, s.local
         FROM symbols s JOIN files f ON f.id = s.file WHERE {filter}"
    ))?;
    let line = |r: &Row, i| r.get::<_, i64>(i).map(|n| n.max(1) as usize);
    let rows = q.query_map(args, |r| {
        let symbol = Symbol {
            name: r.get(2)?,
            kind: r.get(3)?,
            start: line(r, 4)?,
            end: line(r, 5)?.max(line(r, 4)?),
            signature: r.get(7)?,
            parent: r.get(8)?,
            exported: r.get(9)?,
        };
        Ok((
            r.get(0)?,
            Stored {
                id: r.get(1)?,
                symbol,
                doc: line(r, 6)?,
                local: r.get(10)?,
            },
        ))
    })?;
    rows.collect()
}

fn damaged(e: &rusqlite::Error) -> bool {
    use rusqlite::Error::*;
    match e {
        SqliteFailure(e, message) => {
            matches!(e.code, ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
                // A table is missing or has other columns.
                || (e.code == ErrorCode::Unknown && message.as_deref().is_some_and(|m| m.starts_with("no such")))
        }
        SqlInputError { msg, .. } => msg.starts_with("no such"),
        InvalidColumnType(..) | IntegralValueOutOfRange(..) | FromSqlConversionFailure(..) => true,
        _ => false,
    }
}

fn connect(db: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(db)?;
    conn.busy_timeout(WAIT_FIRST)?;
    // Switching a new file to WAL reports "busy" at once, whatever the busy timeout says: SQLite never waits
    // while a connection that holds a read lock asks for the exclusive one.
    let start = Instant::now();
    loop {
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == ErrorCode::DatabaseBusy && start.elapsed() < WAIT_FIRST =>
            {
                std::thread::sleep(Duration::from_millis(3))
            }
            other => break other?,
        }
    }
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.set_prepared_statement_cache_capacity(64);
    Ok(conn)
}

/// Replaces a damaged index. The lock file keeps two processes from deleting each other's new one.
fn rebuild(root: &Path, db: &Path) -> Result<(Connection, IndexStats), String> {
    let side = |suffix: &str| {
        let mut name = db.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    let lock = fs::File::create(side(".lock")).map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    let healthy = |c: &Connection| {
        let check: rusqlite::Result<String> =
            c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0));
        check.is_ok_and(|r| r == "ok")
    };
    if let Ok(mut c) = connect(db) {
        if healthy(&c) {
            if let Ok(stats) = refresh(&mut c, root, db) {
                return Ok((c, stats));
            }
        }
    }
    for suffix in ["", "-wal", "-shm"] {
        match fs::remove_file(side(suffix)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{}: {e}", db.display()))
            }
            _ => {}
        }
    }
    let mut c = connect(db).map_err(|e| e.to_string())?;
    let stats = refresh(&mut c, root, db).map_err(|e| e.to_string())?;
    Ok((c, stats))
}

type Known = HashMap<String, (i64, i64, i64, i64)>;

fn known(c: &Connection) -> rusqlite::Result<Known> {
    let mut q = c.prepare("SELECT path, id, size, mtime, hash FROM files")?;
    let rows = q.query_map([], |r| {
        Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
    })?;
    rows.collect()
}

fn current(c: &Connection) -> rusqlite::Result<bool> {
    Ok(c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? == SCHEMA)
}

fn refresh(conn: &mut Connection, root: &Path, db: &Path) -> rusqlite::Result<IndexStats> {
    let disk = walk(root, db);
    let is_changed = |known: &Known, e: &Entry| {
        known
            .get(&e.path)
            .is_none_or(|k| (k.1, k.2) != (e.size, e.mtime))
    };
    let mut stats = IndexStats::default();
    let ready = current(conn)?;
    let before = if ready { known(conn)? } else { Known::new() };
    let stale = !ready || before.len() != disk.len() || disk.iter().any(|e| is_changed(&before, e));
    if stale {
        conn.busy_timeout(if ready { WAIT_REFRESH } else { WAIT_FIRST })?;
        match conn.transaction_with_behavior(TransactionBehavior::Immediate) {
            Ok(tx) => {
                if !current(&tx)? {
                    let old: Vec<String> = tx
                        .prepare("SELECT name FROM sqlite_master WHERE name IN ('files', 'symbols', 'texts', 'names')")?
                        .query_map([], |r| r.get(0))?
                        .collect::<Result<_, _>>()?;
                    for table in old {
                        tx.execute_batch(&format!("DROP TABLE {table}"))?;
                    }
                    tx.execute_batch(TABLES)?;
                    tx.pragma_update(None, "user_version", SCHEMA)?;
                }
                // Another process may have done the work while this one waited.
                let before = known(&tx)?;
                let changed: Vec<&Entry> = disk.iter().filter(|e| is_changed(&before, e)).collect();
                let present: HashSet<&str> = disk.iter().map(|e| e.path.as_str()).collect();
                for (path, k) in &before {
                    if !present.contains(path.as_str()) {
                        forget(&tx, k.0)?;
                        tx.prepare_cached("DELETE FROM files WHERE id = ?1")?
                            .execute([k.0])?;
                        stats.removed += 1;
                    }
                }
                // One batch is parsed while the one before it is written.
                std::thread::scope(|s| -> rusqlite::Result<()> {
                    let (send, records) = std::sync::mpsc::sync_channel::<Vec<Record>>(1);
                    let changed = &changed;
                    s.spawn(move || {
                        for batch in changed.chunks(BATCH) {
                            if send
                                .send(batch.par_iter().map(|e| analyse(root, &e.path)).collect())
                                .is_err()
                            {
                                break;
                            }
                        }
                    });
                    for (e, r) in changed.iter().zip(records.into_iter().flatten()) {
                        stats.updated += usize::from(store(&tx, e, r, before.get(&e.path))?);
                    }
                    Ok(())
                })?;
                tx.commit()?;
            }
            // Someone else is refreshing: slightly old answers beat a stalled agent.
            Err(rusqlite::Error::SqliteFailure(e, _))
                if ready && e.code == ErrorCode::DatabaseBusy => {}
            Err(e) => return Err(e),
        }
        conn.busy_timeout(WAIT_FIRST)?;
    }
    let totals = "SELECT count(*), coalesce(sum(symbols), 0) FROM files WHERE indexed";
    let (files, symbols): (i64, i64) =
        conn.query_row(totals, [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    (stats.files, stats.symbols) = (files as usize, symbols as usize);
    Ok(stats)
}

fn forget(c: &Connection, file: i64) -> rusqlite::Result<()> {
    c.prepare_cached("DELETE FROM names WHERE rowid IN (SELECT id FROM symbols WHERE file = ?1)")?
        .execute([file])?;
    c.prepare_cached("DELETE FROM symbols WHERE file = ?1")?
        .execute([file])?;
    c.prepare_cached("DELETE FROM texts WHERE rowid = ?1")?
        .execute([file])?;
    Ok(())
}

/// Returns false when only the timestamp was new.
fn store(
    c: &Connection,
    e: &Entry,
    r: Record,
    old: Option<&(i64, i64, i64, i64)>,
) -> rusqlite::Result<bool> {
    if let Some(k) = old {
        if k.3 == r.hash {
            c.prepare_cached("UPDATE files SET size = ?2, mtime = ?3 WHERE id = ?1")?
                .execute(params![k.0, e.size, e.mtime])?;
            return Ok(false);
        }
        forget(c, k.0)?;
    }
    let (family, symbols, modules, idents) = match &r.content {
        Some(x) => {
            let symbols = x.parsed.defs.iter().filter(|d| !d.local).count() as i64;
            (
                x.family,
                symbols,
                x.parsed.modules.join("\n"),
                x.idents.as_str(),
            )
        }
        None => (None, 0, String::new(), ""),
    };
    let file: i64 = c
        .prepare_cached(
            "INSERT INTO files(path, size, mtime, hash, indexed, family, symbols, modules, idents)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(path) DO UPDATE SET size = excluded.size, mtime = excluded.mtime, hash = excluded.hash,
                indexed = excluded.indexed, family = excluded.family, symbols = excluded.symbols,
                modules = excluded.modules, idents = excluded.idents
             RETURNING id",
        )?
        .query_row(
            params![e.path, e.size, e.mtime, r.hash, r.content.is_some(), family, symbols, modules, idents],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default();
    let Some(content) = r.content else {
        return Ok(true);
    };
    c.prepare_cached("INSERT INTO texts(rowid, path, body) VALUES(?1, ?2, ?3)")?
        .execute(params![file, search_text(&e.path), content.text])?;
    let mut symbol = c.prepare_cached(
        "INSERT INTO symbols(file, name, folded, kind, start, end, doc, signature, parent, exported, local)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    let mut name = c.prepare_cached("INSERT INTO names(rowid, words) VALUES(?1, ?2)")?;
    for d in &content.parsed.defs {
        let s = &d.symbol;
        let folded = s.name.trim_start_matches('#').to_lowercase();
        let (start, end, doc) = (s.start as i64, s.end as i64, d.doc as i64);
        symbol.execute(params![
            file,
            s.name,
            folded,
            s.kind,
            start,
            end,
            doc,
            s.signature,
            s.parent,
            s.exported,
            d.local
        ])?;
        name.execute(params![c.last_insert_rowid(), search_text(&s.name)])?;
    }
    Ok(true)
}

/// Every identifier whole and, when it has parts, split: `loadConfig` -> "loadconfig load config".
fn search_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3 / 2);
    for ident in idents(text) {
        let parts = subwords(ident);
        if parts.len() != 1 || parts[0].len() != ident.len() {
            out.extend(ident.chars().flat_map(char::to_lowercase));
            out.push(' ');
        }
        for p in parts {
            out += &p;
            out.push(' ');
        }
    }
    out
}

fn analyse(root: &Path, path: &str) -> Record {
    let Ok(bytes) = read(&root.join(path)) else {
        return Record {
            hash: 0,
            content: None,
        };
    };
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    let hash = hasher.finish() as i64;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return Record {
            hash,
            content: None,
        };
    }
    let source = String::from_utf8_lossy(&bytes);
    let lines = source.lines().count();
    // Minified or generated: very long lines on average.
    if source.len() > 5000 && source.len() / lines.max(1) > 300 {
        return Record {
            hash,
            content: None,
        };
    }
    let parsed = syntax::parse(Path::new(path), &source);
    let mut names: Vec<&str> = parsed
        .idents
        .iter()
        .map(|i| &source[i.at.clone()])
        .filter(|n| n.len() > 1)
        .collect();
    names.sort_unstable();
    names.dedup();
    let content = Content {
        family: parsed.lang.map(family),
        text: search_text(&source),
        idents: names.join("\n"),
        parsed,
    };
    Record {
        hash,
        content: Some(content),
    }
}

/// Languages that can use each other's symbols.
fn family(lang: Lang) -> &'static str {
    match lang {
        Lang::JavaScript | Lang::TypeScript | Lang::Tsx => "js",
        Lang::C | Lang::Cpp => "c",
        Lang::Python => "py",
        Lang::Rust => "rs",
        Lang::Go => "go",
        Lang::Java => "java",
        Lang::Php => "php",
    }
}

/// The size is checked again while reading: a file can grow after it was listed.
fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(std::io::Error::other("file too large"));
    }
    Ok(bytes)
}

/// Files worth indexing, sorted by path. Links are not followed, so nothing outside the root is reached.
fn walk(root: &Path, db: &Path) -> Vec<Entry> {
    // Opened folders can sit behind links: compare the index path the same way as the root.
    let db_dir = db
        .parent()
        .and_then(|d| d.canonicalize().ok())
        .unwrap_or_default();
    let db_name = db
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // Like git: rules above the repository do not count, and without a repository only the project's own do.
    let in_repo = root.ancestors().any(|d| d.join(".git").exists());
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .require_git(in_repo)
        .parents(in_repo)
        .follow_links(false)
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            e.depth() == 0
                || !(name.starts_with('.') && name != ".github"
                    || matches!(&*name, "node_modules" | "__pycache__"))
        })
        .build();
    let mut out = vec![];
    for e in walker.flatten() {
        if !e.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let name = e.file_name().to_string_lossy();
        let own = name.starts_with(&db_name) && e.path().parent() == Some(&db_dir);
        let Some(path) = e.path().strip_prefix(root).ok().and_then(Path::to_str) else {
            continue;
        };
        if own || is_secret(&name) || is_noise(&name) {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        if meta.len() > MAX_FILE {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i64);
        let path = if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path.to_string()
        };
        out.push(Entry {
            path,
            size: meta.len() as i64,
            mtime,
        });
        if out.len() == MAX_FILES {
            break;
        }
    }
    out
}

/// Files that usually hold credentials never enter the index.
fn is_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
    let data = matches!(
        ext,
        "" | "json"
            | "yml"
            | "yaml"
            | "toml"
            | "ini"
            | "cfg"
            | "conf"
            | "txt"
            | "xml"
            | "properties"
            | "env"
            | "csv"
    );
    name.starts_with(".env")
        || matches!(
            ext,
            "env"
                | "pem"
                | "key"
                | "p12"
                | "pfx"
                | "p8"
                | "jks"
                | "keystore"
                | "kdbx"
                | "ppk"
                | "asc"
                | "gpg"
                | "tfstate"
                | "tfvars"
        )
        || ((name.starts_with("id_") || name.contains(".env."))
            && syntax::language(Path::new(&name)).is_none())
        || matches!(
            &*name,
            ".netrc"
                | "_netrc"
                | ".npmrc"
                | ".pypirc"
                | ".pgpass"
                | ".htpasswd"
                | ".git-credentials"
        )
        || (data
            && [
                "credential",
                "secret",
                "service-account",
                "service_account",
                "serviceaccount",
            ]
            .iter()
            .any(|w| stem.contains(w)))
}

fn is_noise(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        &*name,
        "package-lock.json"
            | "npm-shrinkwrap.json"
            | "pnpm-lock.yaml"
            | "packages.lock.json"
            | "go.sum"
            | "gradle.lockfile"
    ) || [
        ".lock",
        ".lockb",
        ".map",
        ".min.js",
        ".min.mjs",
        ".min.css",
        ".bundle.js",
        ".svg",
    ]
    .iter()
    .any(|s| name.ends_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_identifiers() {
        assert_eq!(subwords("parseHTTPUrl_v2"), ["parse", "http", "url", "v2"]);
        assert_eq!(subwords("naïveÉtat"), ["naïve", "état"]);
        assert_eq!(search_text("loadConfig(x)"), "loadconfig load config x ");
        assert_eq!(query_words("where is the user loading?"), ["user", "load"]);
        assert_eq!(query_words("the"), ["the"]);
    }

    #[test]
    fn names_of_secret_files() {
        for n in [
            ".env",
            ".env.local",
            "prod.env",
            "a.pem",
            "id_rsa",
            "id_ed25519.pub",
            "credentials",
            "credentials.json",
            "client_secret.json",
            "id_rsa.bak",
            "id_ed25519_sk",
            "prod.env.local",
        ] {
            assert!(is_secret(n), "{n}");
        }
        for n in [
            "id_generator.py",
            "credentials.ts",
            "secrets.rs",
            "environment.ts",
            "keyboard.js",
            "app.env.ts",
        ] {
            assert!(!is_secret(n), "{n}");
        }
    }
}
