//! `tokwisp doctor`: what works, what does not, and the command that fixes it.
use super::agents::{self, Agent};
use super::edit::{self, Statusline};
use super::{files, short, wiring};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tokwisp_store::{home, Config, Store};

#[derive(Clone, Copy, PartialEq)]
enum Level {
    Ok,
    Warn,
    Fail,
}

struct Check {
    name: String,
    level: Level,
    detail: String,
    fix: String,
}

#[derive(Default)]
struct Checks(Vec<Check>);

impl Checks {
    fn add(&mut self, name: &str, level: Level, detail: impl Into<String>, fix: &str) {
        self.0.push(Check {
            name: name.into(),
            level,
            detail: detail.into(),
            fix: fix.into(),
        });
    }
}

pub fn doctor(args: &[String]) -> i32 {
    let args = match super::parse(args, "doctor [--json]", &["--json"], 0) {
        Ok(a) => a,
        Err(code) => return code,
    };
    let mut out = Checks::default();
    let home = home();
    binary(&mut out);
    storage(&mut out, &home);
    round_trip(&mut out);
    if let Ok(bin) = agents::binary() {
        for a in agents::all(&bin, true, Statusline::Keep)
            .iter()
            .filter(|a| a.detected)
        {
            agent(&mut out, &home, a);
        }
    }
    conflicts(&mut out);

    let failed = out.0.iter().any(|c| c.level == Level::Fail);
    if args.has("--json") {
        let list: Vec<Value> = out
            .0
            .iter()
            .map(|c| {
                let level = match c.level {
                    Level::Ok => "ok",
                    Level::Warn => "warn",
                    Level::Fail => "fail",
                };
                json!({"check": c.name, "result": level, "detail": c.detail, "fix": c.fix})
            })
            .collect();
        println!("{}", json!({"ok": !failed, "checks": list}));
    } else {
        for c in &out.0 {
            let mark = match c.level {
                Level::Ok => "ok  ",
                Level::Warn => "warn",
                Level::Fail => "FAIL",
            };
            println!("{mark}  {}: {}", c.name, c.detail);
            if !c.fix.is_empty() {
                println!("      fix: {}", c.fix);
            }
        }
    }
    i32::from(failed)
}

fn binary(out: &mut Checks) {
    let me = match agents::binary() {
        Ok(p) => p,
        Err(e) => return out.add("binary", Level::Fail, e, "install TokWisp again"),
    };
    out.add(
        "binary",
        Level::Ok,
        format!("{} {}", env!("CARGO_PKG_VERSION"), short(&me)),
        "",
    );
    let real = me.canonicalize().ok();
    match agents::on_path("tokwisp").first() {
        None => {
            let dir = me.parent().map(short).unwrap_or_default();
            out.add(
                "PATH",
                Level::Warn,
                "tokwisp is not on your PATH; hooks still work, they use the full path",
                &format!("add {dir} to PATH"),
            );
        }
        Some(p) if p.canonicalize().ok() == real => out.add("PATH", Level::Ok, "tokwisp found", ""),
        Some(p) => out.add(
            "PATH",
            Level::Warn,
            format!("another tokwisp comes first: {}", short(p)),
            "remove the one you do not use, then run `tokwisp init`",
        ),
    }
    match agents::on_path("tw").first() {
        None => out.add(
            "tw",
            Level::Warn,
            format!("the short command `tw` is not on your PATH; notes in shortened text name `{}` instead", crate::cmd::core::me()),
            "run the install script again, or link tw to tokwisp",
        ),
        Some(p) => {
            let mut c = Command::new(p);
            c.arg("--version");
            let v = agents::output(c, Duration::from_secs(5)).unwrap_or_default();
            if v.to_lowercase().contains("tokwisp") {
                out.add("tw", Level::Ok, short(p), "");
            } else {
                out.add(
                    "tw",
                    Level::Warn,
                    format!("{} is a different program", short(p)),
                    "use the full name `tokwisp` instead of `tw`",
                );
            }
        }
    }
}

