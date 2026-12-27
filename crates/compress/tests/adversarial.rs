//! Inputs written to break the promises: mixed commands, look-alikes, and shapes where a filter could take a diagnostic along.
use std::time::Instant;
use tokwisp_compress::{compress, Input, Mode, Output};

const MODES: [Mode; 5] = [
    Mode::Safe,
    Mode::Balanced,
    Mode::Aggressive,
    Mode::Extreme,
    Mode::Auto,
];

fn run(text: &str, command: Option<&str>, exit_code: Option<i32>, mode: Mode) -> Output {
    let out = compress(&Input {
        text,
        command,
        exit_code,
        mode,
        query: None,
    });
    assert!(out.text.len() <= text.len());
    out
}

/// Distinct lines of ordinary output that no filter knows.
fn filler(n: usize) -> String {
    (0..n)
        .map(|i| {
            let w = |k: usize| char::from(b'a' + ((i * k + i / 26) % 26) as u8);
            format!(
                "step {}{}{} moved the {}{} box\n",
                w(1),
                w(3),
                w(5),
                w(7),
                w(11)
            )
        })
        .collect()
}

fn keeps(name: &str, text: &str, command: Option<&str>, exit: Option<i32>, facts: &[String]) {
    let mut lost = vec![];
    for mode in MODES {
        let out = run(text, command, exit, mode);
        for f in facts.iter().filter(|f| !out.text.contains(f.as_str())) {
            lost.push(format!("{mode:?} ({}) {f}", out.kind));
        }
    }
    assert!(
        lost.is_empty(),
        "{name}: {} lost\n{}",
        lost.len(),
        lost[..lost.len().min(8)].join("\n")
    );
}

#[test]
fn compiler_errors_are_not_stack_frames() {
    let mut text = String::new();
    let mut facts = vec![];
    for i in 1..40 {
        facts.push(format!("./b.go:{i}:6: foo{i} redeclared in this block"));
        facts.push(format!("./a.go:{i}:6: other declaration of foo{i}"));
        text += &format!("{}\n\t{}\n", facts[facts.len() - 2], facts[facts.len() - 1]);
    }
    keeps("go", &text, Some("go build ./..."), Some(1), &facts);
    keeps("go, no command", &text, None, None, &facts);

    let facts: Vec<String> = (1..40)
        .map(|i| format!("Unexpected token in block {i} (src/a.ts:{i}:5)"))
        .collect();
    keeps(
        "places in brackets",
        &facts.join("\n"),
        Some("npm run lint"),
        Some(1),
        &facts,
    );
}

#[test]
fn findings_keep_the_name_of_their_file() {
    let mut text = String::new();
    let mut facts = vec![];
    for i in 0..150 {
        facts.push(format!("/home/dev/app/src/part{i}/view.js"));
        text += &format!("{}\n", facts[i]);
        for k in 1..4 {
            text += &format!("  {k}:{i}  error  'x{i}' is not defined  no-undef\n");
        }
        text.push('\n');
    }
    keeps("eslint", &text, Some("npx eslint ."), Some(1), &facts);
    keeps("eslint, no command", &text, None, None, &facts);
}

#[test]
fn one_warning_with_a_place_in_unknown_output() {
    for w in [
        "src/net.c:120:5: warning: unused variable 'n' [-Wunused-variable]",
        "app/models.py:33: DeprecationWarning: datetime.utcnow() is deprecated",
        "WARNING in ./src/index.js 12:3",
    ] {
        let text = filler(1500) + w + "\n" + &filler(1500);
        keeps("warning", &text, None, None, &[w.to_string()]);
        keeps("warning", &text, Some("./go.sh"), Some(0), &[w.to_string()]);
    }
}

#[test]
fn failures_in_other_words() {
    let facts: Vec<String> = [
        "Dec 27 10:00:01 SEVERE: pool closed",
        "sh: line 4: 812 Illegal instruction (core dumped) ./tool",
        "open config.yml: no such file or directory",
        "write /var/x: no space left on device",
        "ModuleNotFoundError: No module named 'yaml'",
        "ImportWarning: No module named yaml",
        "process exited with code 137",
        "subprocess returned non-zero exit status 2",
        "invalid value 'x' for '--jobs <N>'",
        "Missing required argument: name",
        "unexpected end of input at column 4",
        "https://github.com/advisories/GHSA-35jh-r3h4-6jhm",
        "requests 2.19.0 PYSEC-2018-28 2.20.0",
        "ID: RUSTSEC-2024-0001",
        "Severity: high",
        "connect ETIMEDOUT 10.0.0.1:443",
        "killed by SIGSEGV",
        "     got: 4",
    ]
    .map(String::from)
    .to_vec();
    let mut text = filler(700);
    for f in &facts {
        text += &format!("{f}\n{}", filler(60));
    }
    keeps(
        "wording",
        &(text + &filler(700)),
        Some("./deploy.sh"),
        Some(1),
        &facts,
    );
}

