//! `tokwisp run`, the other commands, and the status line, through the real program.
mod engine_common;
use engine_common::*;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[cfg(unix)]
mod unix {
    use super::*;
    use std::process::Stdio;
    use tokwisp_store::Reach;

    #[test]
    fn exit_codes_and_plain_output() {
        let w = World::new();
        for (args, code) in [
            (vec!["run", "--", "true"], 0),
            (vec!["run", "--", "false"], 1),
            (vec!["run", "--", "sh", "-c", "exit 42"], 42),
            (vec!["run", "exit 7"], 7),
            (vec!["run", "--", "sh", "-c", "kill -TERM $$"], 143),
            (vec!["run", "--", "sh", "-c", "kill -KILL $$"], 137),
            (vec!["run", "--", "no-such-program-here"], 127),
            (vec!["run"], 2),
            (vec!["run", "--nope", "--", "true"], 2),
        ] {
            assert_eq!(w.run(&args, "").status.code(), Some(code), "{args:?}");
        }
        let not_executable = w.script("plain.txt", "x");
        assert_eq!(
            w.run(&["run", "--", &not_executable], "").status.code(),
            Some(126)
        );
        let o = w.run(
            &[
                "run",
                "--",
                "sh",
                "-c",
                "echo out; echo err >&2; printf last",
            ],
            "",
        );
        assert_eq!(o.stdout, b"out\nerr\nlast");
        // Bytes that are not text come through unchanged.
        assert_eq!(
            w.run(&["run", "--", "printf", "a\\377b"], "").stdout,
            b"a\xffb"
        );
    }

    #[test]
    fn arguments_are_not_reinterpreted() {
        let w = World::new();
        let o = w.run(
            &[
                "run", "--", "printf", "%s|", "a b", "$HOME", "`id`", "*", "--json", ";ls",
            ],
            "",
        );
        assert_eq!(o.stdout, b"a b|$HOME|`id`|*|--json|;ls|");
        assert_eq!(
            w.run(&["run", "echo one && echo two | tr a-z A-Z"], "")
                .stdout,
            b"one\nTWO\n"
        );
        assert_eq!(
            w.run(&["run", "--", "cat"], "from stdin").stdout,
            b"from stdin"
        );
    }

    #[test]
    fn a_failing_test_run_is_shortened_and_keeps_its_exit_code() {
        let w = World::new();
        let log = w.script("log.txt", &test_log());
        let line = format!("cat '{log}'; exit 101");
        let o = w.run(&["run", "--", "sh", "-c", &line], "");
        assert_eq!(o.status.code(), Some(101));
        let text = String::from_utf8(o.stdout).unwrap();
        for k in MUST_KEEP {
            assert!(text.contains(k), "{k} is missing in\n{text}");
        }
        assert!(text.len() < test_log().len() / 3);
        assert_eq!(w.ok(&["expand", &reference(&text)]), test_log());
        let e = &w.events()[1];
        assert_eq!(
            (e.source.as_str(), e.reach, e.agent.as_str()),
            ("run", Some(Reach::Printed), "cli")
        );
    }

    #[test]
    fn the_marker_names_a_command_that_works() {
        let w = World::new();
        let bin = w.dir.path().join("bin");
        let named = || {
            let o = w.run(&["compress", "--command", "cargo test"], &test_log());
            let text = String::from_utf8(o.stdout).unwrap();
            let command = text
                .trim_end()
                .rsplit_once("full text: ")
                .unwrap()
                .1
                .trim_end_matches(']')
                .to_string();
            let o = w.shell(&command);
            assert_eq!(String::from_utf8(o.stdout).unwrap(), test_log());
            command.split(' ').next().unwrap().to_string()
        };
        assert_eq!(named(), "tw");
        // Somebody else's `tw` comes first.
        std::fs::remove_file(bin.join("tw")).unwrap();
        w.program("tw", "echo TypeWriter");
        assert_eq!(named(), BIN);
        w.link("tokwisp");
        assert_eq!(named(), "tokwisp");
    }

