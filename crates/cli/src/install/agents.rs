//! Where each agent keeps its configuration and what TokWisp puts there. Facts: docs/research/*.md.
use super::edit::{self, Edit, Json, Statusline};
use super::files::read;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub type Version = (u64, u64, u64);

pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    pub detected: bool,
    pub program: Option<PathBuf>,
    pub version: Option<Version>,
    pub floor: Option<(Version, &'static str)>,
    /// TokWisp installed as this agent's plugin or extension: it brings its own hooks, so ours stay out.
    pub plugin: bool,
    pub files: Vec<(PathBuf, Edit)>,
}

impl Agent {
    pub fn too_old(&self) -> Option<String> {
        let ((a, b, c), hint) = self.floor?;
        let (x, y, z) = self.version.filter(|v| *v < (a, b, c))?;
        Some(format!(
            "{} {x}.{y}.{z} is too old, TokWisp needs {a}.{b}.{c} or newer. {hint}",
            self.name
        ))
    }
    pub fn version_text(&self) -> String {
        self.version
            .map_or(String::new(), |(a, b, c)| format!(" {a}.{b}.{c}"))
    }
}

pub fn user_home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

fn dir(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map_or_else(|| user_home().join(default), PathBuf::from)
}

/// Every program of that name on PATH, in order.
pub fn on_path(name: &str) -> Vec<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|e| format!("{name}.{e}"))
            .collect()
    } else {
        vec![name.to_string()]
    };
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|d| d.is_absolute())
        .flat_map(|d| names.iter().map(move |n| d.join(n)).collect::<Vec<_>>())
        .filter(|p| is_program(p))
        .collect()
}

fn is_program(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    p.is_file()
}

/// The path to write into configs: the one on PATH when it is this program (it survives package upgrades), else our own.
pub fn binary() -> Result<PathBuf, String> {
    let mut me = std::env::current_exe().map_err(|e| format!("cannot find my own path: {e}"))?;
    // `tw` is a link to, or a copy of, the program next to it. Both names must write the same entries.
    let main = me.with_file_name(format!("tokwisp{}", std::env::consts::EXE_SUFFIX));
    if me.file_stem().is_some_and(|s| s == "tw") && main.is_file() {
        me = main;
    }
    let real = me.canonicalize().unwrap_or_else(|_| me.clone());
    Ok(on_path("tokwisp")
        .into_iter()
        .find(|p| p.canonicalize().is_ok_and(|p| p == real))
        .unwrap_or(me))
}

/// Quoted for the shell the agents start hooks with.
pub fn quoted(path: &Path) -> String {
    let p = path.to_string_lossy();
    if cfg!(windows) {
        return format!("\"{}\"", p.replace('\\', "/"));
    }
    if p.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@%,:=".contains(c))
    {
        p.into_owned()
    } else {
        format!("'{}'", p.replace('\'', r"'\''"))
    }
}

/// Codex starts hooks from cmd or from PowerShell on Windows. A quoted path is only a text for PowerShell, and
/// cmd does not know its `&`, so a path that needs quotes goes through `cmd /c`, which both can start.
fn windows_command(path: &str) -> String {
    if path
        .chars()
        .all(|c| c.is_alphanumeric() || r"\/:._-".contains(c))
    {
        path.replace('/', r"\")
    } else {
        format!("cmd /c \"{path}\"")
    }
}

/// Runs a program with a time limit; stdout, or None on failure or timeout.
pub fn output(mut command: Command, limit: Duration) -> Option<String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = vec![];
        let _ = std::io::Read::read_to_end(&mut out, &mut s);
        String::from_utf8_lossy(&s).into_owned()
    });
    let start = Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(status) => return status.success().then(|| reader.join().ok()).flatten(),
            None if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// First x.y.z in a `--version` output.
pub fn parse_version(text: &str) -> Option<Version> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.')
        .find_map(|word| {
            let mut n = word.split('.').map(|x| x.parse().ok());
            Some((n.next()??, n.next()??, n.next()??))
        })
}

fn program(names: &[&str]) -> Option<PathBuf> {
    names.iter().find_map(|n| on_path(n).into_iter().next())
}

