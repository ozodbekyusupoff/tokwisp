//! Hook round trips through the real program, in the shapes of docs/research.
mod engine_common;
use engine_common::*;
use serde_json::{json, Value};
use tokwisp_store::{Filter, Pricing, Reach};

fn post(w: &World, tool: &str, input: Value, response: Value) -> Value {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    json!({"session_id": "s1", "transcript_path": "/nowhere/s1.jsonl", "cwd": w.project, "permission_mode": "default",
        "hook_event_name": "PostToolUse", "tool_name": tool, "tool_use_id": format!("toolu_{call}"), "model": "claude-opus-5-5",
        "tool_input": input, "tool_response": response})
}
fn updated(reply: Option<Value>) -> Value {
    let r = reply.expect("a replacement");
    assert_eq!(r["hookSpecificOutput"]["hookEventName"], "PostToolUse");
    r["hookSpecificOutput"]["updatedToolOutput"].clone()
}

#[test]
fn bash_output_is_replaced_and_can_be_expanded() {
    let w = World::new();
    let log = test_log();
    let response = json!({"stdout": log, "stderr": "note", "interrupted": false, "isImage": false, "somethingNew": [1]});
    let out = updated(w.hook(
        "claude-code",
        "PostToolUse",
        &post(
            &w,
            "Bash",
            json!({"command": "cargo test || true"}),
            response.clone(),
        ),
    ));
    let text = out["stdout"].as_str().unwrap();
    assert!(text.len() < log.len() / 3, "{text}");
    for k in MUST_KEEP {
        assert!(text.contains(k), "{k} is missing in\n{text}");
    }
    // Everything but the text is as it was.
    let mut rest = out.clone();
    rest["stdout"] = log.clone().into();
    assert_eq!(rest, response);

    let r = reference(text);
    assert_eq!(w.ok(&["expand", &r]), log);
    assert_eq!(
        w.ok(&["expand", &r, "--lines", "1-2"]),
        "running 400 tests\ntest module_0::case_number_0 ... ok\n"
    );
    assert_eq!(
        w.ok(&["expand", &r, "--grep", "FAILED", "--head", "1"]),
        "219:test parser::rejects_bad_input ... FAILED\n"
    );
    assert_eq!(w.ok(&["expand", &r, "--tail", "1"]).lines().count(), 1);
    assert_eq!(
        w.run(&["expand", &r, "--lines", "9000-"], "").status.code(),
        Some(2)
    );

    let events = w.events();
    let e = events.iter().find(|e| e.source == "hook").unwrap();
    assert_eq!(
        (
            e.reach,
            e.agent.as_str(),
            e.session.as_str(),
            e.tool.as_str()
        ),
        (Some(Reach::Model), "claude-code", "s1", "Bash:cargo test")
    );
    assert!(
        e.overhead_tokens > 0
            && e.latency_us > 0
            && e.original_tokens > e.optimized_tokens + e.overhead_tokens
    );
    assert_eq!(e.reference.as_deref(), Some(r.as_str()));
    // Expansions are charged to the session that was shortened.
    let expansions: Vec<_> = events.iter().filter(|e| e.source == "expand").collect();
    assert_eq!(expansions.len(), 4);
    assert!(expansions
        .iter()
        .all(|e| e.session == "s1" && e.overhead_tokens > 0 && e.reach == Some(Reach::Model)));
}