fn storage(out: &mut Checks, home: &Path) {
    match Config::load(None) {
        Ok(c) if c.enabled => out.add("config", Level::Ok, format!("on, mode {}", c.mode), ""),
        Ok(_) => out.add(
            "config",
            Level::Warn,
            "TokWisp is switched off",
            "tokwisp enable",
        ),
        Err(e) => out.add(
            "config",
            Level::Fail,
            e,
            "correct the file, or run `tokwisp reset`",
        ),
    }
    let session = "tokwisp-doctor";
    let write = Store::open().and_then(|s| {
        s.mark_seen(session, "check", "1", "")?;
        let read = s.seen(session, "check")?;
        s.forget_seen(session)?;
        read.map(|_| ())
            .ok_or("what was written could not be read back".into())
    });
    match write {
        Ok(()) => out.add(
            "database",
            Level::Ok,
            format!("writable, in {}", short(home)),
            "",
        ),
        Err(e) => out.add(
            "database",
            Level::Fail,
            e,
            &format!(
                "check that you own {} and that the disk is not full",
                short(home)
            ),
        ),
    }
}

/// Sends a noisy test log through the real hook command, with a throw-away data directory so that no statistics change.
fn round_trip(out: &mut Checks) {
    const FAILURE: &str = "FAIL src/pay.test.ts:41 expected 200, received 500";
    let run = || -> Result<(usize, usize, Duration), String> {
        let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
        let mut log: String = (0..400)
            .map(|i| format!("PASS src/unit/case_{i}.test.ts (5 ms)\n"))
            .collect();
        log.push_str(FAILURE);
        log.push_str("\nTests: 1 failed, 400 passed, 401 total\n");
        let payload = json!({
            "session_id": "doctor", "cwd": tmp.path(), "hook_event_name": "PostToolUse", "tool_name": "Bash", "tool_use_id": "doctor",
            "tool_input": {"command": "npm test"},
            "tool_response": {"stdout": log, "stderr": "", "interrupted": false, "isImage": false}
        });
        let start = Instant::now();
        let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .args(["hook", "claude-code", "post-tool-use"])
            .env("TOKWISP_HOME", tmp.path().join("home"))
            .current_dir(tmp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        // A hook that stops reading early closes the pipe; its output below says what happened.
        let _ = stdin.write_all(payload.to_string().as_bytes());
        drop(stdin);
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        let took = start.elapsed();
        if !done.status.success() {
            return Err(format!("the hook ended with {}", done.status));
        }
        let reply: Value = serde_json::from_slice(&done.stdout)
            .map_err(|_| "the hook did not answer with JSON".to_string())?;
        let text = reply["hookSpecificOutput"]["updatedToolOutput"]["stdout"]
            .as_str()
            .ok_or("the hook did not shorten a noisy test log")?;
        if !text.contains(FAILURE) {
            return Err("the shortened log lost the failing test".into());
        }
        Ok((log.len(), text.len(), took))
    };
    match run() {
        Ok((before, after, took)) => out.add("hook", Level::Ok, format!("test log {before} -> {after} bytes, failure kept, {} ms", took.as_millis()), ""),
        Err(e) => out.add("hook", Level::Fail, e, "run `tokwisp update`; if it stays, report it at https://github.com/ozodbekyusupoff/tokwisp/issues"),
    }
}

fn agent(out: &mut Checks, home: &Path, a: &Agent) {
    let version = a.version_text();
    if let Some(why) = a.too_old() {
        return out.add(a.name, Level::Fail, why, "");
    }
    let (wired, twice) = (wiring(home, a), installed_twice(a));
    match wired.as_str() {
        w if !twice.is_empty() && !w.starts_with("broken") => out.add(
            a.name,
            Level::Warn,
            format!("the hooks run twice: they are in {}", twice.join(" and in ")),
            &format!("run `tokwisp init --agent {}`; if this stays, remove TokWisp from all but one of these places", a.id),
        ),
        "connected" => out.add(a.name, Level::Ok, format!("connected{version}"), ""),
        "plugin" => out.add(a.name, Level::Ok, format!("connected through the plugin{version}"), ""),
        "outdated" => out.add(a.name, Level::Warn, format!("entries are incomplete, point to another binary or double those of the plugin{version}"), &format!("tokwisp init --agent {}", a.id)),
        "not connected" => out.add(a.name, Level::Warn, format!("installed, not connected{version}"), &format!("tokwisp init --agent {}", a.id)),
        broken => return out.add(a.name, Level::Fail, broken, ""),
    }
    if a.id == "claude" {
        let settings = agents::claude_dir().join("settings.json");
        let v = files::read(&settings)
            .ok()
            .flatten()
            .and_then(|t| edit::read_json(&t))
            .unwrap_or(Value::Null);
        if v["disableAllHooks"] == json!(true) {
            out.add(
                "Claude Code hooks",
                Level::Fail,
                "\"disableAllHooks\" is true, so no hook and no status line runs",
                &format!("remove it from {}", short(&settings)),
            );
        }
    }
    if a.id == "codex" {
        if let Some(program) = &a.program {
            match codex_trust(program) {
                Some(Err(problem)) => out.add(
                    "Codex hook trust",
                    Level::Warn,
                    format!("Codex does not load our hooks: {problem}"),
                    "correct that file, then run `tokwisp init --agent codex`",
                ),
                Some(Ok(t)) if t == "trusted" || t == "managed" => {
                    out.add("Codex hook trust", Level::Ok, t, "")
                }
                Some(Ok(t)) => out.add(
                    "Codex hook trust",
                    Level::Warn,
                    format!("{t}: Codex skips the hook"),
                    "open /hooks in Codex and approve every TokWisp entry",
                ),
                None => {}
            }
        }
    }
}

/// The places our hooks run from when one event has more than one of them, else nothing.
/// Claude Code runs identical commands from several files once; a plugin's copy always counts on its own.
fn installed_twice(a: &Agent) -> Vec<String> {
    let mut files: Vec<PathBuf> = a.files.iter().map(|(p, _)| p.clone()).collect();
    let mut plugin = a.plugin;
    if a.id == "claude" {
        let root = std::env::current_dir().map(|d| tokwisp_store::project_root(&d));
        for f in ["settings.json", "settings.local.json"] {
            let Ok(root) = &root else { continue };
            let f = root.join(".claude").join(f);
            plugin |= agents::claude_plugin(&agents::json_file(&f));
            files.push(f);
        }
    }
    let mut places = vec![];
    let mut hooks = vec![];
    for f in &files {
        let ours = edit::our_hooks(&agents::json_file(f));
        if !ours.is_empty() && !places.contains(&short(f)) {
            places.push(short(f));
        }
        hooks.extend(ours);
    }
    hooks.sort();
    hooks.dedup();
    let twice = hooks.windows(2).any(|w| w[0].0 == w[1].0);
    if plugin && !hooks.is_empty() {
        places.insert(0, "the plugin".into());
    } else if !twice {
        return vec![];
    }
    places
}

/// Asks Codex itself (no model call): the state of our worst hook, or why it has none of ours.
/// None when it says nothing or does not answer in time.
fn codex_trust(program: &Path) -> Option<Result<String, String>> {
    let cwd = std::env::current_dir().ok()?;
    let mut child = Command::new(program)
        .arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
            if v["id"] == json!(2) {
                let _ = tx.send(v);
                return;
            }
        }
    });
    for m in [
        json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "tokwisp", "version": env!("CARGO_PKG_VERSION")}}}),
        json!({"method": "initialized"}),
        json!({"id": 2, "method": "hooks/list", "params": {"cwds": [cwd]}}),
    ] {
        let _ = writeln!(stdin, "{m}");
    }
    let reply = rx.recv_timeout(Duration::from_secs(10)).ok();
    let _ = child.kill();
    let _ = child.wait();
    let reply = reply?;
    let all = |key: &'static str| {
        reply["result"]["data"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(move |d| d[key].as_array().into_iter().flatten())
    };
    let states: Vec<&str> = all("hooks")
        .filter(|h| {
            h["command"]
                .as_str()
                .is_some_and(|c| edit::is_ours(c, "hook"))
                || h["pluginId"]
                    .as_str()
                    .is_some_and(|p| p.starts_with("tokwisp@"))
        })
        .map(|h| {
            if h["enabled"] == json!(false) {
                "switched off"
            } else {
                h["trustStatus"].as_str().unwrap_or("unknown")
            }
        })
        .collect();
    if states.is_empty() {
        // A hooks.json that Codex cannot read is only mentioned here.
        return all("warnings")
            .chain(all("errors"))
            .next()
            .map(|w| Err(w.as_str().map_or(w.to_string(), Into::into)));
    }
    states
        .iter()
        .find(|s| !matches!(**s, "trusted" | "managed"))
        .or(states.first())
        .map(|s| Ok(s.to_string()))
}