fn version_of(program: &Option<PathBuf>) -> Option<Version> {
    let mut c = Command::new(program.as_ref()?);
    c.arg("--version");
    parse_version(&output(c, Duration::from_secs(10))?)
}

pub fn json_file(path: &Path) -> Value {
    read(path)
        .ok()
        .flatten()
        .and_then(|t| edit::read_json(&t))
        .unwrap_or(Value::Null)
}

fn group(matcher: Option<&str>, command: String, timeout: u32) -> Value {
    let hook = json!({"type": "command", "command": command, "timeout": timeout});
    match matcher {
        Some(m) => json!({"matcher": m, "hooks": [hook]}),
        None => json!({"hooks": [hook]}),
    }
}

pub fn claude_dir() -> PathBuf {
    dir("CLAUDE_CONFIG_DIR", ".claude")
}

pub fn codex_dir() -> PathBuf {
    dir("CODEX_HOME", ".codex")
}

fn enabled_plugin(id: &str) -> bool {
    id.split('@').next() == Some(edit::NAME)
}

/// Do these Claude Code settings switch our plugin on?
pub fn claude_plugin(settings: &Value) -> bool {
    settings["enabledPlugins"].as_object().is_some_and(|p| {
        p.iter()
            .any(|(id, on)| enabled_plugin(id) && *on == json!(true))
    })
}

