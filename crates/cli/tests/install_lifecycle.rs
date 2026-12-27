//! init -> init -> edits -> uninstall on a throw-away home directory with configs like real users have.
#![cfg(unix)]
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const CLAUDE: &str = r#"{
  // team defaults
  "model": "opus",
  "permissions": { "allow": ["Bash(npm test *)"], "deny": ["Bash(rm *)"] },
  "hooks": {
    "PostToolUse": [
      { "matcher": "Edit|Write", "hooks": [{ "type": "command", "command": "prettier --write" }] } // format
    ],
    "Stop": []
  },
  "statusLine": { "type": "command", "command": "~/bin/my-line.sh", "padding": 0 },
  "env": {}
}
"#;
const CLAUDE_STATE: &str = "{\"numStartups\":41,\"mcpServers\":{\"github\":{\"type\":\"http\",\"url\":\"https://x\"}},\"projects\":{\"/a\":{\"allowedTools\":[]}}}";
const CODEX: &str = "# my codex\nmodel = \"gpt-5.5\"   # fast\n\n[mcp_servers.docs]\ncommand = \"docs\"\nargs = [ \"serve\" ]\n\n[tui]\nstatus_line = [\"current-dir\"]\n# the end\n";
const CODEX_HOOKS: &str = "{\"hooks\":{\"PreToolUse\":[{\"matcher\":\"Bash\",\"hooks\":[{\"type\":\"command\",\"command\":\"guard\"}]}]}}";
const GEMINI: &str = "{\n\t\"theme\": \"Dracula\",\n\t/* servers */\n\t\"mcpServers\": {\n\t\t\"db\": { \"command\": \"db-mcp\" },\n\t},\n}\n";
const CURSOR_MCP: &str = "{\r\n  \"mcpServers\": {}\r\n}\r\n";
const OPENCODE: &str = "{\n  \"$schema\": \"https://opencode.ai/config.json\",\n  // local models\n  \"mcp\": { \"notes\": { \"type\": \"local\", \"command\": [\"notes\"], \"enabled\": false } }\n}\n";

struct Box_ {
    dir: tempfile::TempDir,
    exe: PathBuf,
}

impl Box_ {
    /// An empty home with fake `claude`, `codex` and `opencode` programs on PATH.
    fn empty() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let b = Box_ {
            dir,
            exe: PathBuf::from(env!("CARGO_BIN_EXE_tokwisp")),
        };
        b.program("claude", "echo '2.1.280 (Claude Code)'");
        b.program(
            "codex",
            "[ \"$1\" = --version ] && echo 'codex-cli 0.147.0'",
        );
        b.program("opencode", "echo 1.19.6");
        fs::create_dir_all(b.home()).unwrap();
        b
    }
    fn full() -> Self {
        let b = Self::empty();
        for (path, text) in [
            (".claude/settings.json", CLAUDE),
            (".claude.json", CLAUDE_STATE),
            (".codex/config.toml", CODEX),
            (".codex/hooks.json", CODEX_HOOKS),
            (".gemini/settings.json", GEMINI),
            (".cursor/mcp.json", CURSOR_MCP),
            (".config/opencode/opencode.jsonc", OPENCODE),
        ] {
            b.put(path, text);
        }
        fs::create_dir_all(b.home().join(".copilot")).unwrap();
        b
    }
    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }
    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }
    fn program(&self, name: &str, body: &str) {
        let path = self.dir.path().join("bin").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn put(&self, path: &str, text: &str) {
        let path = self.home().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn text(&self, path: &str) -> String {
        fs::read_to_string(self.home().join(path)).unwrap()
    }
    fn json(&self, path: &str) -> Value {
        serde_json::from_str(&self.text(path)).unwrap()
    }
    fn output(&self, args: &[&str]) -> Output {
        Command::new(&self.exe)
            .args(args)
            .env_clear()
            .env("HOME", self.home())
            .env("TOKWISP_HOME", self.data())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.dir.path().join("bin").display()),
            )
            .current_dir(self.dir.path())
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }
    fn run(&self, args: &[&str]) -> String {
        let o = self.output(args);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(o.status.success(), "{args:?} -> {}\n{text}", o.status);
        text
    }
    fn snapshot(&self) -> BTreeMap<PathBuf, String> {
        let mut out = BTreeMap::new();
        walk(&self.home(), &mut out);
        out
    }
}

fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.insert(e.path(), String::new());
            walk(&e.path(), out);
        } else {
            out.insert(e.path(), fs::read_to_string(e.path()).unwrap());
        }
    }
}

#[test]
fn full_lifecycle_is_byte_identical() {
    let b = Box_::full();
    let before = b.snapshot();

    // Neither a dry run nor a run nobody confirmed changes anything.
    assert!(b.run(&["init", "--dry-run"]).contains("Dry run"));
    assert_eq!(b.snapshot(), before);
    assert!(!b.data().exists(), "a dry run creates no data directory");
    assert!(b.run(&["init"]).contains("--yes"));
    assert_eq!(b.snapshot(), before);
    assert!(!b.data().exists(), "nor does a run nobody confirmed");

    let said = b.run(&["init", "--yes"]);
    assert!(said.contains("/hooks in Codex"), "{said}");
    let exe = b.exe.to_str().unwrap();
    let claude = b.text(".claude/settings.json");
    assert!(
        claude.contains("// team defaults")
            && claude.contains("// format")
            && claude.contains("prettier")
    );
    assert!(claude.contains(&format!("{exe} hook claude-code post-tool-use")));
    assert!(
        claude.contains("~/bin/my-line.sh"),
        "the status line stays without consent"
    );
    assert_eq!(
        b.json(".claude.json")["mcpServers"]["tokwisp"],
        json!({"type": "stdio", "command": exe, "args": ["mcp"]})
    );
    assert_eq!(b.json(".claude.json")["numStartups"], 41);
    let codex: toml_edit::DocumentMut = b.text(".codex/config.toml").parse().unwrap();
    assert_eq!(
        codex["mcp_servers"]["tokwisp"]["command"].as_str(),
        Some(exe)
    );
    assert!(codex.to_string().contains("# fast") && codex.to_string().contains("# the end"));
    let hooks = b.json(".codex/hooks.json");
    assert_eq!(
        hooks["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "guard",
        "earlier hooks keep their position"
    );
    assert_eq!(
        hooks.as_object().unwrap().len(),
        1,
        "Codex rejects unknown top-level keys"
    );
    assert_eq!(
        hooks["hooks"]["PreToolUse"][1]["hooks"][0]["command"],
        format!("{exe} hook codex pre-tool-use")
    );
    let gemini = b.text(".gemini/settings.json");
    assert!(gemini.contains("/* servers */") && gemini.contains("\"timeout\": 5000"));
    assert_eq!(b.json(".cursor/hooks.json")["version"], 1);
    assert_eq!(
        b.json(".cursor/mcp.json")["mcpServers"]["tokwisp"]["args"],
        json!(["mcp"])
    );
    assert!(b.text(".cursor/mcp.json").contains("\r\n"));
    assert!(b
        .text(".config/opencode/opencode.jsonc")
        .contains("\"enabled\": true"));
    assert!(b
        .text(".config/opencode/plugins/tokwisp.ts")
        .contains(&format!("[\"{exe}\", ...folders")));
    assert!(
        b.json(".copilot/hooks/tokwisp.json")["hooks"]["preToolUse"][0]["bash"]
            .as_str()
            .unwrap()
            .ends_with("|| true")
    );

    let connected = b.snapshot();
    assert!(b.run(&["init", "--yes"]).contains("Nothing to change"));
    assert_eq!(b.snapshot(), connected);

    let backups = fs::read_dir(b.data().join("backups")).unwrap().count();
    assert_eq!(backups, 1);
    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&b.data()), 0o700, "backups can hold credentials");

    assert!(b.run(&["uninstall"]).contains("--yes"));
    assert_eq!(b.snapshot(), connected);
    b.run(&["uninstall", "--yes"]);
    assert_eq!(b.snapshot(), before);
    assert!(b
        .run(&["uninstall", "--yes"])
        .contains("No TokWisp entries"));
}

