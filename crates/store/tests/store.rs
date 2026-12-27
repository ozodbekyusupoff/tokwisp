use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tokwisp_store::*;

struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tokwisp-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Tmp(dir)
    }
    fn db(&self) -> PathBuf {
        self.0.join("t.db")
    }
    fn store(&self) -> Store {
        Store::open_at(&self.db()).unwrap()
    }
    fn sql(&self, sql: &str) {
        rusqlite::Connection::open(self.db())
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn now() -> i64 {
    std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as i64
}
fn event(ts: i64, session: &str, original: i64, optimized: i64, overhead: i64) -> Event {
    Event {
        ts,
        session: session.into(),
        project: "p".into(),
        agent: "claude-code".into(),
        source: "hook".into(),
        tool: "Bash:npm test".into(),
        reach: Some(Reach::Model),
        original_tokens: original,
        optimized_tokens: optimized,
        overhead_tokens: overhead,
        method: "estimate".into(),
        latency_us: 2000,
        techniques: [("passed-tests".to_string(), original - optimized)].into(),
        ..Default::default()
    }
}
fn usage(ts: i64, session: &str, id: &str, model: &str) -> Usage {
    Usage {
        ts,
        session: session.into(),
        message_id: id.into(),
        project: "p".into(),
        agent: "claude-code".into(),
        provider: "x".into(),
        model: model.into(),
        input: 100,
        output: 10,
        cache_read: 300,
        cache_write_5m: 100,
        ..Default::default()
    }
}
fn prices() -> Pricing {
    Pricing {
        data: json!({"providers": {"x": {"models": {
            "m": {"input": 4.0, "output": 20.0, "cache_read": 0.5, "cache_write_5m": 5.0},
            "plain": {"input": 2.0, "output": 6.0}}}}}),
    }
}
fn close(v: &Value, want: f64) {
    assert!(
        v.as_f64().is_some_and(|v| (v - want).abs() < 1e-9),
        "{v} is not {want}"
    );
}

#[test]
fn originals_come_back_and_stay_in_their_project() {
    let t = Tmp::new("put");
    let (s, cfg) = (t.store(), Config::default());
    let text = "строка 1\nline 2\r\n\u{1f980}\0end".repeat(500);
    let r = s.put("a", &text, &cfg).unwrap();
    assert!(
        r.len() == 13
            && r.starts_with("tw_")
            && r[3..]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    );
    assert_eq!(s.put("a", &text, &cfg).unwrap(), r);
    assert_eq!(s.get("a", &r).unwrap().as_deref(), Some(text.as_str()));
    assert_eq!(s.get("b", &r).unwrap(), None);
    assert_ne!(s.put("b", &text, &cfg).unwrap(), r);
    assert_eq!(s.get("a", "tw_0000000000").unwrap(), None);
    assert_eq!(s.get("a", "' OR 1=1 --").unwrap(), None);
    let empty = s.put("a", "", &cfg).unwrap();
    assert_eq!(s.get("a", &empty).unwrap().as_deref(), Some(""));

    let secret = "DB_PASSWORD=hunter2";
    let hidden = s.put("a", secret, &cfg).unwrap();
    assert_eq!(
        s.get("a", &hidden).unwrap().unwrap(),
        "DB_PASSWORD=[redacted:password]"
    );
    let raw = s
        .put(
            "a",
            secret,
            &Config {
                redact: false,
                ..cfg
            },
        )
        .unwrap();
    assert_eq!(s.get("a", &raw).unwrap().unwrap(), secret);

    assert_eq!(s.clear_cache(Some("b")).unwrap(), 1);
    assert!(s.get("a", &r).unwrap().is_some());
    assert_eq!(s.clear_cache(None).unwrap(), 4);
    assert_eq!(s.get("a", &r).unwrap(), None);
}

#[test]
fn a_reference_collision_never_returns_the_wrong_text() {
    let t = Tmp::new("collision");
    let (s, cfg) = (t.store(), Config::default());
    let r = s.put("a", "first", &cfg).unwrap();
    t.sql("UPDATE originals SET hash = x'00'");
    let other = s.put("a", "first", &cfg).unwrap();
    assert_ne!(other, r);
    assert_eq!(s.get("a", &other).unwrap().unwrap(), "first");
}

#[test]
fn retention_by_age_and_size() {
    let t = Tmp::new("retention");
    let (s, cfg) = (
        t.store(),
        Config {
            max_store_mb: 1,
            ..Default::default()
        },
    );
    let old = s.put("a", "old", &cfg).unwrap();
    s.mark_seen("s", "file:/x", "h", &old).unwrap();
    assert_eq!(
        s.seen("s", "file:/x").unwrap(),
        Some(("h".into(), old.clone()))
    );
    t.sql("UPDATE originals SET expires = 1");
    assert_eq!(s.get("a", &old).unwrap(), None, "expired before any sweep");
    assert_eq!(
        s.seen("s", "file:/x").unwrap(),
        None,
        "nothing left to refer to"
    );
    s.sweep(&cfg).unwrap();
    assert_eq!(s.privacy().unwrap()["references"], 0);

    // A shorter retention also applies to what is already stored.
    let kept = s.put("a", "ten days", &cfg).unwrap();
    t.sql("UPDATE originals SET created = created - 10 * 86400000");
    s.sweep(&cfg).unwrap();
    assert!(s.get("a", &kept).unwrap().is_some());
    s.sweep(&Config {
        retention_days: 9,
        ..cfg.clone()
    })
    .unwrap();
    assert_eq!(s.get("a", &kept).unwrap(), None);

    // Incompressible, 300 KB each, limit 1 MB: the three newest stay.
    let mut x = 1u64;
    let refs: Vec<String> = (0..5)
        .map(|i| {
            let text: String = (0..400_000)
                .map(|_| {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                    (b'0' + (x >> 58) as u8) as char
                })
                .collect();
            let r = s
                .put(
                    "a",
                    &text,
                    &Config {
                        redact: false,
                        ..cfg.clone()
                    },
                )
                .unwrap();
            t.sql(&format!(
                "UPDATE originals SET created = created + {i} WHERE ref = '{r}'"
            ));
            r
        })
        .collect();
    s.sweep(&cfg).unwrap();
    let alive: Vec<bool> = refs
        .iter()
        .map(|r| s.get("a", r).unwrap().is_some())
        .collect();
    assert_eq!(alive, [false, false, true, true, true]);
    assert!(s.privacy().unwrap()["reference_bytes"].as_i64().unwrap() <= 1 << 20);
}

#[test]
fn seen_until_compaction() {
    let t = Tmp::new("seen");
    let s = t.store();
    s.mark_seen("s1", "cmd:1", "h1", "").unwrap();
    s.mark_seen("s2", "cmd:1", "h1", "").unwrap();
    s.mark_seen("s1", "cmd:1", "h2", "").unwrap();
    assert_eq!(
        s.seen("s1", "cmd:1").unwrap(),
        Some(("h2".into(), "".into()))
    );
    s.forget_seen("s1").unwrap();
    assert_eq!(s.seen("s1", "cmd:1").unwrap(), None);
    assert!(s.seen("s2", "cmd:1").unwrap().is_some());
}

#[test]
fn memory_ranks_expires_and_is_redacted() {
    let t = Tmp::new("memory");
    let (s, cfg) = (t.store(), Config::default());
    let a = s
        .remember("p", "decision", "Use Postgres for the orders service", &cfg)
        .unwrap();
    let b = s
        .remember(
            "p",
            "location",
            "Orders are parsed in src/orders/parse.rs",
            &cfg,
        )
        .unwrap();
    let c = s
        .remember("p", "preference", "Prefer small commits", &cfg)
        .unwrap();
    s.remember("other", "decision", "Use MySQL for orders", &cfg)
        .unwrap();
    assert_eq!(
        s.remember(
            "p",
            "decision",
            " Use Postgres for the orders service ",
            &cfg
        )
        .unwrap(),
        a
    );
    assert!(s.remember("p", "gossip", "x", &cfg).is_err());
    assert!(s.remember("p", "task", "  ", &cfg).is_err());

    let ids = |q: Option<&str>, n| {
        s.recall("p", q, n)
            .unwrap()
            .iter()
            .map(|m| m.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(None, 10).len(), 3);
    assert_eq!(ids(Some("postgres orders"), 10), [a, b]);
    assert_eq!(ids(Some("PARSE"), 10), [b]);
    assert_eq!(ids(Some("commit"), 10), [c], "part of a word");
    assert_eq!(ids(Some("kubernetes"), 10), [0i64; 0]);
    assert_eq!(ids(Some(" "), 2).len(), 2);

    let id = s
        .remember(
            "p",
            "state",
            "DB_PASSWORD=hunter2",
            &Config {
                redact: false,
                ..cfg.clone()
            },
        )
        .unwrap();
    assert!(!s
        .recall("p", None, 9)
        .unwrap()
        .iter()
        .any(|m| m.text.contains("hunter2")));
    assert_eq!(s.forget("other", Some(id)).unwrap(), 0);
    assert_eq!(s.forget("p", Some(id)).unwrap(), 1);
    t.sql(&format!("UPDATE memory SET expires = 1 WHERE id = {a}"));
    assert_eq!(ids(Some("postgres"), 10), [0i64; 0]);
    s.sweep(&cfg).unwrap();
    assert_eq!(s.privacy().unwrap()["memories"], 3);
    assert_eq!(s.forget("p", None).unwrap(), 2);
    assert_eq!(s.clear_memory().unwrap(), 1);
}

#[test]
fn empty_database_has_the_whole_shape() {
    let t = Tmp::new("empty");
    let s = t.store();
    let o = s.overview(&Filter::default(), &prices()).unwrap();
    let want = json!({"demo":false,
     "totals":{"original":0,"optimized":0,"overhead":0,"net":0,"percent":0.0,"events":0,"sessions":0,"expansions":0,
               "latency_ms_median":0.0,"latency_ms_p95":0.0,"exact_share":0.0,
               "reach":{"model":{"original":0,"net":0},"printed":{"original":0,"net":0}}},
     "usage":{"input":0,"output":0,"cache_read":0,"cache_write":0,"reasoning":null,"responses":0,"cache_hit_rate":null},
     "cost":{"currency":"USD","actual":null,"saved_first_pass":null,"saved_with_rereads":null,"baseline":null,"unpriced_models":[],"label":"API-equivalent estimate"},
     "daily":[],"techniques":[],"tools":[],"projects":[],"models":[]});
    assert_eq!(o, want);
    assert_eq!(
        s.sessions(&Filter::default(), &prices()).unwrap(),
        json!([])
    );
    assert_eq!(s.session("x", &prices()).unwrap(), Value::Null);
}

#[test]
fn money_follows_the_documented_formulas() {
    let t = Tmp::new("money");
    let s = t.store();
    let base = now() - 1_000_000;
    s.add_usage(&[usage(base, "s", "1", "m")]).unwrap();
    s.add_event(&event(base + 10, "s", 1000, 180, 20)).unwrap();
    s.add_usage(&[
        usage(base + 20, "s", "2", "m"),
        usage(base + 30, "s", "3", "m"),
    ])
    .unwrap();
    let o = s.overview(&Filter::default(), &prices()).unwrap();
    // net 800, cache write 5, cache read 0.5. Of the two responses after the event the first one is the first pass.
    let first = 800.0 * 5.0 / 1e6;
    let all = first + 800.0 * 0.5 / 1e6;
    let one = (100.0 * 4.0 + 10.0 * 20.0 + 300.0 * 0.5 + 100.0 * 5.0) / 1e6;
    close(&o["cost"]["saved_first_pass"], first);
    close(&o["cost"]["saved_with_rereads"], all);
    close(&o["cost"]["actual"], 3.0 * one);
    close(&o["cost"]["baseline"], 3.0 * one + all);
    close(&o["daily"][0]["saved_usd"], all);
    close(&o["models"][0]["saved_usd"], all);
    close(&o["models"][0]["actual_usd"], 3.0 * one);
    assert_eq!(o["models"][0]["model"], "m");
    assert_eq!(o["totals"]["net"], 800);
    assert_eq!(o["totals"]["overhead"], 20);
    close(&o["totals"]["percent"], 80.0);
    close(&o["usage"]["cache_hit_rate"], 900.0 / 1500.0);

    // Upsert: the final count of a streamed response replaces the first one.
    s.add_usage(&[Usage {
        output: 50,
        reasoning: Some(7),
        ..usage(base + 30, "s", "3", "m")
    }])
    .unwrap();
    let o = s.overview(&Filter::default(), &prices()).unwrap();
    assert_eq!(
        (
            &o["usage"]["responses"],
            &o["usage"]["output"],
            &o["usage"]["reasoning"]
        ),
        (&json!(3), &json!(70), &json!(7))
    );

    // A response re-reads what was saved before the period of the filter ends, even if it comes later.
    let cut = Filter {
        to: Some(base + 15),
        ..Default::default()
    };
    let o = s.overview(&cut, &prices()).unwrap();
    close(&o["cost"]["saved_with_rereads"], all);
    close(&o["cost"]["actual"], one);

    // A resumed session repeats the same responses: they are billed once.
    s.add_usage(&[usage(base, "s-resumed", "1", "m")]).unwrap();
    assert_eq!(
        s.overview(&Filter::default(), &prices()).unwrap()["usage"]["responses"],
        3
    );
}

#[test]
fn rereads_stop_at_a_compaction() {
    let t = Tmp::new("compaction");
    let s = t.store();
    let base = now() - 60_000;
    s.add_event(&event(base, "s", 1000, 0, 0)).unwrap();
    let responses = || {
        let o = s.overview(&Filter::default(), &prices()).unwrap();
        o["cost"]["saved_with_rereads"].clone()
    };
    s.add_usage(&[usage(base + 10, "s", "0", "m")]).unwrap();
    close(&responses(), 1000.0 * 5.0 / 1e6);
    s.add_usage(&[usage(base + 20, "s", "1", "m")]).unwrap();
    s.forget_seen("s").unwrap();
    s.add_usage(&[
        usage(now() + 10, "s", "2", "m"),
        usage(now() + 20, "s", "3", "m"),
    ])
    .unwrap();
    close(&responses(), 1000.0 * (5.0 + 0.5) / 1e6);
}

#[test]
fn negative_zero_and_unpriced() {
    let t = Tmp::new("negative");
    let s = t.store();
    let base = now() - 1000;
    let mut e = event(base, "loss", 0, 0, 500);
    e.source = "expand".into();
    e.techniques.clear();
    s.add_event(&e).unwrap();
    s.add_usage(&[usage(base + 1, "loss", "1", "plain")])
        .unwrap();
    let o = s.overview(&Filter::default(), &prices()).unwrap();
    assert_eq!(
        (
            &o["totals"]["net"],
            &o["totals"]["percent"],
            &o["totals"]["expansions"]
        ),
        (&json!(-500), &json!(0.0), &json!(1))
    );
    // No cache prices: input price once, nothing for re-reads.
    close(&o["cost"]["saved_first_pass"], -500.0 * 2.0 / 1e6);
    close(&o["cost"]["saved_with_rereads"], -500.0 * 2.0 / 1e6);

    let mut e = event(base, "mystery", 100, 150, 0);
    e.reach = Some(Reach::Printed);
    e.method = "exact".into();
    s.add_event(&e).unwrap();
    s.add_usage(&[usage(base + 1, "mystery", "1", "who-knows")])
        .unwrap();
    let f = Filter {
        session: Some("mystery".into()),
        ..Default::default()
    };
    let o = s.overview(&f, &prices()).unwrap();
    for k in [
        "actual",
        "saved_first_pass",
        "saved_with_rereads",
        "baseline",
    ] {
        assert!(o["cost"][k].is_null(), "{k}");
    }
    assert_eq!(o["cost"]["unpriced_models"], json!(["who-knows"]));
    assert!(o["daily"][0]["saved_usd"].is_null(), "{}", o["daily"]);
    assert_eq!(
        o["totals"]["reach"]["printed"],
        json!({"original": 100, "net": -50})
    );
    assert_eq!(o["totals"]["exact_share"], 1.0);
    close(&o["totals"]["percent"], -50.0);
    // Together: the known part is priced, the unknown model is named.
    let o = s.overview(&Filter::default(), &prices()).unwrap();
    assert!(o["cost"]["actual"].is_number());
    assert_eq!(o["cost"]["unpriced_models"], json!(["who-knows"]));
}

#[test]
fn filters_sessions_and_details() {
    let t = Tmp::new("sessions");
    let s = t.store();
    let base = now() - 10_000_000;
    for i in 0..250 {
        s.add_event(&event(base + i, "old", 10, 5, 0)).unwrap();
    }
    s.add_usage(&[usage(base + 300, "old", "1", "m")]).unwrap();
    let mut e = event(now(), "new", 100, 100, 0);
    e.project = "q".into();
    e.tool = "curl -H 'Authorization: Bearer abcdef0123456789abcdef'".into();
    let id = s.add_event(&e).unwrap();
    let p = prices();
    let rows = s.sessions(&Filter::default(), &p).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(
        (
            &rows[0]["id"],
            &rows[0]["live"],
            &rows[0]["model"],
            &rows[0]["saved_usd"]
        ),
        (&json!("new"), &json!(true), &json!(null), &json!(null))
    );
    assert_eq!(
        (&rows[1]["live"], &rows[1]["model"], &rows[1]["events"]),
        (&json!(false), &json!("m"), &json!(250))
    );
    assert_eq!(
        (&rows[1]["started"], &rows[1]["ended"]),
        (&json!(base), &json!(base + 300))
    );

    let one = s.session("old", &p).unwrap();
    assert_eq!(one["events"].as_array().unwrap().len(), 200);
    assert_eq!(one["events"][0]["ts"], base + 249);
    assert_eq!(one["timeline"].as_array().unwrap().len(), 250);
    assert_eq!(one["timeline"][249]["net_total"], 1250);
    assert_eq!(one["usage"]["responses"], 1);
    assert_eq!(
        one["techniques"],
        json!([{"id": "passed-tests", "tokens": 1250, "events": 250}])
    );

    let newest = s.events(&Filter::default(), 1).unwrap();
    assert_eq!(newest[0].id, id);
    assert!(newest[0].tool.contains("[redacted:token]"));
    let count = |f: Filter| s.events(&f, usize::MAX).unwrap().len();
    assert_eq!(
        count(Filter {
            project: Some("q".into()),
            ..Default::default()
        }),
        1
    );
    assert_eq!(
        count(Filter {
            model: Some("m".into()),
            ..Default::default()
        }),
        250,
        "model known from the session"
    );
    assert_eq!(
        count(Filter {
            from: Some(base + 10),
            to: Some(base + 19),
            ..Default::default()
        }),
        10
    );
    assert_eq!(
        count(Filter {
            agent: Some("codex".into()),
            ..Default::default()
        }),
        0
    );

    assert_eq!(s.clear_analytics().unwrap(), 251);
    assert_eq!(count(Filter::default()), 0);
}

#[test]
fn demo_is_labelled_and_never_mixed_with_real_data() {
    let t = Tmp::new("demo");
    let s = t.store();
    s.seed_demo().unwrap();
    assert!(s.seed_demo().is_err());
    let p = Pricing::load(&Config::default()).unwrap();
    let o = s.overview(&Filter::default(), &p).unwrap();
    assert_eq!(o["demo"], true);
    assert_eq!(o["totals"]["sessions"], 48);
    assert_eq!(o["cost"]["unpriced_models"], json!([]));
    assert!(o["daily"].as_array().unwrap().len() >= 25);
    let percent = o["totals"]["percent"].as_f64().unwrap();
    assert!((20.0..80.0).contains(&percent), "{percent}");
    assert_eq!(s.sessions(&Filter::default(), &p).unwrap()[0]["live"], true);
    s.wipe().unwrap();
    assert!(s.privacy().unwrap()["oldest"].is_null());

    let real = Tmp::new("demo-real");
    let s = real.store();
    s.add_event(&event(now(), "s", 1, 1, 0)).unwrap();
    assert!(s.seed_demo().is_err());
    assert_eq!(s.overview(&Filter::default(), &p).unwrap()["demo"], false);
}

#[test]
fn broken_files_are_errors() {
    let t = Tmp::new("broken");
    std::fs::create_dir_all(&t.0).unwrap();
    std::fs::write(
        t.db(),
        "this is not a database, just some text ".repeat(100),
    )
    .unwrap();
    assert!(Store::open_at(&t.db()).is_err());
    assert!(Store::open_at(&t.0).is_err(), "a directory");
    assert!(Store::open_at(&t.db().join("below/a/file.db")).is_err());

    // Damage in the middle of a real database.
    let t = Tmp::new("damaged");
    let s = t.store();
    let r = s
        .put("a", &"x1 y2 z3\n".repeat(50), &Config::default())
        .unwrap();
    s.wipe().unwrap();
    drop(s);
    let mut bytes = std::fs::read(t.db()).unwrap();
    bytes[200..].fill(0xAB);
    std::fs::write(t.db(), bytes).unwrap();
    let outcome = Store::open_at(&t.db()).and_then(|s| {
        s.put("a", "text", &Config::default())?;
        s.get("a", &r)?;
        s.overview(&Filter::default(), &prices())
    });
    assert!(outcome.is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let t = Tmp::new("readonly");
        std::fs::create_dir_all(&t.0).unwrap();
        std::fs::set_permissions(&t.0, std::fs::Permissions::from_mode(0o500)).unwrap();
        // Root ignores permissions, as in some containers.
        if std::fs::write(t.0.join("probe"), "").is_err() {
            assert!(Store::open_at(&t.db()).is_err());
        }
        std::fs::set_permissions(&t.0, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
}

#[test]
#[cfg(unix)]
fn only_the_owner_can_read() {
    use std::os::unix::fs::PermissionsExt;
    let t = Tmp::new("mode");
    let s = t.store();
    s.put("a", "x", &Config::default()).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&t.0), 0o700);
    for f in std::fs::read_dir(&t.0).unwrap() {
        let f = f.unwrap().path();
        assert_eq!(mode(&f), 0o600, "{}", f.display());
    }
}

#[test]
fn schema_versions() {
    let t = Tmp::new("schema");
    drop(t.store());
    // Opening again changes nothing and keeps the data.
    let r = t.store().put("a", "kept", &Config::default()).unwrap();
    assert_eq!(t.store().get("a", &r).unwrap().unwrap(), "kept");
    // An interrupted first start: file exists, schema does not.
    let half = Tmp::new("schema-half");
    std::fs::create_dir_all(&half.0).unwrap();
    std::fs::write(half.db(), "").unwrap();
    half.store().put("a", "x", &Config::default()).unwrap();
    // A database of schema 1 keeps its events and learns to record a tool call once.
    let old = Tmp::new("schema-1");
    let call = |session: &str, call: Option<&str>| Event {
        call: call.map(Into::into),
        ..event(now(), session, 100, 10, 1)
    };
    old.store().add_event(&call("s", None)).unwrap();
    old.sql("DROP INDEX events_call; ALTER TABLE events DROP COLUMN call; PRAGMA user_version = 1");
    let s = old.store();
    let first = s.add_event(&call("s", Some("t1:1"))).unwrap();
    s.add_event(&call("s", None)).unwrap();
    s.add_event(&call("s", None)).unwrap();
    assert_eq!(s.add_event(&call("s", Some("t1:1"))).unwrap(), first);
    assert_ne!(s.add_event(&call("s", Some("t1:2"))).unwrap(), first);
    assert_ne!(s.add_event(&call("s2", Some("t1:1"))).unwrap(), first);
    assert_eq!(s.events(&Filter::default(), 99).unwrap().len(), 6);
    // A database from the future is refused, not damaged.
    t.sql("PRAGMA user_version = 99");
    let e = Store::open_at(&t.db()).err().unwrap();
    assert!(e.contains("newer"), "{e}");
}

/// Not a test of its own: `many_processes` starts this binary again to run it.
#[test]
fn child_writer() {
    let Some(db) = std::env::var_os("TOKWISP_TEST_DB") else {
        return;
    };
    write_some(Path::new(&db), std::process::id());
}

/// The store gives up after a second so that a hook never holds up the agent. Sixteen writers on a slow
/// disk can reach that limit: what must hold is that a refused write can be repeated and nothing is lost.
fn patiently<T>(mut f: impl FnMut() -> Result<T, String>) -> T {
    let start = std::time::Instant::now();
    loop {
        match f() {
            Err(e) if e.contains("locked") && start.elapsed().as_secs() < 60 => {}
            other => return other.unwrap(),
        }
    }
}

fn write_some(db: &Path, who: u32) {
    for i in 0..20 {
        // Like a hook: open, work, close.
        let s = patiently(|| Store::open_at(db));
        let text = format!("{who} {i} ").repeat(500);
        let who = who.to_string();
        let r = patiently(|| s.put("p", &text, &Config::default()));
        patiently(|| s.add_event(&event(now(), &who, 100, 10, 1)));
        patiently(|| s.add_usage(&[usage(now(), &who, &i.to_string(), "m")]));
        patiently(|| s.mark_seen(&who, "k", "h", &r));
        assert_eq!(patiently(|| s.get("p", &r)).unwrap(), text);
    }
}

#[test]
fn many_processes_and_threads() {
    let t = Tmp::new("concurrent");
    let exe = std::env::current_exe().unwrap();
    let children: Vec<_> = (0..8)
        .map(|_| {
            std::process::Command::new(&exe)
                .args(["child_writer", "--exact", "--nocapture"])
                .env("TOKWISP_TEST_DB", t.db())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    std::thread::scope(|scope| {
        for who in 0..8 {
            let db = t.db();
            scope.spawn(move || write_some(&db, who));
        }
    });
    for mut c in children {
        assert!(c.wait().unwrap().success());
    }
    let o = t.store().overview(&Filter::default(), &prices()).unwrap();
    assert_eq!(
        (&o["totals"]["events"], &o["totals"]["sessions"]),
        (&json!(320), &json!(16))
    );
    assert_eq!(t.store().privacy().unwrap()["references"], 320);
}

#[test]
fn deleted_text_leaves_the_disk() {
    let t = Tmp::new("deleted");
    let s = t.store();
    let marker = "needle-in-the-database-file";
    let on_disk = || {
        std::fs::read_dir(&t.0).unwrap().any(|f| {
            let bytes = std::fs::read(f.unwrap().path()).unwrap();
            bytes.windows(marker.len()).any(|w| w == marker.as_bytes())
        })
    };
    s.put("a", marker, &Config::default()).unwrap();
    assert!(on_disk());
    s.clear_cache(None).unwrap();
    assert!(!on_disk());
    let deletions: [fn(&Store); 4] = [
        |s| {
            s.forget("a", None).unwrap();
        },
        |s| {
            s.clear_memory().unwrap();
        },
        |s| {
            s.clear_analytics().unwrap();
        },
        |s| s.wipe().unwrap(),
    ];
    for (i, delete) in deletions.iter().enumerate() {
        if i == 2 {
            s.add_event(&event(1, marker, 1, 1, 0)).unwrap();
        } else {
            s.remember("a", "task", marker, &Config::default()).unwrap();
        }
        assert!(on_disk(), "{i}");
        delete(&s);
        assert!(!on_disk(), "{i}");
    }
}

#[test]
fn a_model_filter_never_counts_an_event_twice() {
    let t = Tmp::new("models");
    let s = t.store();
    // One session that switched models; its hook events do not know the model.
    for (i, model) in ["m", "other"].iter().enumerate() {
        let ts = 1000 * (i as i64 + 1);
        s.add_event(&event(ts, "s", 100, 40, 0)).unwrap();
        s.add_usage(&[usage(ts + 1, "s", model, model)]).unwrap();
    }
    s.add_event(&event(9000, "s", 100, 40, 0)).unwrap();
    for (model, events) in [("m", 1), ("other", 2), ("nobody", 0)] {
        let f = Filter {
            model: Some(model.into()),
            ..Default::default()
        };
        let o = s.overview(&f, &prices()).unwrap();
        assert_eq!(o["totals"]["events"], events, "{model}");
        assert_eq!(s.events(&f, 10).unwrap().len(), events, "{model}");
        assert_eq!(o["models"].as_array().unwrap().len(), (events > 0) as usize);
        // The last response may lie before the look-back of a short period.
        let late = Filter {
            from: Some(9000 + 2 * 86_400_000),
            ..f
        };
        s.add_event(&event(9000 + 3 * 86_400_000, "s", 100, 40, 0))
            .unwrap();
        let o = s.overview(&late, &prices()).unwrap();
        for m in o["models"].as_array().unwrap() {
            assert_eq!(m["model"], "other");
        }
        t.sql("DELETE FROM events WHERE ts > 10000");
    }
}
