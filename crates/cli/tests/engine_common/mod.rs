//! A private home, project and store for every test. Nothing here touches the user's real files.
#![allow(dead_code)]
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use tokwisp_store::{Event, Filter, Store};

pub const BIN: &str = env!("CARGO_BIN_EXE_tokwisp");

pub struct World {
    pub dir: tempfile::TempDir,
    pub project: PathBuf,
}

impl World {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::create_dir_all(dir.path().join("home")).unwrap();
        let w = World {
            project: project.canonicalize().unwrap(),
            dir,
        };
        // Hooks wrap only what can be started; a test machine need not have these.
        for name in ["npm", "npx", "cargo"] {
            w.program(name, "exit 0");
        }
        #[cfg(unix)]
        w.link("tw");
        w
    }
    /// Puts this program on the PATH under that name.
    #[cfg(unix)]
    pub fn link(&self, name: &str) {
        std::os::unix::fs::symlink(BIN, self.dir.path().join("bin").join(name)).unwrap();
    }
    /// A shell script that is found before any real program of that name.
    pub fn program(&self, name: &str, body: &str) {
        let bin = self.dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(name), format!("#!/bin/sh\n{body}\n")).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(
            bin.join(name),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
    }
    /// Runs a line the way an agent's shell does.
    pub fn shell(&self, line: &str) -> Output {
        let mut sh = Command::new("sh");
        sh.args(["-c", line]).current_dir(&self.project);
        for (k, v) in self.command(&[]).get_envs() {
            match v {
                Some(v) => sh.env(k, v),
                None => sh.env_remove(k),
            };
        }
        feed(sh, b"")
    }
    pub fn home(&self) -> PathBuf {
        self.dir.path().join("tw")
    }
    pub fn claude(&self) -> PathBuf {
        self.dir.path().join("claude")
    }
    pub fn command_in(&self, cwd: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(BIN);
        c.args(args).current_dir(cwd);
        for k in [
            "TOKWISP_DISABLE",
            "CLAUDE_PROJECT_DIR",
            "NO_COLOR",
            "COLUMNS",
            "BASH_MAX_OUTPUT_LENGTH",
            "TOKWISP_STATUSLINE",
        ] {
            c.env_remove(k);
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path = std::iter::once(self.dir.path().join("bin")).chain(std::env::split_paths(&path));
        c.env("PATH", std::env::join_paths(path).unwrap())
            .env("TOKWISP_HOME", self.home())
            .env("HOME", self.dir.path().join("home"))
            .env("USERPROFILE", self.dir.path().join("home"))
            .env("CLAUDE_CONFIG_DIR", self.claude())
            .env("CODEX_HOME", self.dir.path().join("codex"))
            .env("LC_ALL", "en_US.UTF-8")
            .env("TERM", "xterm-256color");
        c
    }
    pub fn command(&self, args: &[&str]) -> Command {
        self.command_in(&self.project, args)
    }
    pub fn run(&self, args: &[&str], stdin: &str) -> Output {
        feed(self.command(args), stdin.as_bytes())
    }
    /// Standard output of a command that has to succeed.
    pub fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args, "");
        assert!(
            o.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    }
    /// The hook's reply. It always exits with 0 and stays silent on stderr.
    pub fn hook(&self, agent: &str, event: &str, input: &Value) -> Option<Value> {
        let o = self.run(&["hook", agent, event], &input.to_string());
        assert_eq!(o.status.code(), Some(0));
        assert!(
            o.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
        (!o.stdout.is_empty()).then(|| serde_json::from_slice(&o.stdout).unwrap())
    }
    pub fn store(&self) -> Store {
        Store::open_at(&self.home().join("tokwisp.db")).unwrap()
    }
    pub fn events(&self) -> Vec<Event> {
        self.store().events(&Filter::default(), 1000).unwrap()
    }
    pub fn script(&self, name: &str, body: &str) -> String {
        let p = self.project.join(name);
        std::fs::write(&p, body).unwrap();
        p.to_str().unwrap().into()
    }
}

pub fn feed(mut c: Command, stdin: &[u8]) -> Output {
    let mut child: Child = c
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A program may stop reading early, which is its right.
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

/// Output of a test run: many passing tests around one failure.
pub fn test_log() -> String {
    let mut s = String::from("running 400 tests\n");
    for i in 0..400 {
        if i == 217 {
            s.push_str("test parser::rejects_bad_input ... FAILED\n");
        } else {
            s.push_str(&format!("test module_{}::case_number_{i} ... ok\n", i % 7));
        }
    }
    s.push_str("\nfailures:\n\n---- parser::rejects_bad_input stdout ----\nthread 'parser::rejects_bad_input' panicked at src/parser.rs:88:9:\nassertion `left == right` failed\n  left: 3\n right: 4\n\nfailures:\n    parser::rejects_bad_input\n\ntest result: FAILED. 399 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.31s\n");
    s
}

pub const MUST_KEEP: &[&str] = &[
    "parser::rejects_bad_input",
    "src/parser.rs:88:9",
    "left: 3",
    "right: 4",
    "1 failed",
];

pub fn reference(text: &str) -> String {
    let at = text
        .rfind(" expand ")
        .unwrap_or_else(|| panic!("no reference in {text}"))
        + 8;
    text[at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect()
}