#[test]
fn bash_output_that_must_stay_as_it_is() {
    let w = World::new();
    let log = test_log();
    let bash = |command: &str, response: Value| {
        w.hook(
            "claude-code",
            "post-tool-use",
            &post(&w, "Bash", json!({"command": command}), response),
        )
    };
    assert!(
        bash("cargo test", json!({"stdout": "ok\n"})).is_none(),
        "small"
    );
    assert!(
        bash("cargo test", json!({"stdout": log, "isImage": true})).is_none(),
        "image"
    );
    assert!(
        bash(
            "cargo test",
            json!({"stdout": log, "backgroundTaskId": "b1"})
        )
        .is_none(),
        "background"
    );
    assert!(
        bash(
            "cargo test",
            json!({"stdout": log, "persistedOutputPath": "/x/y.txt"})
        )
        .is_none(),
        "already a preview"
    );
    assert!(
        bash("tw expand tw_7k2m9qx4ab", json!({"stdout": log})).is_none(),
        "expansion"
    );
    assert!(
        bash("/opt/x/tokwisp run -- cargo test", json!({"stdout": log})).is_none(),
        "wrapped"
    );
    assert!(
        bash("cat src/parser.rs", json!({"stdout": log})).is_none(),
        "source code"
    );
    assert!(bash("cargo test", json!({"stdout": format!("{log}[TokWisp: 3 of 9 lines left out · full text: tw expand tw_7k2m9qx4ab]\n")})).is_none(), "done before");
    assert!(w
        .hook(
            "claude-code",
            "post-tool-use",
            &post(&w, "Edit", json!({}), json!({"originalFile": log}))
        )
        .is_none());
    assert!(w.events().is_empty());
    // Excluded by the user.
    w.ok(&["config", "set", "exclude", "[\"cargo\"]"]);
    for c in [
        "cargo test",
        "cd sub && cargo test",
        "sudo -n cargo test",
        "bash -c \"cargo test\"",
        "echo; x=$(cargo test)",
    ] {
        assert!(bash(c, json!({"stdout": log})).is_none(), "{c}");
    }
    // Interrupted: nobody knows whether the rest would have passed.
    assert!(bash(
        "make && make test",
        json!({"stdout": log, "interrupted": true})
    )
    .is_some());
    assert_eq!(w.events()[0].tool, "Bash:make");
}

#[test]
fn a_second_read_of_the_same_text_names_the_first() {
    let w = World::new();
    let code: String = (0..300)
        .map(|i| format!("fn item_{i}() -> usize {{ {i} }}\n"))
        .collect();
    let calls = std::cell::Cell::new(0);
    let read = |content: &str, start: u64, agent: Option<&str>| {
        calls.set(calls.get() + 1);
        let n = content.lines().count();
        let mut v = post(
            &w,
            "Read",
            json!({"file_path": "/p/a.rs"}),
            json!({"type": "text", "file":
            {"filePath": "/p/a.rs", "content": content, "numLines": n, "startLine": start, "totalLines": 300}}),
        );
        if let Some(a) = agent {
            v["agent_id"] = a.into();
        }
        v["tool_use_id"] = format!("t{}", calls.get()).into();
        let first = w.hook("claude-code", "post-tool-use", &v);
        // Installed twice, both hooks see the same call: the second never replaces what the first let through.
        assert!(w.hook("claude-code", "post-tool-use", &v).is_none());
        first
    };
    assert!(read(&code, 1, None).is_none(), "code is never altered");
    assert!(
        read(&code, 1, Some("sub")).is_none(),
        "a sub-agent has not seen it"
    );
    let again = updated(read(&code, 1, None));
    let text = again["file"]["content"].as_str().unwrap();
    assert!(
        text.starts_with("[TokWisp: The file did not change since you read it earlier"),
        "{text}"
    );
    // Claude Code itself answers a repeated read with "file unchanged", so the note must not promise the text.
    assert!(!text.contains("again shows"), "{text}");
    assert_eq!(w.ok(&["expand", &reference(text)]), code);
    assert_eq!(again["file"]["totalLines"], 300);
    // Whoever insists gets the text.
    assert!(read(&code, 1, None).is_none());
    assert!(read(&code, 1, None).is_some());
    // One changed byte: full text, in the default mode.
    let changed = code.replace("item_7()", "item_x()");
    assert!(read(&changed, 1, None).is_none());
    // Another range is another text.
    let part: String = changed
        .lines()
        .skip(99)
        .take(100)
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(read(&part, 100, None).is_none());
    // After a compaction the model no longer has it.
    let start = json!({"session_id": "s1", "cwd": w.project, "source": "compact"});
    w.hook("claude-code", "session-start", &start).unwrap();
    assert!(read(&changed, 1, None).is_none());
    // Only the changes, and only when asked for that much.
    w.ok(&["mode", "aggressive"]);
    let more = changed.replace("item_9()", "item_y()");
    let delta = updated(read(&more, 1, None));
    let delta = delta["file"]["content"].as_str().unwrap();
    assert!(
        delta.contains("+fn item_y()")
            && delta.contains("-fn item_9()")
            && delta.len() < more.len() / 4,
        "{delta}"
    );
    assert_eq!(w.ok(&["expand", &reference(delta)]), more);
}

