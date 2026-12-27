//! The promises of the crate, checked on every fixture in every mode and on generated garbage.
use serde_json::Value;
use std::time::Instant;
use tokwisp_compress::{compress, Input, Mode, Output};
use tokwisp_tokens::estimate;

const MODES: [Mode; 5] = [
    Mode::Safe,
    Mode::Balanced,
    Mode::Aggressive,
    Mode::Extreme,
    Mode::Auto,
];

/// Debug builds are some twenty times slower: same checks, fewer rounds and smaller input.
const SLOW: bool = cfg!(debug_assertions);

struct Fixture {
    id: String,
    text: String,
    command: String,
    exit: i32,
    keep: Vec<String>,
}

fn fixtures() -> Vec<Fixture> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../benchmarks/");
    let list: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}fixtures.json")).unwrap())
            .unwrap();
    let s = |v: &Value| v.as_str().unwrap().to_string();
    list.iter()
        .map(|f| Fixture {
            id: s(&f["id"]),
            text: std::fs::read_to_string(format!("{dir}{}", s(&f["file"]))).unwrap(),
            command: s(&f["command"]),
            exit: f["exit_code"].as_i64().unwrap() as i32,
            keep: f["must_keep"].as_array().unwrap().iter().map(s).collect(),
        })
        .collect()
}

fn run(
    text: &str,
    command: Option<&str>,
    exit_code: Option<i32>,
    mode: Mode,
    query: Option<&str>,
) -> Output {
    let out = compress(&Input {
        text,
        command,
        exit_code,
        mode,
        query,
    });
    assert!(
        out.text.len() <= text.len(),
        "{mode:?} grew: {} > {}",
        out.text.len(),
        text.len()
    );
    assert!(
        estimate(&out.text) <= estimate(text),
        "{mode:?} costs more tokens"
    );
    assert_ne!(out.mode, Mode::Auto);
    let saved: usize = out.steps.iter().map(|s| s.tokens_saved).sum();
    assert_eq!(
        saved,
        estimate(text) - estimate(&out.text),
        "the steps must add up"
    );
    if !out.lossy {
        assert_eq!(out.omitted_lines, 0);
    }
    out
}

/// Written without looking at the implementation: lines nobody may lose.
fn is_diagnostic(l: &str) -> bool {
    let t = l.trim();
    let has = |p: &str| t.contains(p);
    let digit_after = |p: &str| {
        t.find(p)
            .is_some_and(|i| t[i + p.len()..].starts_with(|c: char| c.is_ascii_digit()))
    };
    has("error[E")
        || has(": error")
        || has("panicked at")
        || t.starts_with("error:")
        || has("AssertionError")
        || t.starts_with("E  ")
        || t.starts_with("--> ")
        || t.starts_with("not ok")
        || has("--- FAIL")
        || t.starts_with("[ERROR] C")
        || has("ERR!")
        || t.starts_with("npm error ") && has("ERESOLVE")
        || (digit_after(":") && (has("  error  ") || has("  warning  ")))
        || has("Caused by")
        || has(" ERROR ")
        || has("GHSA-") && t.starts_with("http")
}