/// All supported agents. `versions`: also run `<agent> --version`.
pub fn all(bin: &Path, versions: bool, statusline: Statusline) -> Vec<Agent> {
    let q = quoted(bin);
    let path = bin.to_string_lossy().into_owned();
    let hook = |agent: &str, event: &str| {
        // Claude Code runs hooks with sh on Windows too.
        let program = if cfg!(windows) && agent != "claude-code" {
            windows_command(&path)
        } else {
            q.clone()
        };
        format!("{program} hook {agent} {event}")
    };
    let server = json!({"type": "stdio", "command": path, "args": ["mcp"]});
    let mut agents = vec![];

    let config = claude_dir();
    let settings = json_file(&config.join("settings.json"));
    let plugin = claude_plugin(&settings);
    let state = if std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty()) {
        config.join(".claude.json")
    } else {
        user_home().join(".claude.json")
    };
    agents.push(Agent {
        id: "claude",
        name: "Claude Code",
        detected: config.is_dir(),
        program: program(&["claude"]),
        version: None,
        floor: Some((
            (2, 1, 121),
            "Run `claude update`, then `tokwisp init` again.",
        )),
        plugin,
        files: vec![
            (
                config.join("settings.json"),
                Edit::Json(Json {
                    hooks: if plugin { vec![] } else { claude_hooks(&hook) },
                    statusline,
                    ..Default::default()
                }),
            ),
            (
                state,
                Edit::Json(Json {
                    mcp: Some((vec!["mcpServers"], server.clone())),
                    ..Default::default()
                }),
            ),
        ],
    });

    let config = codex_dir();
    let toml = read(&config.join("config.toml"))
        .ok()
        .flatten()
        .and_then(|t| t.parse::<toml_edit::DocumentMut>().ok());
    let plugin = toml
        .as_ref()
        .and_then(|d| d.get("plugins")?.as_table_like())
        .is_some_and(|p| {
            p.iter().any(|(id, v)| {
                enabled_plugin(id) && v.get("enabled").and_then(|e| e.as_bool()) != Some(false)
            })
        });
    agents.push(Agent {
        id: "codex",
        name: "Codex",
        detected: config.is_dir(),
        program: program(&["codex"]),
        version: None,
        floor: Some(((0, 147, 0), "Update Codex, then run `tokwisp init` again.")),
        plugin,
        files: vec![
            (
                config.join("hooks.json"),
                Edit::Json(Json {
                    // Codex asks the user to approve every one of these again after a change: keep them stable.
                    hooks: vec![
                        (
                            "PreToolUse",
                            group(Some("Bash"), hook("codex", "pre-tool-use"), 5),
                        ),
                        (
                            "SessionStart",
                            group(
                                Some("startup|clear|compact"),
                                hook("codex", "session-start"),
                                5,
                            ),
                        ),
                        ("PreCompact", group(None, hook("codex", "pre-compact"), 10)),
                        ("Stop", group(None, hook("codex", "stop"), 10)),
                        (
                            "SubagentStop",
                            group(None, hook("codex", "subagent-stop"), 10),
                        ),
                    ],
                    ..Default::default()
                }),
            ),
            (
                config.join("config.toml"),
                Edit::Toml {
                    command: path.clone(),
                },
            ),
        ],
    });

    let config = user_home().join(".cursor");
    agents.push(Agent {
        id: "cursor",
        name: "Cursor",
        detected: config.is_dir(),
        program: program(&["cursor", "cursor-agent"]),
        version: None,
        floor: None,
        plugin: config.join("plugins/local/tokwisp").is_dir(),
        files: vec![
            (
                config.join("hooks.json"),
                Edit::Json(Json {
                    versioned: true,
                    hooks: vec![
                        // Answers without a permission, and rewrites only if the user set `wrap` to always.
                        ("preToolUse", json!({"command": hook("cursor", "pre-tool-use"), "matcher": "Shell", "timeout": 5})),
                        ("postToolUse", json!({"command": hook("cursor", "post-tool-use"), "matcher": "MCP:.*", "timeout": 10})),
                    ],
                    ..Default::default()
                }),
            ),
            (
                config.join("mcp.json"),
                Edit::Json(Json { mcp: Some((vec!["mcpServers"], server.clone())), ..Default::default() }),
            ),
        ],
    });

    let config = user_home().join(".gemini");
    agents.push(Agent {
        id: "gemini",
        name: "Gemini CLI",
        detected: config.is_dir(),
        program: program(&["gemini"]),
        version: None,
        floor: None,
        plugin: config.join("extensions/tokwisp").is_dir(),
        files: vec![(
            config.join("settings.json"),
            Edit::Json(Json {
                hooks: vec![(
                    "BeforeTool",
                    // Milliseconds here, unlike every other agent.
                    group(
                        Some("run_shell_command"),
                        hook("gemini-cli", "before-tool"),
                        5000,
                    ),
                )],
                mcp: Some((
                    vec!["mcpServers"],
                    json!({"command": path, "args": ["mcp"]}),
                )),
                ..Default::default()
            }),
        )],
    });

    let config = dir("XDG_CONFIG_HOME", ".config").join("opencode");
    let file = ["opencode.jsonc", "opencode.json"]
        .iter()
        .map(|f| config.join(f))
        .find(|f| f.exists())
        .unwrap_or_else(|| config.join("opencode.json"));
    // Version 1 cannot read `mcp.servers`; version 2 reads both. So the new shape only where it is already used,
    // and an entry of ours in the old shape stays where it is.
    let old = &json_file(&file)["mcp"];
    let mcp = if old["servers"].is_object() && old.get(edit::NAME).is_none() {
        (
            vec!["mcp", "servers"],
            json!({"type": "local", "command": [path, "mcp"], "codemode": false}),
        )
    } else {
        (
            vec!["mcp"],
            json!({"type": "local", "command": [path, "mcp"], "enabled": true}),
        )
    };
    agents.push(Agent {
        id: "opencode",
        name: "OpenCode",
        detected: config.is_dir(),
        program: program(&["opencode"]),
        version: None,
        floor: Some((
            (1, 18, 29),
            "Update OpenCode, then run `tokwisp init` again.",
        )),
        plugin: false,
        files: vec![
            (
                file,
                Edit::Json(Json {
                    mcp: Some(mcp),
                    ..Default::default()
                }),
            ),
            (
                config.join("plugins/tokwisp.ts"),
                Edit::Owned(OPENCODE_PLUGIN.replace(OPENCODE_PROGRAM, &json!(path).to_string())),
            ),
        ],
    });

    let config = dir("COPILOT_HOME", ".copilot");
    // A hook that exits non-zero makes Copilot refuse the tool call, so a missing binary must not do that.
    let copilot = |event: &str, matcher: &str, timeout: u32| {
        let mut v = json!({"type": "command", "matcher": matcher, "timeoutSec": timeout});
        if cfg!(windows) {
            v["powershell"] = json!(format!(
                "& '{}' hook copilot {event}; exit 0",
                path.replace('\'', "''")
            ));
        } else {
            v["bash"] = json!(format!("{} || true", hook("copilot", event)));
        }
        v
    };
    agents.push(Agent {
        id: "vscode",
        name: "VS Code / Copilot",
        detected: config.is_dir() || code_dirs().iter().any(|d| d.is_dir()),
        program: program(&["copilot", "code"]),
        version: None,
        floor: None,
        plugin: false,
        files: vec![
            (
                config.join("hooks/tokwisp.json"),
                Edit::Json(Json {
                    versioned: true,
                    hooks: vec![
                        ("preToolUse", copilot("pre-tool-use", "bash|powershell", 5)),
                        (
                            "postToolUse",
                            copilot("post-tool-use", "bash|powershell|grep|web_fetch|task", 10),
                        ),
                    ],
                    ..Default::default()
                }),
            ),
            (
                config.join("mcp-config.json"),
                Edit::Json(Json {
                    mcp: Some((
                        vec!["mcpServers"],
                        json!({"type": "stdio", "command": path, "args": ["mcp"], "tools": ["*"]}),
                    )),
                    ..Default::default()
                }),
            ),
        ],
    });

    for a in &mut agents {
        a.detected |= a.program.is_some();
        if versions && a.detected {
            a.version = version_of(&a.program);
        }
    }
    agents
}