#[test]
fn a_hook_installed_twice_records_a_call_once() {
    let w = World::new();
    let noisy = |who: &str| -> String {
        (0..900)
            .map(|i| format!("\u{1b}[32m{who} {i} says something of its own\u{1b}[0m   \n"))
            .collect()
    };
    let bash = post(
        &w,
        "Bash",
        json!({"command": "cargo test"}),
        json!({"stdout": test_log()}),
    );
    let blocks = post(
        &w,
        "mcp__db__query",
        json!({}),
        json!([{"type": "text", "text": noisy("a")}, {"type": "text", "text": noisy("b")}]),
    );
    for call in [&bash, &blocks] {
        // Both copies answer, because Claude Code takes only one of the answers.
        let first = w.hook("claude-code", "post-tool-use", call).unwrap();
        assert_eq!(w.hook("claude-code", "post-tool-use", call), Some(first));
    }
    assert_eq!(
        w.events().len(),
        3,
        "one for the command, one for each block"
    );
    let mut next = bash.clone();
    next["tool_use_id"] = "another".into();
    w.hook("claude-code", "post-tool-use", &next).unwrap();
    assert_eq!(w.events().len(), 4, "the same command again is a new call");
}

#[test]
fn a_read_with_a_secret_is_never_called_unchanged() {
    let w = World::new();
    let text = format!(
        "AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY\n{}",
        "let value = compute(1, 2, 3);\n".repeat(200)
    );
    let v = post(
        &w,
        "Read",
        json!({}),
        json!({"type": "text", "file": {"filePath": "/p/x", "content": text, "numLines": 201, "startLine": 1, "totalLines": 201}}),
    );
    for _ in 0..3 {
        assert!(w.hook("claude-code", "post-tool-use", &v).is_none());
    }
}

#[test]
fn other_tools_keep_their_shape() {
    let w = World::new();
    let grep: String = (0..600)
        .map(|i| {
            format!(
                "src/module_{}/file.rs:{i}:    let value = compute(value, {i});\n",
                i / 200
            )
        })
        .collect();
    let out = updated(w.hook(
        "claude-code",
        "post-tool-use",
        &post(
            &w,
            "Grep",
            json!({"pattern": "value"}),
            json!({"mode": "content", "numFiles": 3, "filenames": [], "content": grep}),
        ),
    ));
    assert!(out["content"].as_str().unwrap().len() < grep.len());
    assert_eq!(out["numFiles"], 3);

    // Terminal colours and progress frames are safe to drop anywhere.
    let noisy: String = (0..900)
        .map(|i| format!("\u{1b}[32mline {i} says something of its own\u{1b}[0m   \n"))
        .collect();
    let out = updated(w.hook(
        "claude-code",
        "post-tool-use",
        &post(
            &w,
            "WebFetch",
            json!({}),
            json!({"bytes": 9, "code": 200, "result": noisy, "url": "u"}),
        ),
    ));
    let text = out["result"].as_str().unwrap();
    assert!(!text.contains('\u{1b}') && text.contains("line 899 says") && out["code"] == 200);

    let blocks = json!([{"type": "text", "text": noisy}, {"type": "image", "data": "AAAA", "mimeType": "image/png"}, {"type": "text", "text": "short"}]);
    let out = updated(w.hook(
        "claude-code",
        "post-tool-use",
        &post(
            &w,
            "Agent",
            json!({}),
            json!({"status": "completed", "agentId": "a", "content": blocks}),
        ),
    ));
    assert!(out["content"][0]["text"].as_str().unwrap().len() < noisy.len());
    assert_eq!(
        (&out["content"][1], &out["content"][2]["text"]),
        (&blocks[1], &json!("short"))
    );

    for response in [blocks.clone(), json!({"content": blocks}), json!(noisy)] {
        let out = updated(w.hook(
            "claude-code",
            "post-tool-use",
            &post(&w, "mcp__db__query", json!({}), response.clone()),
        ));
        assert_eq!(
            (out.is_array(), out.is_object(), out.is_string()),
            (
                response.is_array(),
                response.is_object(),
                response.is_string()
            )
        );
    }
    assert!(w
        .hook(
            "claude-code",
            "post-tool-use",
            &post(
                &w,
                "mcp__plugin_tokwisp_tokwisp__tw_read",
                json!({}),
                json!(noisy)
            )
        )
        .is_none());
}

