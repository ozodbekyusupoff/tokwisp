//! The MCP server over its real stdin and stdout, in both protocol eras.
mod engine_common;
use engine_common::*;
use serde_json::{json, Value};

/// Sends lines, closes stdin, returns every answer.
fn talk(w: &World, lines: &[String]) -> Vec<Value> {
    let o = w.run(&["mcp"], &(lines.join("\n") + "\n"));
    assert!(o.status.success());
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).expect("only JSON on stdout"))
        .collect()
}
fn by_id(all: &[Value], id: Value) -> &Value {
    all.iter()
        .find(|v| v["id"] == id)
        .unwrap_or_else(|| panic!("no answer to {id}"))
}
fn call(id: u64, name: &str, arguments: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}}).to_string()
}
fn text(all: &[Value], id: u64) -> (String, bool) {
    let r = &by_id(all, id.into())["result"];
    (
        r["content"][0]["text"].as_str().unwrap().into(),
        r["isError"].as_bool().unwrap(),
    )
}
fn project() -> World {
    let w = World::new();
    std::fs::create_dir_all(w.project.join("src")).unwrap();
    let body: String = (0..200)
        .map(|i| {
            format!(
                "/// Item number {i}.\npub fn item_{i}(x: usize) -> usize {{\n    x + {i}\n}}\n\n"
            )
        })
        .collect();
    std::fs::write(w.project.join("src/big.rs"), body).unwrap();
    std::fs::write(
        w.project.join("src/main.rs"),
        "mod big;\nfn main() {\n    println!(\"{}\", big::item_7(1));\n}\n",
    )
    .unwrap();
    std::fs::write(w.project.join(".env"), "PASSWORD=hunter2hunter2\n").unwrap();
    std::fs::write(w.dir.path().join("outside.txt"), "outside secret\n").unwrap();
    w
}

#[test]
fn legacy_session() {
    let w = project();
    let all = talk(&w, &[
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "claude-code", "version": "2"}}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "id": "list", "method": "tools/list"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "ping"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list", "params": {"_meta": {"progressToken": 1}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}).to_string(),
        "{broken".into(),
        "[]".into(),
        json!({"jsonrpc": "2.0", "id": null, "method": "ping"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "nope"}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "tw_read", "arguments": 3}}).to_string(),
    ]);
    assert_eq!(all.len(), 10);
    let init = &by_id(&all, 0.into())["result"];
    assert_eq!(
        (&init["protocolVersion"], &init["capabilities"]),
        (&json!("2025-06-18"), &json!({"tools": {}}))
    );
    let list = &by_id(&all, "list".into())["result"];
    assert_eq!(list["tools"].as_array().unwrap().len(), 10);
    assert!(list.get("resultType").is_none());
    assert_eq!(by_id(&all, 2.into())["result"], json!({}));
    assert_eq!(by_id(&all, 3.into())["error"]["code"], -32601);
    assert_eq!(
        by_id(&all, 4.into())["result"]["protocolVersion"],
        "2025-11-25"
    );
    let codes: Vec<i64> = all
        .iter()
        .filter(|v| v.get("id").is_none())
        .map(|v| v["error"]["code"].as_i64().unwrap())
        .collect();
    assert_eq!(codes, [-32700, -32600, -32600]);
    assert_eq!(by_id(&all, 5.into())["error"]["code"], -32602);
    assert_eq!(by_id(&all, 6.into())["error"]["code"], -32602);
}

#[test]
fn modern_session() {
    let w = project();
    let meta = |v: &str| json!({"io.modelcontextprotocol/protocolVersion": v, "io.modelcontextprotocol/clientCapabilities": {}, "io.modelcontextprotocol/clientInfo": {"name": "x", "version": "1"}});
    let ask = |id: u64, method: &str, mut params: Value, version: &str| {
        params["_meta"] = meta(version);
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
    };
    let all = talk(
        &w,
        &[
            ask(1, "server/discover", json!({}), "2026-07-28"),
            ask(2, "tools/list", json!({}), "2026-07-28"),
            ask(
                3,
                "tools/call",
                json!({"name": "tw_outline", "arguments": {"path": "src/main.rs"}}),
                "2026-07-28",
            ),
            ask(4, "tools/list", json!({}), "1900-01-01"),
            ask(5, "ping", json!({}), "2026-07-28"),
            json!({"jsonrpc": "2.0", "id": 6, "method": "server/discover"}).to_string(),
        ],
    );
    let d = &by_id(&all, 1.into())["result"];
    assert_eq!(
        (
            &d["resultType"],
            &d["supportedVersions"][0],
            &d["cacheScope"]
        ),
        (&json!("complete"), &json!("2026-07-28"), &json!("public"))
    );
    assert!(
        d["ttlMs"].is_u64()
            && d["_meta"]["io.modelcontextprotocol/serverInfo"]["name"] == "tokwisp"
    );
    assert!(by_id(&all, 2.into())["result"]["ttlMs"].is_u64());
    let c = &by_id(&all, 3.into())["result"];
    assert_eq!(
        (&c["resultType"], &c["isError"], c.get("ttlMs")),
        (&json!("complete"), &json!(false), None)
    );
    let e = &by_id(&all, 4.into())["error"];
    assert_eq!(
        (&e["code"], &e["data"]["requested"]),
        (&json!(-32022), &json!("1900-01-01"))
    );
    assert_eq!(by_id(&all, 5.into())["error"]["code"], -32601);
    assert_eq!(by_id(&all, 6.into())["error"]["code"], -32602);
}