fn code_dirs() -> Vec<PathBuf> {
    let home = user_home();
    vec![
        home.join("Library/Application Support/Code/User"),
        dir("XDG_CONFIG_HOME", ".config").join("Code/User"),
        dir("APPDATA", "AppData/Roaming").join("Code/User"),
    ]
}

/// The plugin looks for the program itself; ours names the exact path as its first choice.
const OPENCODE_PLUGIN: &str = include_str!("../../../../integrations/opencode/src/tokwisp.ts");
const OPENCODE_PROGRAM: &str = r#"env.TOKWISP_BIN ?? """#;

/// Only the tools the hook can shorten, so that no process is started for the others.
const CLAUDE_TOOLS: &str = "^(Bash|Read|Grep|WebFetch|Agent|Task|mcp__(?!tokwisp__).*)$";

fn claude_hooks(hook: &dyn Fn(&str, &str) -> String) -> Vec<(&'static str, Value)> {
    let mut hooks: Vec<(&'static str, Value)> = [
        ("PreToolUse", Some("Bash"), "pre-tool-use", 10),
        ("PostToolUse", Some(CLAUDE_TOOLS), "post-tool-use", 10),
        ("SessionStart", None, "session-start", 10),
        ("PreCompact", None, "pre-compact", 10),
        ("Stop", None, "stop", 30),
        ("SubagentStop", None, "subagent-stop", 30),
        ("SessionEnd", None, "session-end", 10),
    ]
    .map(|(event, matcher, name, timeout)| {
        (event, group(matcher, hook("claude-code", name), timeout))
    })
    .into();
    // These two only count tokens, so the agent does not wait for them.
    for (_, v) in hooks.iter_mut().filter(|(e, _)| e.ends_with("Stop")) {
        v["hooks"][0]["async"] = json!(true);
    }
    hooks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("2.1.280 (Claude Code)"), Some((2, 1, 280)));
        assert_eq!(parse_version("codex-cli 0.147.0\n"), Some((0, 147, 0)));
        assert_eq!(parse_version("nothing 1.2"), None);
    }

    #[test]
    fn opencode_plugin_gets_our_path() {
        assert_eq!(OPENCODE_PLUGIN.matches(OPENCODE_PROGRAM).count(), 1);
    }

    #[test]
    fn windows_commands() {
        for (path, command) in [
            (r"C:\Users\a\tokwisp.exe", r"C:\Users\a\tokwisp.exe"),
            (r"C:\Users\a b\tw.exe", r#"cmd /c "C:\Users\a b\tw.exe""#),
        ] {
            assert_eq!(windows_command(path), command);
            assert!(edit::is_ours(&format!("{command} hook codex stop"), "hook"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn quoting() {
        assert_eq!(quoted(Path::new("/usr/bin/tokwisp")), "/usr/bin/tokwisp");
        assert_eq!(
            quoted(Path::new("/a b/it's/tokwisp")),
            r"'/a b/it'\''s/tokwisp'"
        );
        assert!(edit::is_ours(
            &format!("{} hook claude x", quoted(Path::new("/a $b/it's/tokwisp"))),
            "hook"
        ));
    }
}