#[test]
fn a_command_next_to_a_quiet_one_keeps_its_errors() {
    let error = "ValueError: total must be positive, got -3".to_string();
    let trace = format!("Traceback (most recent call last):\n  File \"/home/dev/app/x.py\", line 3, in <module>\n    main()\n{error}\n");
    let names: String = (0..80).map(|i| format!("file{i}.txt\n")).collect();
    let source: String = (0..900).map(|i| format!("    let v{i} = {i};\n")).collect();
    let commits: String = (0..90)
        .map(|i| format!("{:07x} change number {i}\n", 0xabc_0000 + i))
        .collect();
    for (first, command) in [
        (&names, "ls; python x.py; ls"),
        (&source, "cat src/a.rs && python x.py; cat src/a.rs"),
        (&source, "cat src/a.rs && cargo test; cat src/a.rs"),
        (
            &commits,
            "git log --oneline; python x.py; git log --oneline",
        ),
    ] {
        let text = format!("{first}{trace}{first}");
        keeps(
            command,
            &text,
            Some(command),
            Some(1),
            std::slice::from_ref(&error),
        );
    }
}

/// The diff in the middle of other output must come through whole.
#[test]
fn changed_lines_survive_next_to_other_output() {
    let changed: String = (0..1500)
        .map(|i| format!("+src/list/file{i}.rs:{i}:use it\n"))
        .collect();
    let diff = format!("diff --git a/notes/x.txt b/notes/x.txt\n--- a/notes/x.txt\n+++ b/notes/x.txt\n@@ -0,0 +1,1500 @@\n{changed}");
    let tests: String = (0..60).map(|i| format!("test a::t{i} ... ok\n")).collect();
    let paths: String = (0..60).map(|i| format!("src/a/f{i}.rs\n")).collect();
    let hits: String = (0..60).map(|i| format!("src/a.rs:{i}:foo\n")).collect();
    for (command, text) in [
        ("git diff; cargo test", format!("{diff}{tests}")),
        ("git diff; ls; find src", format!("{diff}{paths}")),
        ("git diff; rg foo; npm test", format!("{diff}{hits}{tests}")),
        (
            "git diff; docker ps",
            format!("NAME   READY   STATUS\n{diff}"),
        ),
        (
            "git diff; echo; git diff",
            format!("== diff\n{diff}\n== diff\n{diff}"),
        ),
    ] {
        for mode in [Mode::Safe, Mode::Balanced] {
            for command in [Some(command), None] {
                let out = run(&text, command, Some(0), mode);
                assert_eq!(
                    out.text.matches("\n+src/list/").count(),
                    text.matches("\n+src/list/").count(),
                    "{command:?} {mode:?} {}",
                    out.kind
                );
            }
        }
    }
}