#[test]
fn reading_code() {
    let w = project();
    let all = talk(
        &w,
        &[
            call(
                1,
                "tw_read",
                json!({"path": "src/big.rs", "symbol": "item_7"}),
            ),
            call(2, "tw_read", json!({"path": "src/big.rs", "lines": "1-3"})),
            call(3, "tw_read", json!({"path": "src/big.rs"})),
            call(4, "tw_read", json!({"path": "src/main.rs"})),
            call(5, "tw_outline", json!({"path": "src/big.rs"})),
            call(6, "tw_symbols", json!({"name": "item_7", "refs": true})),
            call(7, "tw_search", json!({"query": "item_42"})),
            call(8, "tw_project_map", json!({})),
            call(
                9,
                "tw_context",
                json!({"task": "change what item_7 returns", "budget": 500}),
            ),
            call(
                10,
                "tw_read",
                json!({"path": "src/big.rs", "symbol": "missing"}),
            ),
            call(11, "tw_read", json!({})),
            call(12, "tw_stats", json!({})),
        ],
    );
    let get = |id| text(&all, id);
    let (t, e) = get(1);
    assert!(
        !e && t.contains("pub fn item_7(x: usize)") && t.contains("x + 7") && !t.contains("item_8"),
        "{t}"
    );
    let (t, _) = get(2);
    assert!(
        t.starts_with("src/big.rs lines 1-3 of 1000\n/// Item number 0.\n"),
        "{t}"
    );
    let (t, _) = get(3);
    assert!(
        t.contains("item_199")
            && !t.contains("x + 199")
            && t.contains("ask for symbol, lines or full"),
        "{t}"
    );
    assert_eq!(
        get(4).0,
        std::fs::read_to_string(w.project.join("src/main.rs")).unwrap()
    );
    assert!(get(5).0.contains("item_0"));
    let (t, e) = get(6);
    assert!(
        !e && t.contains("src/big.rs:") && t.contains("src/main.rs:3"),
        "{t}"
    );
    assert!(get(7).0.contains("src/big.rs"), "{}", get(7).0);
    assert!(get(8).0.contains("big.rs"));
    assert!(get(9).0.contains("item_7"));
    assert!(get(10).1 && get(11).1 && get(11).0.contains("path is missing"));
    assert!(!get(12).1 && get(12).0.contains("estimates"));
    for v in &all {
        let t = v["result"]["content"][0]["text"].as_str().unwrap();
        assert!(tokwisp_tokens::estimate(t) < 8200);
        assert!(!t.contains("hunter2"));
    }
    // No guess about what the agent would have read instead ends up as a saving.
    let events = w.events();
    assert!(events.iter().any(|e| e.kind == "counterfactual"));
    assert!(events
        .iter()
        .all(|e| e.original_tokens == 0 && e.optimized_tokens == 0));
}

#[test]
fn nothing_outside_the_project_and_no_secrets() {
    let w = project();
    let outside = w.dir.path().join("outside.txt");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, w.project.join("link.txt")).unwrap();
        std::os::unix::fs::symlink(w.project.join(".env"), w.project.join("harmless.txt")).unwrap();
        std::os::unix::fs::symlink(w.dir.path(), w.project.join("up")).unwrap();
    }
    let paths = [
        "../outside.txt",
        outside.to_str().unwrap(),
        "link.txt",
        "up/outside.txt",
        ".env",
        "harmless.txt",
        "src/../.env",
        ".git/config",
        "../nothing",
        "/etc/passwd",
        "src",
        "",
    ];
    let mut lines = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        for (j, tool) in ["tw_read", "tw_outline", "tw_diff"].iter().enumerate() {
            if *tool != "tw_diff" || *p != "src" {
                lines.push(call((i * 3 + j) as u64, tool, json!({"path": p, })));
            }
        }
    }
    lines.push(call(
        900,
        "tw_search",
        json!({"query": "hunter2hunter2 PASSWORD"}),
    ));
    let all = talk(&w, &lines);
    assert_eq!(all.len(), lines.len());
    for v in &all {
        let t = v["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            !t.contains("outside secret") && !t.contains("PASSWORD=") && !t.contains("root:"),
            "{v}"
        );
        if v["id"] != 900 && !(v["id"].as_u64().unwrap() == 35) {
            assert_eq!(v["result"]["isError"], true, "{v}");
        }
    }
}