    #[test]
    fn a_command_wrapped_by_the_hook_belongs_to_the_agents_session() {
        let w = World::new();
        std::fs::write(w.project.join("log.txt"), test_log()).unwrap();
        w.program("cargo", "cat log.txt; exit 101");
        w.ok(&["config", "set", "wrap", "auto"]);
        let call = json!({"session_id": "s9", "cwd": w.project, "permission_mode": "bypassPermissions", "tool_name": "Bash", "model": "claude-opus-5-5",
            "tool_input": {"command": "cargo test --lib 'my case'"}});
        let reply = w.hook("claude", "PreToolUse", &call).unwrap();
        let command = reply["hookSpecificOutput"]["updatedInput"]["command"]
            .as_str()
            .unwrap();
        let o = w.shell(command);
        assert_eq!(o.status.code(), Some(101));
        let text = String::from_utf8(o.stdout).unwrap();
        assert!(text.contains("[TokWisp: "), "{text}");
        let events = w.events();
        assert_eq!(events.len(), 1);
        let e = &events[0];
        assert_eq!(
            (
                e.reach,
                e.agent.as_str(),
                e.session.as_str(),
                e.model.as_deref()
            ),
            (
                Some(Reach::Model),
                "claude-code",
                "s9",
                Some("claude-opus-5-5")
            )
        );
        assert_eq!(e.tool, "Bash:cargo test");
        // Claude Code would have cut a failed command at 10,000 characters.
        assert!(e.original_tokens < tokwisp_tokens::estimate(&test_log()) as i64);
        // The same output coming back through PostToolUse is neither shortened nor counted again.
        let back = json!({"session_id": "s9", "cwd": w.project, "tool_name": "Bash", "tool_input": {"command": command}, "tool_response": {"stdout": text}});
        assert!(w.hook("claude", "PostToolUse", &back).is_none());
        assert_eq!(w.events().len(), 1);
        // The same line typed by hand afterwards is not the agent's.
        w.shell(command);
        let e = &w.events()[0];
        assert_eq!((e.reach, e.agent.as_str()), (Some(Reach::Printed), "cli"));
    }

    /// Claude Code shows about 10,000 characters of a failed command and never its real end.
    #[test]
    fn a_long_wrapped_result_fits_and_keeps_its_end() {
        let w = World::new();
        for f in ["a.ts", "b.ts"] {
            std::fs::write(w.project.join(f), "").unwrap();
        }
        w.program(
            "npx",
            "[ \"$#\" = 3 ] || exit 9\nawk 'BEGIN { for (i = 0; i < 9000; i++) print \"é\", i * i, \"says something of its own\", i }'\necho THE END; exit 3",
        );
        w.ok(&["config", "set", "wrap", "auto"]);
        let call = json!({"session_id": "s9", "cwd": w.project, "permission_mode": "auto", "tool_name": "Bash", "tool_input": {"command": "npx eslint *.ts"}});
        let reply = w.hook("claude", "PreToolUse", &call).unwrap();
        let o = w.shell(
            reply["hookSpecificOutput"]["updatedInput"]["command"]
                .as_str()
                .unwrap(),
        );
        assert_eq!(o.status.code(), Some(3));
        let text = String::from_utf8(o.stdout).unwrap();
        assert!(text.len() < 10_000, "{}", text.len());
        let last: Vec<&str> = text.lines().rev().take(2).collect();
        assert!(
            last[1] == "THE END" && last[0].starts_with("[TokWisp: "),
            "{last:?}"
        );
        assert!(text.contains("more lines left out here"));
        assert_eq!(w.ok(&["expand", &reference(&text)]).lines().count(), 9001);
        // The shell expanded the pattern, and the run still belongs to the session.
        let events = w.events();
        let e = events.iter().find(|e| e.source == "run").unwrap();
        assert_eq!((e.session.as_str(), e.reach), ("s9", Some(Reach::Model)));
        assert_eq!(
            e.optimized_tokens + e.overhead_tokens,
            text.lines()
                .fold((0, String::new()), |(n, mut all), l| {
                    if l.starts_with("[TokWisp: ") {
                        (n + tokwisp_tokens::estimate(l) as i64, all)
                    } else {
                        all.push_str(l);
                        all.push('\n');
                        (n, all)
                    }
                })
                .0
                + tokwisp_tokens::estimate(&text[..text.rfind("[TokWisp: ").unwrap()]) as i64
        );
    }