#[test]
fn search_hits_keep_their_file() {
    let mut text: String = (0..400).map(|i| format!("test a::t{i} ... ok\n")).collect();
    for f in 0..60 {
        for i in 0..20 {
            text += &format!(
                "src/m{f}.rs:{i}:call_{}{}(x)\n",
                f,
                "abcdefghijklmnopqrst".as_bytes()[i] as char
            );
        }
    }
    for mode in MODES {
        let out = run(&text, Some("cargo test; rg call src"), Some(0), mode);
        let mut file = String::new();
        for l in out.text.lines() {
            if l.starts_with("src/m") && l.ends_with(".rs") {
                file = l[5..l.len() - 3].to_string();
            } else if let Some(p) = l.find(":call_") {
                let of: String = l[p + 6..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                assert!(
                    l.starts_with("src/m") || of == file,
                    "{mode:?}: {l:?} under {file}"
                );
            }
        }
    }
    // A longer file name that starts with a shorter one is another file.
    let text =
        "src/a.rs:1:one\nsrc/a.rs-2-ctx\nsrc/a.rs-old/b.rs:3:two\nsrc/a.rs-old/b.rs:4:three\n"
            .repeat(3);
    let out = run(&text, Some("rg x"), Some(0), Mode::Balanced);
    assert!(out.text.contains("src/a.rs-old/b.rs"), "{}", out.text);
}

#[test]
fn json_errors_survive_in_long_strings_and_plain_lists() {
    let long =
        "could not reach the payment service at 10.0.0.12, connection refused after three attempts";
    for (name, item) in [
        (
            "log rows",
            format!("{{\"id\":77,\"level\":\"info\",\"text\":\"{long}\"}}"),
        ),
        ("strings", format!("\"{long}\"")),
    ] {
        let mut rows: Vec<String> = (0..300)
            .map(|i| match name {
                "strings" => format!("\"row {i} went through the usual steps without any trouble\""),
                _ => format!("{{\"id\":{i},\"level\":\"info\",\"text\":\"row {i} went through the usual steps\"}}"),
            })
            .collect();
        rows[77] = item;
        keeps(
            name,
            &format!("[{}]", rows.join(",")),
            None,
            None,
            &[long.to_string()],
        );
    }
}

#[test]
fn pods_in_trouble_stay_in_the_table() {
    let pod = |i: usize, ready: &str, n: usize| {
        format!("api-{i:03}-abcde              {ready}     Running   {n}          4d\n")
    };
    let mut text = "NAME                       READY   STATUS    RESTARTS   AGE\n".to_string();
    for i in 0..120 {
        text += &pod(
            i,
            if i == 90 { "0/1" } else { "1/1" },
            if i == 70 { 187 } else { 0 },
        );
    }
    let facts = [pod(70, "1/1", 187), pod(90, "0/1", 0)].map(|p| p.trim_end().to_string());
    keeps("pods", &text, Some("kubectl get pods"), Some(0), &facts);
}

#[test]
fn git_show_of_a_file_is_source() {
    let text = "a = 1\n".repeat(30);
    let out = run(
        &text,
        Some("git show HEAD~2:src/a.py"),
        Some(0),
        Mode::Balanced,
    );
    assert_eq!((out.kind.as_str(), &out.text), ("source", &text));
}

/// Shapes that make a careless algorithm quadratic. The limit is wide: it is there to catch minutes, not to measure speed.
#[test]
fn hostile_shapes_are_linear() {
    let mut slow = vec![];
    let mb = if cfg!(debug_assertions) {
        300_000
    } else {
        10_000_000
    };
    let fill = |f: &dyn Fn(usize) -> String| {
        let (mut s, mut i) = (String::with_capacity(mb + 1000), 0);
        while s.len() < mb {
            s += &f(i);
            i += 1;
        }
        s
    };
    let keys = |i: usize| format!("{{\"k{i}\":1}},");
    let wide = fill(&|i| format!("\"k{i}\":{i},"));
    for (name, text) in [
        ("other keys", format!("[{}1]", fill(&keys))),
        (
            "wide rows",
            format!(
                "[{}]",
                vec![
                    format!(
                        "{{{}\"z\":1}}",
                        &wide[..wide[..mb / 10].rfind(',').unwrap() + 1]
                    );
                    9
                ]
                .join(",")
            ),
        ),
        (
            "deep",
            format!(
                "[{}1]",
                fill(&|_| format!("{}1{},", "[".repeat(70), "]".repeat(70)))
            ),
        ),
        (
            "deep one",
            format!(
                "{}{}1{}",
                "[".repeat(70),
                fill(&|_| "1,".into()),
                "]".repeat(70)
            ),
        ),
        (
            "frames",
            fill(&|i| format!("    at f{i} (/app/a.js:{i}:1)\n")),
        ),
        (
            "errors",
            fill(&|i| format!("src/a.rs:{i}:1: error: no {i}\n")),
        ),
        ("hits", fill(&|i| format!("src/a{i}.rs:{i}:x\n"))),
        ("paths", fill(&|i| format!("src/{i}/a.rs\n"))),
        ("one folder", fill(&|i| format!("src/f{i}.x{i}\n"))),
        (
            "tree",
            fill(&|i| format!("{}├── a{i}\n", "│   ".repeat(i % 9))),
        ),
        ("ls -R", fill(&|i| format!("./d{i}:\na\nb\n\n"))),
        ("carriage", fill(&|i| format!("{i}% error\r"))),
        ("back", "\x08a".repeat(mb / 2)),
        ("places", fill(&|_| "a.b:".into())),
        ("words", fill(&|_| "error/".into())),
        (
            "commits",
            fill(&|i| format!("commit {i:040x}\nAuthor: a <a@b>\n\n    x{i}\n\n")),
        ),
        (
            "hunks",
            format!(
                "diff --git a/x b/x\n--- a/x\n+++ b/x\n{}",
                fill(&|i| format!("@@ -{i},1 +{i},1 @@\n-a\n+b\n"))
            ),
        ),
        (
            "diffs",
            fill(&|i| {
                format!(
                    "diff --git a/x{i} b/x{i}\n--- a/x{i}\n+++ b/x{i}\n@@ -1,1 +1,1 @@\n-a\n+b\n"
                )
            }),
        ),
        ("quotes", "[\"".to_string() + &"\\".repeat(mb)),
        ("yaml", fill(&|_| "ok 1 - a\n  ---\n".into())),
        (
            "python",
            fill(&|i| format!("  File \"a{i}.py\", line 1\n    x\n")),
        ),
        ("pytest", fill(&|_| "____\n    x\n".into())),
        ("nested", fill(&|i| format!("{}h{i}\n", " ".repeat(i % 50)))),
        ("headed", fill(&|i| format!("  {i}:1  error  x\n"))),
        ("spaces", " ".repeat(mb)),
        ("blank", "\n".repeat(mb)),
    ] {
        for mode in MODES {
            let start = Instant::now();
            run(&text, None, None, mode);
            let took = start.elapsed().as_millis();
            println!("{name:<11} {mode:?} {took} ms");
            if took >= 8_000 {
                slow.push(format!("{name} {mode:?} took {took} ms"));
            }
        }
    }
    assert!(slow.is_empty(), "{slow:#?}");
}