#[test]
fn uninstall_keeps_what_the_user_changed_since() {
    let b = Box_::full();
    b.run(&["init", "--yes"]);
    let edit = |path: &str, from: &str, to: &str| {
        let text = b.text(path);
        assert!(text.contains(from), "{path}: {from}\n{text}");
        b.put(path, &text.replacen(from, to, 1));
    };
    edit(
        ".claude/settings.json",
        "\"model\": \"opus\"",
        "\"model\": \"sonnet\", // cheaper\n  \"theme\": \"dark\"",
    );
    edit(".claude.json", "\"numStartups\":41", "\"numStartups\":42");
    edit(".codex/config.toml", "# my codex", "# my codex, edited");
    edit(".gemini/settings.json", "Dracula", "Light");
    edit(
        ".config/opencode/opencode.jsonc",
        "// local models",
        "// all models",
    );
    b.run(&["uninstall", "--yes"]);

    let claude = b.text(".claude/settings.json");
    assert_eq!(
        claude,
        CLAUDE.replacen(
            "\"model\": \"opus\"",
            "\"model\": \"sonnet\", // cheaper\n  \"theme\": \"dark\"",
            1
        )
    );
    assert_eq!(
        b.text(".codex/config.toml"),
        CODEX.replacen("# my codex", "# my codex, edited", 1)
    );
    let mut state: Value = serde_json::from_str(CLAUDE_STATE).unwrap();
    state["numStartups"] = json!(42);
    assert_eq!(b.json(".claude.json"), state);
    assert_eq!(
        b.text(".gemini/settings.json"),
        GEMINI.replacen("Dracula", "Light", 1)
    );
    // This list was on one line and is spread over several now; nothing else differs.
    let squeeze = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        squeeze(&b.text(".config/opencode/opencode.jsonc")),
        squeeze(&OPENCODE.replacen("// local models", "// all models", 1))
    );
    for (path, text) in b.snapshot() {
        assert!(!text.contains("tokwisp"), "{}", path.display());
    }
}

#[test]
fn status_line_is_chained_with_consent_and_restored() {
    let b = Box_::full();
    b.run(&["init", "--yes", "--agent", "claude", "--statusline"]);
    let text = b.text(".claude/settings.json");
    assert!(text.contains(" statusline\"") && !text.contains("my-line.sh"));
    let config = fs::read_to_string(b.data().join("config.json")).unwrap();
    assert!(config.contains("~/bin/my-line.sh"), "{config}");
    // The user edits another setting, so the old bytes cannot simply be put back.
    b.put(".claude/settings.json", &text.replacen("opus", "haiku", 1));
    b.run(&["uninstall", "--yes"]);
    assert_eq!(
        b.text(".claude/settings.json"),
        CLAUDE.replacen("opus", "haiku", 1)
    );
    assert!(!fs::read_to_string(b.data().join("config.json"))
        .unwrap()
        .contains("my-line.sh"));
}

#[test]
fn a_new_status_line_and_new_files_are_removed_again() {
    let b = Box_::empty();
    for d in [
        ".claude",
        ".codex",
        ".cursor",
        ".gemini",
        ".config/opencode",
        ".copilot",
    ] {
        fs::create_dir_all(b.home().join(d)).unwrap();
    }
    let before = b.snapshot();
    b.run(&["init", "--yes"]);
    assert_eq!(
        b.json(".claude/settings.json")["statusLine"]["type"],
        "command"
    );
    b.run(&["uninstall", "--yes"]);
    assert_eq!(b.snapshot(), before);
}