#[test]
fn expand_diff_memory_and_cancel() {
    let w = World::new();
    std::fs::remove_dir_all(w.project.join(".git")).unwrap();
    let git = |args: &[&str]| {
        let o = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(&w.project)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    git(&["init", "-q"]);
    std::fs::write(w.project.join("a.txt"), "one\n").unwrap();
    std::fs::write(w.project.join("server.pem"), "KEY ONE\n").unwrap();
    git(&["add", "-A", "-f"]);
    git(&["commit", "-qm", "x"]);
    std::fs::write(w.project.join("a.txt"), "two\n").unwrap();
    std::fs::write(w.project.join("server.pem"), "KEY TWO\n").unwrap();
    std::fs::write(w.project.join("new.txt"), "n\n").unwrap();
    // Named like a secret, but source code; and a key type the diff has to know as well.
    std::fs::write(w.project.join("credentials_form.ts"), "form\n").unwrap();
    std::fs::write(w.project.join("ID_ECDSA"), "KEY THREE\n").unwrap();
    git(&["add", "-f", "-N", "credentials_form.ts", "ID_ECDSA"]);
    // A program named by the repository must not run.
    git(&["config", "diff.external", "touch pwned"]);

    let call_hook = json!({"session_id": "s1", "cwd": w.project, "tool_name": "Bash", "tool_input": {"command": "cargo test"}, "tool_response": {"stdout": test_log()}});
    let r = w.hook("claude", "PostToolUse", &call_hook).unwrap();
    let r = reference(
        r["hookSpecificOutput"]["updatedToolOutput"]["stdout"]
            .as_str()
            .unwrap(),
    );
    let all = talk(
        &w,
        &[
            call(1, "tw_diff", json!({})),
            call(2, "tw_expand", json!({"ref": r, "grep": "panicked"})),
            call(3, "tw_expand", json!({"ref": "tw_0000000000"})),
            call(4, "tw_expand", json!({"ref": "'; DROP TABLE events; --"})),
            call(
                5,
                "tw_memory",
                json!({"op": "add", "kind": "decision", "text": "Use WAL. token=ghp_0123456789abcdefghijklmnopqrstuvwxyz"}),
            ),
            call(7, "tw_memory", json!({"op": "add"})),
            call(8, "tw_diff", json!({"path": "--output=pwned"})),
        ],
    );
    let (t, e) = text(&all, 1);
    assert!(
        !e && t.contains("+two")
            && t.contains("+form")
            && t.contains("new.txt")
            && !t.contains("KEY"),
        "{t}"
    );
    assert!(!w.project.join("pwned").exists());
    // A huge diff is cut, and its last line still leads to the rest.
    let huge: String = (0..9000)
        .map(|i| format!("row {} is unlike the others\n", i * i))
        .collect();
    std::fs::write(w.project.join("a.txt"), huge).unwrap();
    let t = text(&talk(&w, &[call(1, "tw_diff", json!({}))]), 1).0;
    assert!(tokwisp_tokens::estimate(&t) < 8200);
    assert!(t.lines().last().unwrap().starts_with("[TokWisp: "), "{t}");
    assert!(w.ok(&["expand", &reference(&t)]).contains("row 80982001"));
    // One that can be shortened counts what was really sent, against what Claude Code would have shown.
    let lock: String = (0..60_000)
        .map(|i| format!("    \"version-{i}\": \"{i}\",\n"))
        .collect();
    std::fs::write(w.project.join("package-lock.json"), lock).unwrap();
    git(&["add", "-N", "package-lock.json"]);
    let t = text(&talk(&w, &[call(1, "tw_diff", json!({}))]), 1).0;
    assert!(t.lines().last().unwrap().starts_with("[TokWisp: "), "{t}");
    assert!(w.ok(&["expand", &reference(&t)]).contains("version-59999"));
    assert!(w.events().iter().all(|e| e.optimized_tokens < 8200));
    assert!(text(&all, 2).0.contains("panicked at src/parser.rs:88:9"));
    assert!(text(&all, 3).1 && text(&all, 4).1 && text(&all, 7).1 && text(&all, 8).1);
    let listed = talk(&w, &[call(1, "tw_memory", json!({"op": "list"}))]);
    let t = text(&listed, 1).0;
    assert!(
        t.contains("decision: Use WAL.") && !t.contains("ghp_0123"),
        "{t}"
    );
    // The first expansion belongs to the session that shortened the text.
    let events = w.events();
    let first = events.iter().rfind(|e| e.source == "expand").unwrap();
    assert_eq!(first.session, "s1");
}

#[test]
fn many_calls_at_once_are_all_answered() {
    let w = project();
    let lines: Vec<String> = (0..60)
        .map(|i| match i % 3 {
            0 => call(
                i,
                "tw_read",
                json!({"path": "src/big.rs", "symbol": format!("item_{i}")}),
            ),
            1 => call(i, "tw_search", json!({"query": format!("item_{i}")})),
            _ => call(i, "tw_symbols", json!({"name": format!("item_{i}")})),
        })
        .collect();
    let all = talk(&w, &lines);
    assert_eq!(all.len(), 60);
    for i in 0..60 {
        let (t, e) = text(&all, i);
        assert!(!e && t.contains(&format!("item_{i}")), "{i}: {t}");
    }
}