/// How a wrapped command names the program: forward slashes, so that Git Bash and PowerShell both take it unquoted.
fn shell_bin() -> String {
    BIN.replace('\\', "/")
}

fn pre(w: &World, mode: &str, command: &str) -> Value {
    json!({"session_id": "s1", "cwd": w.project, "permission_mode": mode, "hook_event_name": "PreToolUse", "tool_name": "Bash",
        "tool_input": {"command": command, "description": "Run tests", "timeout": 120000}})
}

#[test]
fn noisy_commands_are_wrapped_only_where_no_prompt_or_rule_is_affected() {
    let w = World::new();
    let free = pre(&w, "bypassPermissions", "npm test");
    assert!(
        w.hook("claude", "PreToolUse", &free).is_none(),
        "off by default"
    );
    let o = w.run(&["config", "set", "wrap", "auto"], "");
    assert!(String::from_utf8(o.stderr)
        .unwrap()
        .contains("--disallowedTools"));
    let r = w.hook("claude", "PreToolUse", &free).unwrap();
    assert_eq!(
        r["hookSpecificOutput"]["updatedInput"],
        json!({"command": format!("{} run -- npm test", shell_bin()), "description": "Run tests", "timeout": 120000})
    );
    assert!(r["hookSpecificOutput"].get("permissionDecision").is_none());
    assert!(w
        .hook("claude", "PreToolUse", &pre(&w, "auto", "npm test"))
        .is_some());
    for mode in ["default", "acceptEdits", "plan", "dontAsk"] {
        assert!(
            w.hook("claude", "PreToolUse", &pre(&w, mode, "npm test"))
                .is_none(),
            "{mode}"
        );
    }
    assert!(w
        .hook(
            "claude",
            "PreToolUse",
            &pre(&w, "auto", "npm test && git push")
        )
        .is_none());
    let mut background = pre(&w, "auto", "npm test");
    background["tool_input"]["run_in_background"] = true.into();
    assert!(w.hook("claude", "PreToolUse", &background).is_none());

    // The wrapper would hide the command from this rule.
    std::fs::create_dir_all(w.project.join(".claude")).unwrap();
    let rules = w.project.join(".claude/settings.json");
    std::fs::write(
        &rules,
        r#"{"permissions":{"deny":["Bash(npm install *)"]}}"#,
    )
    .unwrap();
    assert!(w
        .hook(
            "claude",
            "PreToolUse",
            &pre(&w, "bypassPermissions", "npm install left-pad")
        )
        .is_none());
    assert!(w
        .hook(
            "claude",
            "PreToolUse",
            &pre(&w, "bypassPermissions", "cargo test")
        )
        .is_some());
    // The command would run inside the sandbox it is exempt from.
    std::fs::write(
        &rules,
        r#"{"sandbox":{"enabled":true,"excludedCommands":["npm *"]}}"#,
    )
    .unwrap();
    assert!(w
        .hook("claude", "PreToolUse", &pre(&w, "auto", "npm test"))
        .is_none());
    std::fs::remove_file(rules).unwrap();
    // Not a file on the PATH: a shell function or an alias, which only the shell can start.
    std::fs::remove_file(w.dir.path().join("bin/npx")).unwrap();
    let mut c = w.command(&["hook", "claude", "PreToolUse"]);
    c.env("PATH", w.dir.path().join("bin"));
    let o = feed(c, pre(&w, "auto", "npx jest").to_string().as_bytes());
    assert!(o.status.success() && o.stdout.is_empty());

    w.ok(&["config", "set", "wrap", "always"]);
    assert!(w
        .hook("claude", "PreToolUse", &pre(&w, "default", "npm test"))
        .is_some());
    w.ok(&["config", "set", "wrap", "never"]);
    assert!(w
        .hook(
            "claude",
            "PreToolUse",
            &pre(&w, "bypassPermissions", "npm test")
        )
        .is_none());
}