    #[test]
    fn a_closed_pipe_is_no_panic() {
        let w = World::new();
        let o = w.shell(&format!("(sleep 0.3; '{BIN}' help) | true"));
        assert!(
            o.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }

    /// Waits until the command says that it runs.
    fn up(w: &World) {
        let flag = w.project.join("up");
        let begun = Instant::now();
        while !flag.exists() {
            assert!(
                begun.elapsed() < Duration::from_secs(30),
                "the command did not start"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::remove_file(flag).unwrap();
    }

    #[test]
    fn signals_are_passed_on_and_partial_output_is_kept() {
        let w = World::new();
        for (signal, code) in [
            (libc::SIGTERM, 143),
            (libc::SIGINT, 130),
            (libc::SIGHUP, 129),
        ] {
            let child = w
                .command(&[
                    "run",
                    "--",
                    "sh",
                    "-c",
                    "echo started; touch up; exec sleep 30",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            up(&w);
            let begun = Instant::now();
            assert_eq!(unsafe { libc::kill(child.id() as i32, signal) }, 0);
            let o = child.wait_with_output().unwrap();
            assert_eq!(
                (o.status.code(), o.stdout.as_slice()),
                (Some(code), &b"started\n"[..]),
                "signal {signal}"
            );
            assert!(begun.elapsed() < Duration::from_secs(5));
        }
        // The command may handle the signal and choose its own end.
        let child = w
            .command(&[
                "run",
                "--",
                "sh",
                "-c",
                "trap 'echo cleaned; exit 5' TERM; echo up; touch up; while :; do sleep 0.1; done",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        up(&w);
        unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
        let o = child.wait_with_output().unwrap();
        assert_eq!(
            (o.status.code(), o.stdout.as_slice()),
            (Some(5), &b"up\ncleaned\n"[..])
        );
    }

    #[test]
    fn background_children_neither_block_nor_die() {
        let w = World::new();
        let begun = Instant::now();
        let o = w.run(
            &[
                "run",
                "--",
                "sh",
                "-c",
                "(sleep 2; echo late; echo survived > proof) & echo done",
            ],
            "",
        );
        assert_eq!(
            (o.status.code(), o.stdout.as_slice()),
            (Some(0), &b"done\n"[..])
        );
        assert!(
            begun.elapsed() < Duration::from_millis(1800),
            "{:?}",
            begun.elapsed()
        );
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!(
            std::fs::read_to_string(w.project.join("proof")).unwrap(),
            "survived\n"
        );
    }

    #[test]
    fn switched_off_means_untouched() {
        let w = World::new();
        let log = w.script("log.txt", &test_log());
        let mut c = w.command(&["run", "--", "sh", "-c", &format!("cat '{log}'; exit 3")]);
        c.env("TOKWISP_DISABLE", "1");
        let o = feed(c, b"");
        assert_eq!(
            (o.status.code(), String::from_utf8(o.stdout).unwrap()),
            (Some(3), test_log())
        );
        w.ok(&["config", "set", "exclude", "[\"cat\"]"]);
        assert_eq!(
            w.run(&["run", "--", "cat", &log], "").stdout,
            test_log().as_bytes()
        );
    }
}

#[test]
fn compress_reads_stdin() {
    let w = World::new();
    let o = w.run(
        &[
            "compress",
            "--command",
            "cargo test",
            "--exit-code",
            "101",
            "--json",
        ],
        &test_log(),
    );
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!((&v["kind"], &v["lossy"]), (&json!("test"), &json!(true)));
    assert!(v["optimized_tokens"].as_u64() < v["original_tokens"].as_u64());
    let o = w.run(&["compress", "--command", "cargo test"], &test_log());
    let text = String::from_utf8(o.stdout).unwrap();
    assert_eq!(w.ok(&["expand", &reference(&text)]), test_log());
    assert_eq!(
        w.run(&["compress", "--mode", "wild"], "x").status.code(),
        Some(2)
    );
    assert_eq!(w.run(&["compress"], "short\n").stdout, b"short\n");
}

#[test]
fn settings() {
    let w = World::new();
    assert_eq!(w.ok(&["mode", "safe"]), "mode = safe\n");
    assert_eq!(w.ok(&["mode"]), "safe\n");
    assert_eq!(w.ok(&["config", "get", "statusline.style"]), "compact\n");
    w.ok(&["config", "set", "statusline.chain", "my-line --x"]);
    w.ok(&["config", "set", "min_tokens", "50"]);
    let bad = |args: &[&str]| String::from_utf8(w.run(args, "").stderr).unwrap();
    assert!(bad(&["mode", "extreme"]).contains("extreme_opt_in"));
    assert!(bad(&["mode", "max"]).contains("must be one of"));
    assert!(bad(&["config", "set", "min_tokens", "many"]).contains("min_tokens"));
    assert!(bad(&["config", "set", "nope", "1"]).contains("no setting"));
    assert!(bad(&["config", "set", "wrap", "sometimes"]).contains("never, auto, always"));
    w.ok(&["config", "set", "extreme_opt_in", "true"]);
    w.ok(&["mode", "extreme"]);
    w.ok(&["reset"]);
    let v: Value = serde_json::from_str(&w.ok(&["config"])).unwrap();
    assert_eq!(
        (
            &v["min_tokens"],
            &v["extreme_opt_in"],
            &v["statusline"]["chain"]
        ),
        (&json!(200), &json!(false), &json!("my-line --x"))
    );
    assert_eq!(w.run(&["frobnicate"], "").status.code(), Some(2));
    assert!(w.ok(&["expand", "--help"]).contains("--lines a-b"));
}

#[test]
fn a_price_file_can_go_missing_and_be_unset() {
    let w = World::new();
    let get = || w.ok(&["config", "get", "pricing_override"]);
    assert_eq!(get(), "null\n");
    for none in ["null", ""] {
        w.ok(&["config", "set", "pricing_override", "/no/such/prices.json"]);
        assert_eq!(get(), "/no/such/prices.json\n");
        let o = w.run(&["stats", "--json"], "");
        assert!(o.status.success());
        assert!(serde_json::from_slice::<Value>(&o.stdout).unwrap()["totals"].is_object());
        let said = String::from_utf8(o.stderr).unwrap();
        assert!(
            said.contains("/no/such/prices.json") && said.contains("bundled prices"),
            "{said}"
        );
        assert_eq!(
            w.ok(&["config", "set", "pricing_override", none]),
            "pricing_override = null\n"
        );
        assert_eq!(get(), "null\n");
        assert!(w.run(&["stats"], "").stderr.is_empty());
    }
}

#[test]
fn stats_and_report() {
    let w = World::new();
    assert!(w.ok(&["stats"]).contains("Nothing recorded yet"));
    assert!(w.ok(&["report"]).contains("No agent session"));
    let call = json!({"session_id": "s1", "cwd": w.project, "tool_name": "Bash", "model": "claude-opus-5-5", "tool_input": {"command": "cargo test"}, "tool_response": {"stdout": test_log()}});
    w.hook("claude", "PostToolUse", &call).unwrap();
    let v: Value = serde_json::from_str(&w.ok(&["stats", "--json", "--today"])).unwrap();
    assert_eq!(v["totals"]["events"], 1);
    let text = w.ok(&["stats", "--project"]);
    assert!(
        text.contains("Bash:cargo test")
            && text.contains("estimated counts")
            && text.contains("saved"),
        "{text}"
    );
    let report = w.ok(&["report"]);
    assert!(
        report.contains("session s1 (claude-code, claude-opus-5-5)")
            && report.contains("API-equivalent estimate"),
        "{report}"
    );
    assert!(w.run(&["report", "--session", "zzz"], "").status.code() == Some(2));
    w.ok(&["cache", "clear", "--project"]);
    let r = w.events()[0].reference.clone().unwrap();
    assert_eq!(w.run(&["expand", &r], "").status.code(), Some(2));
}

#[test]
fn status_line() {
    let w = World::new();
    let status = json!({"session_id": "s1", "cwd": w.project, "workspace": {"current_dir": w.project}, "model": {"id": "claude-opus-5-5"}}).to_string();
    let line = |env: &[(&str, &str)]| {
        let mut c = w.command(&["statusline"]);
        c.env("NO_COLOR", "1").envs(env.iter().copied());
        let o = feed(c, status.as_bytes());
        assert!(o.status.success() && o.stderr.is_empty());
        String::from_utf8(o.stdout).unwrap()
    };
    assert_eq!(line(&[]), "◈ TokWisp │ balanced │ ready\n");
    let call = json!({"session_id": "s1", "cwd": w.project, "tool_name": "Bash", "tool_input": {"command": "cargo test"}, "tool_response": {"stdout": test_log()}});
    w.hook("claude", "PostToolUse", &call).unwrap();
    let full = line(&[]);
    assert!(
        full.starts_with("◈ TokWisp │ balanced │ ↓ ") && full.contains("K saved"),
        "{full}"
    );
    assert!(line(&[("COLUMNS", "14")]).chars().count() <= 15);
    assert!(line(&[("LC_ALL", "C")]).is_ascii());
    let o = w.run(&["statusline"], &status);
    assert!(
        String::from_utf8(o.stdout).unwrap().contains("\x1b["),
        "colours by default"
    );
    assert_eq!(
        String::from_utf8(w.run(&["statusline"], "junk").stdout)
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert_eq!(line(&[("TOKWISP_DISABLE", "1")]), "◈ TokWisp │ off\n");
    if cfg!(unix) {
        w.ok(&[
            "config",
            "set",
            "statusline.chain",
            "cat >/dev/null; echo mine",
        ]);
        assert!(line(&[]).starts_with("mine │ ◈ TokWisp"));
        assert!(line(&[("COLUMNS", "24")]).starts_with("mine │ ◈ │ ↓"));
        assert!(line(&[("COLUMNS", "12")]).starts_with("mine\n◈"));
        // A broken settings file in a repository does not cost the user their own line.
        std::fs::write(w.project.join(".tokwisp.json"), "{\"mode\": 3}").unwrap();
        assert_eq!(line(&[]), "mine │ ◈ TokWisp │ off\n");
        std::fs::remove_file(w.project.join(".tokwisp.json")).unwrap();
        // A slow or failing one is dropped, and one that leads back here ends.
        w.ok(&["config", "set", "statusline.chain", "sleep 20"]);
        let begun = Instant::now();
        assert!(line(&[]).starts_with("◈ TokWisp"));
        assert!(begun.elapsed() < Duration::from_secs(4));
        w.ok(&[
            "config",
            "set",
            "statusline.chain",
            &format!("'{BIN}' statusline"),
        ]);
        assert_eq!(line(&[]).matches("TokWisp").count(), 1);
    }
}

#[test]
fn benchmark_with_own_fixtures() {
    let w = World::new();
    let dir = w.project.join("fx");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("cargo.txt"), test_log()).unwrap();
    std::fs::write(dir.join("fixtures.json"), json!([{"id": "cargo", "file": "cargo.txt", "command": "cargo test", "exit_code": 101, "origin": "reproduced", "category": "test", "must_keep": MUST_KEEP}]).to_string()).unwrap();
    let v: Value = serde_json::from_str(&w.ok(&[
        "benchmark",
        "--fixtures",
        "fx",
        "--json",
        "--out",
        "results/r.json",
    ]))
    .unwrap();
    assert_eq!(v["summary"].as_array().unwrap().len(), 4);
    for s in v["summary"].as_array().unwrap() {
        assert_eq!(s["must_keep_missing"], 0, "{s}");
    }
    assert!(v["summary"][1]["percent_total"].as_f64().unwrap() > 50.0);
    assert_eq!(
        serde_json::from_str::<Value>(
            &std::fs::read_to_string(w.project.join("results/r.json")).unwrap()
        )
        .unwrap(),
        v
    );
    assert!(w
        .ok(&["benchmark", "--fixtures", "fx", "--mode", "safe"])
        .contains("cargo"));
}