#[test]
fn fixtures_keep_every_fact() {
    let all = fixtures();
    assert!(all.len() >= 34);
    let quiet = [
        "json",
        "git-diff",
        "git-log",
        "git-status",
        "search",
        "listing",
        "source",
    ];
    let mut bad = vec![];
    for f in &all {
        for mode in MODES {
            for (command, exit) in [(Some(f.command.as_str()), Some(f.exit)), (None, None)] {
                let out = run(&f.text, command, exit, mode, None);
                let again = run(&f.text, command, exit, mode, None);
                assert_eq!(out, again, "{} is not deterministic", f.id);
                let twice = run(&out.text, command, exit, mode, None);
                for k in &f.keep {
                    for (o, n) in [(&out, "once"), (&twice, "twice")] {
                        if !o.text.contains(k.as_str())
                            && !(o.kind == "json" && o.text.contains(&k.replace("\": ", "\":")))
                        {
                            bad.push(format!(
                                "{} {mode:?} cmd={} {n}: lost {k:?}",
                                f.id,
                                command.is_some()
                            ));
                        }
                    }
                }
                if !quiet.contains(&out.kind.as_str()) && !f.text.contains('\x1b') {
                    for l in f.text.lines().filter(|l| is_diagnostic(l)) {
                        // The same diagnostic at another time may be counted instead.
                        let body = l
                            .trim()
                            .trim_start_matches(|c: char| c.is_ascii_digit() || "-:.TZ".contains(c))
                            .trim();
                        if !out.text.contains(body) {
                            bad.push(format!(
                                "{} {mode:?} cmd={}: lost diagnostic {l:?}",
                                f.id,
                                command.is_some()
                            ));
                        }
                    }
                }
            }
        }
    }
    bad.dedup();
    assert!(
        bad.is_empty(),
        "{} problems\n{}",
        bad.len(),
        bad[..bad.len().min(40)].join("\n")
    );
}

#[test]
fn content_alone_is_enough() {
    let family = |k: &str| {
        match k {
            "lint" | "build" | "test" | "stack-trace" => "code",
            "install" | "docker" => "setup",
            "log" => "log",
            k => return k.to_string(),
        }
        .to_string()
    };
    let mut bad = vec![];
    for f in fixtures() {
        let with = run(
            &f.text,
            Some(&f.command),
            Some(f.exit),
            Mode::Balanced,
            None,
        );
        let without = run(&f.text, None, None, Mode::Balanced, None);
        if family(&with.kind) != family(&without.kind) {
            bad.push(format!("{}: {} / {}", f.id, with.kind, without.kind));
        }
    }
    println!("{bad:#?}");
    // `cat file` cannot be told from its content alone, and tiny listings look like text.
    assert!(bad.len() <= 6, "{bad:#?}");
}

#[test]
fn changed_lines_survive_safe_and_balanced() {
    for f in fixtures()
        .iter()
        .filter(|f| f.command.starts_with("git diff") || f.command.starts_with("git show"))
    {
        for mode in [Mode::Safe, Mode::Balanced] {
            let out = run(&f.text, Some(&f.command), Some(0), mode, None);
            let changed = |t: &str| {
                t.lines()
                    .filter(|l| l.starts_with(['+', '-']))
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            };
            assert_eq!(changed(&f.text), changed(&out.text), "{} {mode:?}", f.id);
        }
        let out = run(&f.text, Some(&f.command), Some(0), Mode::Aggressive, None);
        assert!(
            !f.text.contains("package-lock.json")
                || out.text.contains("(lockfile file)")
                || out.text.contains("lockfile"),
            "{}",
            f.id
        );
    }
}

/// Safe is lossless except for exact repeats: every distinct line is still there, and JSON has the same data.
#[test]
fn safe_loses_nothing() {
    for f in fixtures() {
        let out = run(&f.text, Some(&f.command), Some(f.exit), Mode::Safe, None);
        if out.kind == "json" {
            let data = |t: &str| serde_json::from_str::<Value>(t).unwrap();
            assert_eq!(data(&f.text), data(&out.text), "{}", f.id);
        } else if !f.text.contains(['\x1b', '\r']) {
            for l in f.text.lines().map(str::trim_end) {
                assert!(out.text.contains(l), "{} lost {l:?}", f.id);
            }
        }
    }
}