/// Two hooks that rewrite the same tool do not chain: one silently wins. So name every other one.
fn conflicts(out: &mut Checks) {
    let dir = agents::claude_dir();
    let load = |p: PathBuf| {
        files::read(&p)
            .ok()
            .flatten()
            .and_then(|t| edit::read_json(&t))
            .unwrap_or(Value::Null)
    };
    let settings = load(dir.join("settings.json"));
    let mut found: Vec<String> = rewriters(&settings["hooks"], &dir)
        .into_iter()
        .map(|c| format!("settings.json: {c}"))
        .collect();
    let installed = load(dir.join("plugins/installed_plugins.json"));
    for (id, copies) in installed["plugins"].as_object().into_iter().flatten() {
        if settings["enabledPlugins"][id] != json!(true) || id.starts_with("tokwisp@") {
            continue;
        }
        let root = PathBuf::from(copies[0]["installPath"].as_str().unwrap_or_default());
        if !rewriters(&load(root.join("hooks/hooks.json"))["hooks"], &root).is_empty() {
            found.push(format!("plugin {id}"));
        }
    }
    if found.is_empty() {
        out.add(
            "other hooks",
            Level::Ok,
            "nothing else rewrites Bash commands or output in Claude Code",
            "",
        );
    } else {
        found.dedup();
        out.add(
            "other hooks",
            Level::Warn,
            format!("also rewrite Bash commands or output: {}", found.join("; ")),
            "keep only one of them on; when two answer, Claude Code uses one and drops the other",
        );
    }
}