#[test]
fn an_interrupted_init_is_finished_by_the_next_one() {
    let b = Box_::full();
    let before = b.snapshot();
    b.run(&["init", "--yes"]);
    let done = b.snapshot();
    // As if the process was killed after the first files: journal open, no state, later files untouched, a stray temp file.
    let dir = fs::read_dir(b.data().join("backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let manifest = fs::read_to_string(dir.join("manifest.json")).unwrap();
    fs::write(
        dir.join("manifest.json"),
        manifest.replace("\"state\": \"done\"", "\"state\": \"pending\""),
    )
    .unwrap();
    fs::remove_file(b.data().join("install.json")).unwrap();
    b.put(".gemini/settings.json", GEMINI);
    b.put(".codex/config.toml", CODEX);
    b.put(".codex/.tokwisp-tmp-abc", "half");

    assert!(b.run(&["init", "--yes"]).contains("interrupted"));
    assert_eq!(b.snapshot(), done);
    b.run(&["uninstall", "--yes"]);
    assert_eq!(b.snapshot(), before);
}

#[test]
fn the_plugin_and_settings_hooks_are_never_both_on() {
    let b = Box_::empty();
    b.put(".claude/settings.json", "{\"model\": \"opus\"}");
    b.run(&["init", "--yes", "--agent", "claude"]);
    assert!(b.text(".claude/settings.json").contains("hook claude-code"));
    let text = b.text(".claude/settings.json").replacen(
        "\"model\": \"opus\"",
        "\"model\": \"opus\", \"enabledPlugins\": {\"tokwisp@tokwisp\": true}",
        1,
    );
    b.put(".claude/settings.json", &text);
    assert!(b
        .run(&["init", "--yes", "--agent", "claude"])
        .contains("plugin is active"));
    let v = b.json(".claude/settings.json");
    assert!(v.get("hooks").is_none(), "{v}");
    assert!(
        !b.home().join(".claude.json").exists(),
        "it held nothing but our server"
    );
    assert!(
        v["statusLine"]["command"]
            .as_str()
            .unwrap()
            .ends_with("statusline"),
        "a plugin cannot bring this one"
    );
    assert!(b
        .run(&["init", "--yes", "--agent", "claude"])
        .contains("Nothing to change"));
}

#[test]
fn old_versions_broken_files_and_unknown_agents_are_refused() {
    let b = Box_::full();
    b.program("claude", "echo '2.1.100 (Claude Code)'");
    b.put(".gemini/settings.json", "{ \"theme\": ");
    b.put(
        ".codex/config.toml",
        "[mcp_servers.tokwisp]\ncommand = \"someone-else\"\n",
    );
    let before = b.snapshot();
    let o = b.output(&["init", "--yes", "--agent", "claude-code,gemini-cli,codex"]);
    let text = String::from_utf8_lossy(&o.stdout);
    assert_eq!(o.status.code(), Some(1));
    assert!(
        text.contains("2.1.100 is too old, TokWisp needs 2.1.121"),
        "{text}"
    );
    assert!(text.contains("not valid JSON"), "{text}");
    assert!(text.contains("different MCP server"), "{text}");
    assert_eq!(b.snapshot(), before);

    // The healthy agents are still connected.
    assert_eq!(b.output(&["init", "--yes"]).status.code(), Some(1));
    assert!(b.text(".cursor/mcp.json").contains("tokwisp"));
    assert!(!b
        .output(&["init", "--yes", "--agent", "emacs"])
        .status
        .success());
    assert_eq!(b.output(&["init", "--frobnicate"]).status.code(), Some(2));
}

#[test]
fn another_location_of_the_program_replaces_the_old_entries() {
    let mut b = Box_::full();
    let before = b.snapshot();
    b.run(&["init", "--yes"]);
    let moved = b.dir.path().join("my apps/tokwisp");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::copy(&b.exe, &moved).unwrap();
    let old = std::mem::replace(&mut b.exe, moved);
    b.run(&["init", "--yes"]);
    for (path, text) in b.snapshot() {
        assert!(!text.contains(old.to_str().unwrap()), "{}", path.display());
    }
    let list = b.json(".codex/hooks.json")["hooks"]["PreToolUse"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(list.len(), 2);
    let command = list[1]["hooks"][0]["command"].as_str().unwrap();
    assert!(
        command.starts_with('\'') && command.contains("my apps/tokwisp' hook"),
        "{command}"
    );
    b.run(&["uninstall", "--yes"]);
    assert_eq!(b.snapshot(), before);
}

#[test]
fn rollback_restores_and_can_be_undone() {
    let b = Box_::full();
    let before = b.snapshot();
    b.run(&["init", "--yes"]);
    let after = b.snapshot();
    b.run(&["rollback", "--yes"]);
    assert_eq!(b.snapshot(), before);
    b.run(&["rollback", "--yes"]);
    assert_eq!(b.snapshot(), after);
    b.run(&["uninstall", "--yes"]);
    for (path, text) in b.snapshot() {
        assert!(!text.contains("hook claude-code"), "{}", path.display());
    }
    assert!(!b.output(&["rollback", "nope", "--yes"]).status.success());
    // A damaged backup is not written over a good file.
    let first = fs::read_dir(b.data().join("backups"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .min()
        .unwrap();
    fs::write(first.join("0-settings.json"), "{}").unwrap();
    let now = b.snapshot();
    assert!(!b
        .output(&[
            "rollback",
            first.file_name().unwrap().to_str().unwrap(),
            "--yes"
        ])
        .status
        .success());
    assert_eq!(b.snapshot(), now);
}

#[test]
fn symlinked_configs_stay_symlinks_and_modes_stay() {
    let b = Box_::empty();
    let real = b.dir.path().join("dotfiles.json");
    fs::write(&real, "{\"model\": \"opus\"}\n").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o644)).unwrap();
    fs::create_dir_all(b.home().join(".claude")).unwrap();
    let link = b.home().join(".claude/settings.json");
    symlink(&real, &link).unwrap();
    b.run(&["init", "--yes", "--agent", "claude"]);
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert!(fs::read_to_string(&real)
        .unwrap()
        .contains("hook claude-code"));
    assert_eq!(real.metadata().unwrap().permissions().mode() & 0o777, 0o644);
    b.run(&["uninstall", "--yes"]);
    assert_eq!(
        fs::read_to_string(&real).unwrap(),
        "{\"model\": \"opus\"}\n"
    );
}

#[test]
fn purge_deletes_only_our_directory() {
    let b = Box_::full();
    b.run(&["init", "--yes"]);
    fs::create_dir_all(b.data().join("bin")).unwrap();
    fs::write(b.data().join("bin/tokwisp"), "program").unwrap();
    b.run(&["uninstall", "--purge", "--yes"]);
    assert_eq!(
        fs::read_dir(b.data()).unwrap().count(),
        1,
        "only the program is left"
    );
    // A data directory variable that points at the home directory must not wipe it.
    fs::write(b.home().join("config.json"), "{}").unwrap();
    let o = Command::new(&b.exe)
        .args(["uninstall", "--purge", "--yes"])
        .env("HOME", b.home())
        .env("TOKWISP_HOME", b.home())
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(b.home().join(".codex/config.toml").exists());
}

#[test]
fn status_doctor_and_switch() {
    let b = Box_::full();
    let agents = || -> Value { serde_json::from_str(&b.run(&["status", "--json"])).unwrap() };
    assert_eq!(
        agents()["agents"][0],
        json!({"id": "claude", "name": "Claude Code", "state": "not connected"})
    );
    b.run(&["init", "--yes"]);
    let v = agents();
    assert!(
        v["agents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| a["state"] == "connected"),
        "{v}"
    );
    assert_eq!(v["enabled"], true);
    b.run(&["disable"]);
    assert_eq!(agents()["enabled"], false);
    b.run(&["enable"]);

    let o = b.output(&["doctor", "--json"]);
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let find = |name: &str| {
        v["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["check"] == name)
            .unwrap_or(&Value::Null)
            .clone()
    };
    for name in [
        "binary",
        "config",
        "database",
        "hook",
        "Claude Code",
        "Codex",
        "Cursor",
        "other hooks",
    ] {
        assert_eq!(find(name)["result"], "ok", "{name}: {v}");
    }
    assert_eq!(o.status.code(), Some(0), "{v}");

    // A hook of another tool that rewrites the same output is named.
    let script = b.dir.path().join("rewrite.js");
    fs::write(&script, "out({updatedToolOutput: short})").unwrap();
    let text = b
        .text(".claude/settings.json")
        .replacen("prettier --write", &format!("node {}", script.display()), 1)
        .replacen("Edit|Write", "Bash", 1);
    b.put(".claude/settings.json", &text);
    let v: Value = serde_json::from_slice(&b.output(&["doctor", "--json"]).stdout).unwrap();
    let c = v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["check"] == "other hooks")
        .unwrap()
        .clone();
    assert!(
        c["result"] == "warn" && c["detail"].as_str().unwrap().contains("rewrite.js"),
        "{c}"
    );
}

#[test]
fn a_status_line_that_only_calls_us_belongs_to_the_user() {
    let b = Box_::empty();
    let mine = "~/my-line.sh; /old/tokwisp statusline";
    let text = json!({"statusLine": {"type": "command", "command": mine}}).to_string();
    b.put(".claude/settings.json", &text);
    assert!(b
        .run(&["init", "--yes", "--agent", "claude"])
        .contains("status line stays"));
    assert_eq!(
        b.json(".claude/settings.json")["statusLine"]["command"],
        mine
    );
    b.put(
        ".claude/settings.json",
        &format!(" {}", b.text(".claude/settings.json")),
    );
    b.run(&["uninstall", "--yes"]);
    assert_eq!(
        b.json(".claude/settings.json")["statusLine"]["command"],
        mine
    );
}

#[test]
fn rollback_of_an_uninstall_keeps_the_chained_status_line() {
    let b = Box_::full();
    let chain = || -> Value {
        serde_json::from_str::<Value>(&fs::read_to_string(b.data().join("config.json")).unwrap())
            .unwrap()["statusline"]["chain"]
            .clone()
    };
    b.run(&["init", "--yes", "--agent", "claude", "--statusline"]);
    b.run(&["uninstall", "--yes"]);
    assert_eq!(chain(), Value::Null);
    b.run(&["rollback", "--yes"]);
    assert!(b.text(".claude/settings.json").contains(" statusline\""));
    assert_eq!(chain(), "~/bin/my-line.sh");
    b.run(&["uninstall", "--yes"]);
    assert_eq!(
        (b.text(".claude/settings.json").as_str(), chain()),
        (CLAUDE, Value::Null)
    );
}

#[test]
fn uninstall_works_with_broken_settings_and_without_the_data_directory() {
    let b = Box_::full();
    let before = b.snapshot();
    b.run(&["init", "--yes", "--statusline"]);
    fs::write(b.data().join("config.json"), "{ broken").unwrap();
    b.run(&["uninstall", "--yes"]);
    assert_eq!(b.snapshot(), before);

    b.run(&["init", "--yes"]);
    fs::remove_dir_all(b.data()).unwrap();
    b.run(&["uninstall", "--purge", "--yes"]);
    for (path, text) in b.snapshot() {
        assert!(!text.contains("tokwisp"), "{}", path.display());
    }
    assert!(!b.data().exists());
}

#[test]
fn purge_leaves_files_of_others() {
    let b = Box_::full();
    // TOKWISP_HOME set to a project folder that happens to have a config.json.
    fs::create_dir_all(b.data().join("src")).unwrap();
    fs::write(b.data().join("config.json"), "{}").unwrap();
    fs::write(b.data().join("src/main.rs"), "precious").unwrap();
    assert!(!b
        .output(&["uninstall", "--purge", "--yes"])
        .status
        .success());
    assert!(b.data().join("config.json").exists());
    // The same after TokWisp has really used it.
    b.run(&["init", "--yes"]);
    assert!(b.run(&["uninstall", "--purge", "--yes"]).contains("src"));
    assert_eq!(
        fs::read_to_string(b.data().join("src/main.rs")).unwrap(),
        "precious"
    );
    assert_eq!(fs::read_dir(b.data()).unwrap().count(), 1);
}

#[test]
fn the_short_name_writes_the_same_entries() {
    let mut b = Box_::full();
    let apps = b.dir.path().join("apps");
    fs::create_dir_all(&apps).unwrap();
    fs::copy(&b.exe, apps.join("tokwisp")).unwrap();
    symlink("tokwisp", apps.join("tw")).unwrap();
    b.exe = apps.join("tw");
    b.run(&["init", "--yes"]);
    assert_eq!(
        b.json(".claude.json")["mcpServers"]["tokwisp"]["command"],
        apps.join("tokwisp").to_str().unwrap()
    );
    b.exe = apps.join("tokwisp");
    assert!(b.run(&["init", "--yes"]).contains("Nothing to change"));
}

#[test]
fn a_plugin_next_to_our_own_hooks_is_reported() {
    let b = Box_::empty();
    b.put(".claude/settings.json", "{\"model\": \"opus\"}");
    b.run(&["init", "--yes", "--agent", "claude"]);
    let state = || -> Value {
        serde_json::from_str::<Value>(&b.run(&["status", "--json"])).unwrap()["agents"][0]["state"]
            .clone()
    };
    let text = b.text(".claude/settings.json").replacen(
        '{',
        "{\"enabledPlugins\": {\"tokwisp@tokwisp\": true},",
        1,
    );
    b.put(".claude/settings.json", &text);
    assert_eq!(state(), "outdated", "everything would run twice");
    let check = || -> Value {
        let v: Value = serde_json::from_slice(&b.output(&["doctor", "--json"]).stdout).unwrap();
        let all = v["checks"].as_array().unwrap();
        all.iter()
            .find(|c| c["check"] == "Claude Code")
            .unwrap()
            .clone()
    };
    let twice = |place: &str| {
        let c = check();
        let detail = c["detail"].as_str().unwrap();
        assert!(
            c["result"] == "warn" && detail.contains("run twice") && detail.contains(place),
            "{c}"
        );
    };
    twice("the plugin and in ~/.claude/settings.json");
    b.run(&["init", "--yes", "--agent", "claude"]);
    assert_eq!(state(), "plugin");
    assert_eq!(check()["result"], "ok");
    // A project file that brings them as well.
    let project = b.dir.path().join(".claude");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("settings.json"), r#"{"hooks":{"PostToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"/x/tokwisp hook claude-code post-tool-use"}]}]}}"#).unwrap();
    twice("the plugin and in ");
    b.put(".claude/settings.json", "{}");
    assert_eq!(check()["detail"].as_str().unwrap().find("twice"), None);
    b.run(&["init", "--yes", "--agent", "claude"]);
    twice("~/.claude/settings.json and in ");
}

#[test]
fn an_opencode_file_that_got_a_servers_section_is_still_cleaned() {
    let b = Box_::empty();
    b.put(".config/opencode/opencode.json", "{}");
    b.run(&["init", "--yes", "--agent", "opencode"]);
    let mut v = b.json(".config/opencode/opencode.json");
    v["mcp"]["servers"] = json!({"other": {"type": "local", "command": ["x"]}});
    b.put(".config/opencode/opencode.json", &v.to_string());
    assert!(b
        .run(&["init", "--yes", "--agent", "opencode"])
        .contains("Nothing to change"));
    b.run(&["uninstall", "--yes"]);
    assert_eq!(
        b.json(".config/opencode/opencode.json"),
        json!({"mcp": {"servers": {"other": {"type": "local", "command": ["x"]}}}})
    );
}

#[test]
fn doctor_reports_the_worst_codex_hook_and_an_unreadable_file() {
    let b = Box_::full();
    b.run(&["init", "--yes"]);
    let trust = |data: Value| -> Value {
        let reply = json!({"id": 2, "result": {"data": [data]}});
        b.program("codex", &format!("[ \"$1\" = --version ] && echo 'codex-cli 0.147.0' && exit\nread a; read b; read c\necho '{reply}'"));
        let v: Value = serde_json::from_slice(&b.output(&["doctor", "--json"]).stdout).unwrap();
        v["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["check"] == "Codex hook trust")
            .unwrap()
            .clone()
    };
    let hook = |state: &str| json!({"command": "/x/tokwisp hook codex stop", "trustStatus": state, "enabled": true});
    assert_eq!(
        trust(json!({"hooks": [hook("trusted"), hook("trusted")]}))["result"],
        "ok"
    );
    let c = trust(json!({"hooks": [hook("trusted"), hook("untrusted")]}));
    assert!(
        c["result"] == "warn" && c["detail"].as_str().unwrap().contains("untrusted"),
        "{c}"
    );
    let c = trust(json!({"hooks": [], "warnings": ["failed to parse hooks.json"]}));
    assert!(
        c["result"] == "warn"
            && c["detail"].as_str().unwrap().contains("failed to parse")
            && c["fix"].as_str().unwrap().contains("correct that file"),
        "{c}"
    );
}