#[test]
fn query_matches_survive() {
    for f in fixtures() {
        let lines: Vec<&str> = f
            .text
            .lines()
            .filter(|l| l.trim().len() > 12 && l.trim().len() < 200 && !l.contains(['\x1b', '\r']))
            .collect();
        if lines.is_empty() || f.text.trim_start().starts_with(['{', '[']) {
            continue;
        }
        let wanted = lines[lines.len() / 2].trim();
        for mode in MODES {
            let out = run(&f.text, Some(&f.command), Some(f.exit), mode, Some(wanted));
            let rows = wanted.split_once(':').map_or(wanted, |p| p.1);
            let name = wanted.rsplit(['/', ' ']).next().unwrap();
            assert!(
                out.text.contains(wanted)
                    || (out.kind == "search" && out.text.contains(rows))
                    || (["listing", "search"].contains(&out.kind.as_str())
                        && out.text.contains(name)),
                "{} {mode:?} lost {wanted:?}",
                f.id
            );
        }
    }
}

#[test]
fn injected_diagnostics_survive() {
    let quiet = [
        "json",
        "git-diff",
        "git-log",
        "git-status",
        "search",
        "listing",
        "source",
    ];
    let mut r = Rng(42);
    for f in fixtures() {
        for mode in MODES.repeat(if SLOW { 1 } else { 6 }) {
            let known = r.next(2) == 0;
            let command = known.then_some(f.command.as_str());
            if quiet.contains(&run(&f.text, command, None, mode, None).kind.as_str())
                || f.text.contains('\r')
            {
                continue;
            }
            let n = r.next(1000);
            let facts = [
                format!("src/zz.rs:{n}:7: error: injected {n}"),
                format!("AssertionError: injected {n} != 5"),
                format!("thread 'main' panicked at src/z.rs:{n}:3:"),
                format!("FATAL: injected {n}"),
                format!("npm error code E{n}"),
                format!("CVE-2026-{n}: injected security notice"),
                format!("2026-12-27T10:00:00Z ERROR worker {n} lost its lease"),
                format!("bash: tool{n}: command not found"),
            ];
            let mut lines: Vec<&str> = f.text.split('\n').collect();
            for fact in &facts {
                lines.insert(r.next(lines.len()), fact);
            }
            let text = lines.join("\n");
            let out = run(&text, command, Some(1), mode, None);
            // The place may have turned the whole text into another kind (a JSON document with a stray line, say).
            if quiet.contains(&out.kind.as_str()) {
                continue;
            }
            for fact in &facts {
                assert!(
                    out.text.contains(fact.as_str()),
                    "{} {mode:?} {} lost {fact}",
                    f.id,
                    out.kind
                );
            }
        }
    }
}