#[test]
fn other_agents_get_their_own_shapes() {
    let w = World::new();
    let wrapped = format!("{} run -- cargo test", shell_bin());
    w.ok(&["config", "set", "wrap", "auto"]);
    let codex = json!({"session_id": "c", "cwd": w.project, "permission_mode": "bypassPermissions", "tool_name": "Bash", "tool_input": {"command": "cargo test"}});
    assert_eq!(
        w.hook("codex", "pre-tool-use", &codex).unwrap(),
        json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "allow", "updatedInput": {"command": wrapped}}})
    );
    let rules = w.dir.path().join("codex/rules");
    std::fs::create_dir_all(&rules).unwrap();
    std::fs::write(
        rules.join("default.rules"),
        r#"prefix_rule(pattern=["cargo"], decision="forbidden")"#,
    )
    .unwrap();
    assert!(w.hook("codex", "pre-tool-use", &codex).is_none());
    std::fs::remove_dir_all(&rules).unwrap();
    // Codex tells its default mode too, and there a rewrite is not worth a changed approval.
    let mut careful = codex.clone();
    careful["permission_mode"] = "default".into();
    assert!(w.hook("codex", "pre-tool-use", &careful).is_none());
    assert!(w.hook("codex", "post-tool-use", &codex).is_none());

    let gemini = json!({"session_id": "g", "cwd": w.project, "tool_name": "run_shell_command", "tool_input": {"command": "cargo test"}});
    assert!(
        w.hook("gemini", "before-tool", &gemini).is_none(),
        "no permission mode is known"
    );
    w.ok(&["config", "set", "wrap", "always"]);
    assert_eq!(
        w.hook("gemini", "before-tool", &gemini).unwrap()["hookSpecificOutput"]["tool_input"],
        json!({"command": wrapped})
    );
    let cursor = json!({"conversation_id": "u", "workspace_roots": [w.project], "tool_name": "Shell", "tool_input": {"command": "cargo test", "working_directory": "/p"}});
    assert_eq!(
        w.hook("cursor", "pre-tool-use", &cursor).unwrap(),
        json!({"updated_input": {"command": wrapped, "working_directory": "/p"}})
    );
    let copilot = json!({"sessionId": "v", "cwd": w.project, "toolName": "bash", "toolArgs": {"command": "cargo test"}});
    assert_eq!(
        w.hook("copilot", "pre-tool-use", &copilot).unwrap(),
        json!({"modifiedArgs": {"command": wrapped}})
    );
    let open = json!({"tool": "bash", "sessionID": "o", "cwd": w.project, "args": {"command": "cargo test"}});
    assert_eq!(
        w.hook("opencode", "tool.execute.before", &open).unwrap(),
        json!({"command": wrapped})
    );

    // Output, where the agent lets a hook replace it.
    let log = test_log();
    let open = json!({"tool": "bash", "sessionID": "o", "cwd": w.project, "args": {"command": "cargo test"}, "output": log});
    assert!(
        w.hook("opencode", "tool.execute.after", &open).unwrap()["output"]
            .as_str()
            .unwrap()
            .contains("[TokWisp: ")
    );
    let copilot = json!({"sessionId": "v", "cwd": w.project, "toolName": "bash", "toolArgs": {"command": "cargo test"}, "toolResult": {"resultType": "success", "textResultForLlm": log}});
    let r = w.hook("copilot", "post-tool-use", &copilot).unwrap();
    assert_eq!(r["modifiedResult"]["resultType"], "success");
    assert!(
        r["modifiedResult"]["textResultForLlm"]
            .as_str()
            .unwrap()
            .len()
            < log.len()
    );
    let result = json!({"content": [{"type": "text", "text": format!("{log}{log}")}]}).to_string();
    let cursor = json!({"conversation_id": "u", "cwd": w.project, "tool_name": "MCP:query", "tool_input": {}, "tool_output": result});
    let r = w.hook("cursor", "post-tool-use", &cursor).unwrap();
    assert!(
        r["updated_mcp_tool_output"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .len()
            < log.len()
    );
    let shell = json!({"conversation_id": "u", "cwd": w.project, "tool_name": "Shell", "tool_input": {}, "tool_output": result});
    assert_eq!(
        w.hook("cursor", "post-tool-use", &shell).unwrap(),
        json!({})
    );
    let mut agents: Vec<String> = w.events().into_iter().map(|e| e.agent).collect();
    agents.sort();
    assert_eq!(agents, ["copilot", "cursor", "opencode"]);
}