/// Commands on Pre/PostToolUse for Bash that contain, or start a script that contains, a rewriting field.
fn rewriters(hooks: &Value, root: &Path) -> Vec<String> {
    const FIELDS: [&str; 3] = ["updatedToolOutput", "updatedInput", "updatedMCPToolOutput"];
    let mut out = vec![];
    for event in ["PreToolUse", "PostToolUse"] {
        for group in hooks[event].as_array().into_iter().flatten() {
            let matcher = group["matcher"].as_str().unwrap_or("*");
            // Over-matching is fine here: a warning is only given if the script really rewrites.
            if !(matcher.is_empty() || matcher.contains("Bash") || matcher.contains('*')) {
                continue;
            }
            for h in group["hooks"].as_array().into_iter().flatten() {
                let args = h["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str);
                let command = h["command"]
                    .as_str()
                    .into_iter()
                    .chain(args)
                    .collect::<Vec<_>>()
                    .join(" ");
                if edit::is_ours(&command, "hook") {
                    continue;
                }
                let full = command
                    .replace("${CLAUDE_PLUGIN_ROOT}", &root.to_string_lossy())
                    .replace("$CLAUDE_PLUGIN_ROOT", &root.to_string_lossy());
                let known = full
                    .split(['/', ' ', '"', '\''])
                    .any(|w| matches!(w, "rtk" | "ponytail" | "context-mode" | "qurt"));
                let scripts = full
                    .split(['"', '\'', ' ', ';'])
                    .filter(|w| w.contains('/'));
                let rewrites = scripts.map(Path::new).any(|p| {
                    p.metadata()
                        .is_ok_and(|m| m.is_file() && m.len() < 5_000_000)
                        && std::fs::read(p).is_ok_and(|b| {
                            let text = String::from_utf8_lossy(&b);
                            FIELDS.iter().any(|f| text.contains(f))
                        })
                });
                if (known || rewrites || FIELDS.iter().any(|f| full.contains(f)))
                    && !out.contains(&command)
                {
                    out.push(command);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_rewriting_hooks_only() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("rewrite.js"),
            "print({updatedToolOutput: x})",
        )
        .unwrap();
        std::fs::write(tmp.path().join("log.js"), "log()").unwrap();
        let hook =
            |m: &str, c: &str| json!({"matcher": m, "hooks": [{"type": "command", "command": c}]});
        let hooks = json!({"PostToolUse": [
            hook("Bash|Read", "node \"${CLAUDE_PLUGIN_ROOT}/rewrite.js\""),
            hook("Bash", "node \"${CLAUDE_PLUGIN_ROOT}/log.js\""),
            hook("Edit", "node \"${CLAUDE_PLUGIN_ROOT}/rewrite.js\""),
            hook("*", "/x/tokwisp hook claude post-tool-use")
        ], "PreToolUse": [hook("Bash", "rtk hook claude")]});
        assert_eq!(
            rewriters(&hooks, tmp.path()),
            [
                "rtk hook claude",
                "node \"${CLAUDE_PLUGIN_ROOT}/rewrite.js\""
            ]
        );
    }
}