/// "a; b": the filters for one output must not take facts of the other one.
#[test]
fn chained_commands_keep_the_facts_of_both() {
    let all: Vec<Fixture> = fixtures()
        .into_iter()
        .filter(|f| f.text.len() < 60_000 && !f.text.contains(['\x1b', '\r']))
        .collect();
    let mut r = Rng(11);
    let mut bad = vec![];
    for _ in 0..if SLOW { 150 } else { 3000 } {
        let (a, b) = (&all[r.next(all.len())], &all[r.next(all.len())]);
        let gap = ["\n", "\n\n", ""][r.next(3)];
        let text = format!("{}{gap}{}", a.text, b.text);
        let command = format!("{}; {}", a.command, b.command);
        let mode = MODES[r.next(5)];
        let command = (r.next(2) == 0).then_some(command.as_str());
        let out = run(&text, command, Some(a.exit.max(b.exit)), mode, None);
        // The search and listing filters write the shared part of a path once.
        for k in a.keep.iter().chain(&b.keep).filter(|k| is_diagnostic(k)) {
            if !out.text.contains(k.as_str()) {
                bad.push(format!(
                    "{} + {} {mode:?} {} cmd={}: {k:?}",
                    a.id,
                    b.id,
                    out.kind,
                    command.is_some()
                ));
            }
        }
        if [Mode::Safe, Mode::Balanced].contains(&mode) {
            for f in [a, b].iter().filter(|f| f.id.starts_with("git-diff")) {
                for l in f.text.lines().filter(|l| l.starts_with(['+', '-'])) {
                    if !out.text.contains(l) {
                        bad.push(format!("{} + {} {mode:?}: diff line {l:?}", a.id, b.id));
                    }
                }
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} problems\n{}",
        bad.len(),
        bad[..bad.len().min(30)].join("\n")
    );
}

#[test]
fn passing_output_shrinks() {
    let all = fixtures();
    let mut least = vec![];
    for (id, percent) in [
        ("cargo-test-pass", 60),
        ("pytest-pass", 90),
        ("vitest-pass", 90),
        ("cargo-build", 50),
        ("pip-install", 60),
        ("docker-build", 60),
        ("nginx-access-log", 90),
        ("app-log", 80),
        ("api-list-json", 75),
        ("find-files", 50),
        ("kubectl-pods", 40),
    ] {
        let f = all.iter().find(|f| f.id == id).unwrap();
        let out = run(
            &f.text,
            Some(&f.command),
            Some(f.exit),
            Mode::Balanced,
            None,
        );
        let saved = 100 - 100 * estimate(&out.text) / estimate(&f.text);
        if saved < percent {
            least.push(format!("{id}: {saved}% < {percent}%"));
        }
    }
    assert!(least.is_empty(), "{least:#?}");
}

/// `cargo test -p tokwisp-compress --test properties table -- --ignored --nocapture`
#[test]
#[ignore = "prints a table"]
fn table() {
    for f in fixtures() {
        let row: Vec<String> = MODES
            .iter()
            .map(|m| {
                let o = run(&f.text, Some(&f.command), Some(f.exit), *m, None);
                format!(
                    "{:>4}%",
                    100 - 100 * estimate(&o.text) / estimate(&f.text).max(1)
                )
            })
            .collect();
        let k = run(&f.text, None, None, Mode::Balanced, None).kind;
        println!(
            "{:<20} {:>6} {} {k}",
            f.id,
            estimate(&f.text),
            row.join(" ")
        );
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

#[test]
fn never_panics_on_garbage() {
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let all = fixtures();
    let bits = [
        "\x1b[",
        "\x1b]8;;",
        "\x1b",
        "\r",
        "\r\n",
        "\n",
        "\n\n\n",
        "\x08",
        "\u{9b}",
        "é",
        "…",
        "… ",
        "🦀",
        "\u{202e}",
        "\0",
        "\t",
        "    ",
        "@@ -1,3 +1,4 @@",
        "@@ -9999999999999999999,1 +1 @@",
        "@@",
        "diff --git a/x b/x\n",
        "diff --cc x\n",
        "--- a\n+++ b\n@@ -1 +1 @@\n",
        "GIT binary patch\n",
        "+",
        "-",
        "\\",
        "commit 0123456789012345678901234567890123456789",
        "commit 0123456789012345678901234567890123456789é",
        "Author: ",
        "{\"a\":",
        "[",
        "]",
        "}",
        "\"",
        ",",
        "\\u12",
        "error: ",
        "warning: ",
        "at x (y:1:2)\n",
        "  File \"x\", line 1\n",
        "stack backtrace:\n",
        " 1: core::x\n",
        "goroutine 1\n",
        "\tx.go:1\n",
        "test a ... ok\n",
        "ok 1 - a\n  ---\n",
        "running 0 tests\n",
        "✓ a\n",
        "#1 [",
        "#1 0.1 x\n",
        "a/b/c.rs\n",
        "a.rs:1:x\n",
        "├── node_modules\n",
        "│   ├── a\n",
        "drwxr-xr-x 1 a b 1 Jan 1 1 é\n",
        "./a:\n",
        "total 1\n",
        "NAME   READY   STATUS\n",
        "2026-12-27 10:00:00 INFO x\n",
        "GET / 500",
        "0",
        "9",
        "x",
        "[TokWisp: ",
        "é:1:é\n",
        "?? é\n",
        "\u{feff}",
        "×",
        "make[1]: ",
        "[1/2] ",
        "[é] ",
    ];
    let commands = [
        None,
        Some("npm test"),
        Some("git diff"),
        Some("git log"),
        Some("git status"),
        Some("ls -R"),
        Some("rg x"),
        Some("cat a.rs"),
        Some("cat a.rs; ./x"),
        Some("git show HEAD:a.rs"),
        Some("git diff; ls; rg x; npm test"),
        Some("cat a.json"),
        Some("docker build ."),
        Some("kubectl get pods"),
        Some("cargo clippy"),
        Some("find . | head"),
        Some("journalctl"),
        Some("'\"\\ ;;|&é"),
    ];
    let queries = [None, Some(""), Some("é"), Some("error"), Some("find the x")];
    for round in 0..if SLOW { 1500 } else { 6000 } {
        let mut text = String::new();
        match round % 4 {
            // pieces
            0 | 1 => (0..r.next(60)).for_each(|_| text.push_str(bits[r.next(bits.len())])),
            // bytes
            2 => {
                text = String::from_utf8_lossy(
                    &(0..r.next(400))
                        .map(|_| r.next(256) as u8)
                        .collect::<Vec<_>>(),
                )
                .into_owned()
            }
            // a damaged fixture
            _ => {
                let f = &all[r.next(all.len())].text;
                let a = f.floor_char_boundary(r.next(f.len()));
                let z = f.floor_char_boundary((a + r.next(3000)).min(f.len()));
                text = f[a..z].to_string();
                for _ in 0..4 {
                    let p = text.floor_char_boundary(r.next(text.len() + 1));
                    text.insert_str(p, bits[r.next(bits.len())]);
                }
            }
        }
        let mode = MODES[r.next(5)];
        run(
            &text,
            commands[r.next(commands.len())],
            [None, Some(0), Some(1)][r.next(3)],
            mode,
            queries[r.next(queries.len())],
        );
    }
}

#[test]
fn huge_input_is_linear() {
    let mut r = Rng(7);
    let mb = if SLOW { 500_000 } else { 10_000_000 };
    let fill = |mut f: Box<dyn FnMut() -> String>| {
        let mut s = String::with_capacity(mb + 1000);
        while s.len() < mb {
            s.push_str(&f());
        }
        s
    };
    let log = fill(Box::new(move || {
        format!(
            "2026-12-27T10:00:{:02}Z INFO request {} done in {}ms\n",
            r.next(60),
            r.next(100_000),
            r.next(900)
        )
    }));
    let mut r = Rng(9);
    let noise = fill(Box::new(move || {
        format!("{} {}\n", bits(&mut r), bits(&mut r))
    }));
    let json = format!(
        "[{}1]",
        fill(Box::new(|| {
            "{\"id\": 5, \"error\": null, \"tags\": [\"a\", \"b\"]},".into()
        }))
    );
    // Long runs of near matches are the worst case of a naive repeat search.
    let mut n = 0;
    let loops = fill(Box::new(move || {
        n += 1;
        if n % 63 == 0 {
            format!("{n}\n")
        } else {
            "same line here\n".into()
        }
    }));
    for (name, text) in [
        ("log", log),
        ("noise", noise),
        ("json", json),
        ("loops", loops),
        ("one line", "ab \"error\" {} ".repeat(mb / 14)),
        ("blank", "\n".repeat(mb)),
        ("brackets", "[".repeat(mb)),
        ("escapes", "\x1b]".repeat(mb / 2)),
        (
            "diff",
            format!(
                "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,0 +1,{0} @@\n{1}",
                mb / 6,
                "+line\n".repeat(mb / 6)
            ),
        ),
    ] {
        for mode in MODES {
            let start = Instant::now();
            run(&text, None, None, mode, None);
            let took = start.elapsed().as_millis();
            println!("{name:<9} {mode:?} {took} ms");
            // includes four more passes of the estimate in `run`
            assert!(took < 4_000, "{name} {mode:?} took {took} ms");
        }
    }
}

fn bits(r: &mut Rng) -> String {
    (0..12).map(|_| (b'a' + r.next(26) as u8) as char).collect()
}