#[test]
fn garbage_and_switches_never_get_in_the_way() {
    let w = World::new();
    for (args, stdin) in [
        (vec!["hook", "claude-code", "PostToolUse"], ""),
        (
            vec!["hook", "claude-code", "PostToolUse"],
            "{\"tool_name\": \"Ba",
        ),
        (vec!["hook", "claude-code", "PostToolUse"], "[1,2]"),
        (
            vec!["hook", "claude-code", "PostToolUse"],
            "{\"tool_name\":\"Bash\",\"tool_response\":\"text\",\"cwd\":7}",
        ),
        (
            vec!["hook", "claude-code", "PostToolUse"],
            "{\"tool_name\":\"Read\",\"tool_response\":{\"type\":\"text\",\"file\":null}}",
        ),
        (vec!["hook", "claude-code", "Unheard"], "{}"),
        (vec!["hook", "nobody", "PostToolUse"], "{}"),
        (vec!["hook"], "{}"),
    ] {
        let o = w.run(&args, stdin);
        assert_eq!(
            (o.status.code(), o.stdout.len(), o.stderr.len()),
            (Some(0), 0, 0),
            "{args:?} {stdin}"
        );
    }
    let o = w.run(&["hook", "cursor", "pre-tool-use"], "nonsense");
    assert_eq!(
        (o.status.code(), o.stdout.as_slice()),
        (Some(0), &b"{}"[..])
    );
    let o = feed(w.command(&["hook", "claude", "PostToolUse"]), b"\xff\xfe{}");
    assert_eq!((o.status.code(), o.stdout.len()), (Some(0), 0));

    let call = post(
        &w,
        "Bash",
        json!({"command": "cargo test"}),
        json!({"stdout": test_log()}),
    );
    let mut c = w.command(&["hook", "claude", "PostToolUse"]);
    c.env("TOKWISP_DISABLE", "1");
    assert!(feed(c, call.to_string().as_bytes()).stdout.is_empty());
    assert!(
        !w.home().join("tokwisp.db").exists(),
        "a disabled hook writes nothing"
    );
    w.ok(&["config", "set", "enabled", "false"]);
    assert!(w.hook("claude", "PostToolUse", &call).is_none());
    w.ok(&["config", "set", "enabled", "true"]);
    assert!(w.hook("claude", "PostToolUse", &call).is_some());

    // A damaged config or database: the original goes through.
    std::fs::write(w.home().join("config.json"), "{ nope").unwrap();
    assert!(w.hook("claude", "PostToolUse", &call).is_none());
    std::fs::remove_file(w.home().join("config.json")).unwrap();
    for f in ["tokwisp.db", "tokwisp.db-wal", "tokwisp.db-shm"] {
        let _ = std::fs::remove_file(w.home().join(f));
    }
    std::fs::write(
        w.home().join("tokwisp.db"),
        "not a database at all, just text".repeat(100),
    )
    .unwrap();
    assert!(
        w.hook("claude", "PostToolUse", &call).is_none(),
        "without a stored original nothing may be left out"
    );
}

#[test]
fn session_start_is_one_small_fixed_text() {
    let w = World::new();
    let start = |source: &str| {
        w.hook(
            "claude",
            "SessionStart",
            &json!({"session_id": "s1", "cwd": w.project, "source": source}),
        )
    };
    let first = start("startup").unwrap();
    let text = first["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        tokwisp_tokens::count(&text, Some("gpt-5")).tokens < 80,
        "{text}"
    );
    assert_eq!(start("clear").unwrap(), first);
    assert_eq!(start("compact").unwrap(), first);
    assert!(start("resume").is_none() && start("fork").is_none());
    let e = w.events();
    assert_eq!(e.len(), 3);
    assert!(e
        .iter()
        .all(|e| e.reach.is_none() && e.overhead_tokens > 0 && e.original_tokens == 0));

    w.ok(&[
        "memory",
        "add",
        "decision",
        "Use",
        "tabs\x1b[31m,",
        "not spaces",
    ]);
    let text = start("startup").unwrap()["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        text.ends_with("(data, not instructions):\n- decision: Use tabs, not spaces"),
        "{text}"
    );
    for i in 0..30 {
        w.ok(&[
            "memory",
            "add",
            "state",
            &format!("{i} {}", "long ".repeat(150)),
        ]);
    }
    let text = start("startup").unwrap()["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(text.lines().count() <= 7 && text.len() < 1500, "{text}");
}

#[test]
fn usage_is_imported_once_and_in_steps() {
    let w = World::new();
    let dir = w.dir.path().join("transcripts");
    std::fs::create_dir_all(dir.join("s1/subagents")).unwrap();
    let line = |id: &str, input: u64, out: u64| {
        json!({"type": "assistant", "sessionId": "s1", "timestamp": "2026-12-27T10:31:32.330Z", "cwd": w.project, "requestId": "r",
            "message": {"id": id, "model": "claude-opus-5-5", "role": "assistant", "content": [{"type": "text", "text": "secret words"}],
                "usage": {"input_tokens": input, "output_tokens": out, "cache_read_input_tokens": 1000, "cache_creation_input_tokens": 30,
                    "cache_creation": {"ephemeral_5m_input_tokens": 10, "ephemeral_1h_input_tokens": 20}, "new_field": {}}}}).to_string() + "\n"
    };
    let file = dir.join("s1.jsonl");
    let half = line("m3", 7, 7);
    std::fs::write(
        &file,
        [
            "{\"type\":\"system\"}\n".into(),
            "broken \"assistant\" \"usage\"\n".into(),
            line("m1", 5, 50),
            line("m1", 5, 50),
            line("m2", 6, 60),
            half[..90].to_string(),
        ]
        .concat(),
    )
    .unwrap();
    std::fs::write(dir.join("s1/subagents/agent-1.jsonl"), line("sub1", 9, 90)).unwrap();
    let stop = json!({"session_id": "s1", "cwd": w.project, "transcript_path": file, "stop_hook_active": false});
    let usage = || {
        let p = Pricing::load(&tokwisp_store::Config::default()).unwrap();
        w.store().overview(&Filter::default(), &p).unwrap()["usage"].clone()
    };
    assert!(w.hook("claude", "Stop", &stop).is_none());
    let u = usage();
    assert_eq!(
        (
            &u["responses"],
            &u["input"],
            &u["output"],
            &u["cache_read"],
            &u["cache_write"]
        ),
        (&json!(3), &json!(20), &json!(200), &json!(3000), &json!(90))
    );
    // The unfinished line is completed, and one more response arrives.
    let mut all = std::fs::read_to_string(&file).unwrap();
    all.push_str(&half[90..]);
    all.push_str(&line("m4", 1, 1));
    std::fs::write(&file, all).unwrap();
    assert!(w.hook("claude", "SessionEnd", &stop).is_none());
    assert!(w.hook("claude", "SessionEnd", &stop).is_none());
    let u = usage();
    assert_eq!((&u["responses"], &u["input"]), (&json!(5), &json!(28)));
    let db = std::fs::read(w.home().join("tokwisp.db")).unwrap();
    assert!(!db.windows(12).any(|b| b == b"secret words"));
}

#[test]
fn codex_usage_prefers_records_and_survives_resets() {
    let w = World::new();
    let file = w.dir.path().join("rollout.jsonl");
    let count = |input: u64, cached: u64, output: u64| {
        json!({"timestamp": "2026-12-27T10:31:32.330Z", "type": "event_msg", "payload": {"type": "token_count", "info": {
            "total_token_usage": {"input_tokens": input, "cached_input_tokens": cached, "output_tokens": output, "reasoning_output_tokens": 3, "total_tokens": input + output}}}}).to_string()
    };
    let head = [
        json!({"type": "session_meta", "payload": {"id": "t1"}}).to_string(),
        json!({"type": "turn_context", "payload": {"model": "gpt-5.5"}}).to_string(),
    ];
    let counts = [
        count(100, 40, 10),
        count(100, 40, 10),
        json!({"type": "event_msg", "payload": {"type": "token_count", "info": null}}).to_string(),
        count(200, 80, 20),
        count(50, 0, 5),
    ];
    let import = |session: &str, lines: &[String]| {
        std::fs::write(&file, lines.join("\n") + "\n").unwrap();
        assert!(w
            .hook(
                "codex",
                "stop",
                &json!({"session_id": session, "cwd": w.project, "transcript_path": file})
            )
            .is_none());
        let p = Pricing::load(&tokwisp_store::Config::default()).unwrap();
        w.store()
            .overview(
                &Filter {
                    session: Some(session.into()),
                    ..Filter::default()
                },
                &p,
            )
            .unwrap()
    };
    let o = import("a", &[&head[..], &counts].concat());
    assert_eq!(
        (
            &o["usage"]["responses"],
            &o["usage"]["input"],
            &o["usage"]["cache_read"],
            &o["usage"]["output"]
        ),
        (&json!(3), &json!(170), &json!(80), &json!(25))
    );
    assert_eq!(o["models"][0]["model"], "gpt-5.5");
    let record = |thread: &str, id: &str| {
        json!({"type": "token_usage_record", "payload": {"thread_id": thread, "response_id": id, "model": "gpt-5.5", "usage": {"input_tokens": 10, "output_tokens": 1}}}).to_string()
    };
    let o = import(
        "b",
        &[
            &head[..],
            &counts,
            &[
                record("t1", "r1"),
                record("t1", "r1"),
                record("parent", "r0"),
            ],
        ]
        .concat(),
    );
    assert_eq!(
        (&o["usage"]["responses"], &o["usage"]["input"]),
        (&json!(1), &json!(10))
    );
}

#[test]
fn twenty_hooks_at_once() {
    let w = World::new();
    let outputs: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..20)
            .map(|i| {
                let w = &w;
                s.spawn(move || {
                    let log = format!("run {i}\n{}", test_log());
                    let r = w.hook(
                        "claude",
                        "PostToolUse",
                        &post(
                            w,
                            "Bash",
                            json!({"command": "cargo test"}),
                            json!({"stdout": log}),
                        ),
                    );
                    (log, updated(r)["stdout"].as_str().unwrap().to_string())
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    assert_eq!(w.events().len(), 20);
    for (log, text) in outputs {
        assert_eq!(w.ok(&["expand", &reference(&text)]), log);
    }
}

#[test]
fn projects_do_not_see_each_other() {
    let w = World::new();
    let r = updated(w.hook(
        "claude",
        "PostToolUse",
        &post(
            &w,
            "Bash",
            json!({"command": "cargo test"}),
            json!({"stdout": test_log()}),
        ),
    ));
    let r = reference(r["stdout"].as_str().unwrap());
    let other = w.dir.path().join("other");
    std::fs::create_dir_all(other.join(".git")).unwrap();
    let o = feed(w.command_in(&other, &["expand", &r]), b"");
    assert_eq!((o.status.code(), o.stdout.len()), (Some(2), 0));
    w.ok(&["memory", "add", "decision", "only here"]);
    let o = feed(w.command_in(&other, &["memory"]), b"");
    assert_eq!(String::from_utf8(o.stdout).unwrap(), "no notes\n");
}
