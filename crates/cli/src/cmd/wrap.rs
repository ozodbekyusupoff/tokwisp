//! Decides whether a shell command may be rewritten to `tokwisp run -- <command>`.
//! Only a single, plainly written test, build, install or lint command qualifies. The rest runs untouched.
use super::core::{base, is_assignment, shell_words};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Splits one simple command into words. None for anything a shell would treat as more than words
/// (operators, substitutions, expansions, comments, several lines) and for unbalanced quotes.
pub fn words(command: &str) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => out.extend(word.take()),
            '\'' => {
                let w = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        '\n' => return None,
                        c => w.push(c),
                    }
                }
            }
            '"' => {
                let w = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '$' | '`' | '\\' | '!' | '\n' => return None,
                        c => w.push(c),
                    }
                }
            }
            '|' | '&' | ';' | '<' | '>' | '(' | ')' | '$' | '`' | '\\' | '!' | '#' | '{' | '}' => {
                return None
            }
            c if c.is_control() => return None,
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    Some(out)
}

/// Runners that exist to test, build or check; any arguments are fine.
const TOOLS: &[&str] = &[
    "jest",
    "vitest",
    "mocha",
    "ava",
    "tsc",
    "eslint",
    "stylelint",
    "biome",
    "pytest",
    "ruff",
    "mypy",
    "pyright",
    "flake8",
    "pylint",
    "tox",
    "nox",
    "phpunit",
    "pest",
    "phpstan",
    "psalm",
    "rspec",
    "rubocop",
    "golangci-lint",
    "ctest",
    "ninja",
    "swiftlint",
    "ktlint",
    "shellcheck",
    "clang-tidy",
];

/// Script or target names that say they test, build or check: "test", "test:unit", "build-web".
fn harmless(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "test",
        "tests",
        "build",
        "lint",
        "typecheck",
        "type-check",
        "check",
        "compile",
        "tsc",
        "unit",
        "e2e",
    ];
    let first = name.split([':', '.']).next().unwrap_or(name);
    NAMES
        .iter()
        .any(|n| first == *n || first.strip_prefix(n).is_some_and(|r| r.starts_with('-')))
}

fn noisy(w: &[String]) -> bool {
    let a: Vec<&str> = w.iter().map(String::as_str).collect();
    // Interactive or endless variants print as they go.
    if a.iter().any(|f| {
        *f == "-w"
            || *f == "--ui"
            || *f == "--pdb"
            || f.starts_with("--inspect")
            || (f.starts_with("--watch") && *f != "--watch=false")
    }) {
        return false;
    }
    let program = base(a[0]).trim_end_matches(".exe");
    // A path is fine for project wrappers and local bins, not for an arbitrary file that happens to share a name.
    if a[0].contains('/')
        && !["./gradlew", "./mvnw"].contains(&a[0])
        && !a[0].contains("node_modules/.bin/")
        && !a[0].contains("/bin/")
    {
        return false;
    }
    let sub = a.get(1).copied().unwrap_or("");
    let script = a.get(2).copied().unwrap_or("");
    if TOOLS.contains(&program) {
        return true;
    }
    match program {
        "npm" | "pnpm" | "yarn" | "bun" => match sub {
            "test" | "t" | "install" | "i" | "ci" | "add" => true,
            "run" | "run-script" => harmless(script),
            "exec" | "x" | "dlx" => TOOLS.contains(&script),
            _ => program != "npm" && harmless(sub),
        },
        "npx" | "bunx" => TOOLS.contains(&sub),
        "cargo" => ["test", "build", "check", "clippy", "nextest"].contains(&sub),
        "go" => ["test", "build", "vet"].contains(&sub),
        "python" | "python3" | "py" => {
            sub == "-m"
                && (TOOLS.contains(&script)
                    || script == "unittest"
                    || (script == "pip" && a.get(3) == Some(&"install")))
        }
        "pip" | "pip3" => sub == "install",
        "uv" => {
            ["sync", "lock"].contains(&sub)
                || (sub == "pip" && script == "install")
                || (sub == "run" && TOOLS.contains(&script))
        }
        "poetry" => {
            ["install", "update"].contains(&sub) || (sub == "run" && TOOLS.contains(&script))
        }
        "bundle" => sub == "install" || (sub == "exec" && TOOLS.contains(&script)),
        "composer" => ["install", "update", "test"].contains(&sub),
        "make" | "gmake" | "just" => {
            a.len() > 1
                && a[1..]
                    .iter()
                    .all(|t| harmless(t) || *t == "all" || t.starts_with("-j"))
        }
        "gradle" | "gradlew" => {
            a.len() > 1
                && a[1..].iter().all(|t| {
                    t.starts_with('-')
                        || ["test", "build", "check", "assemble", "clean", "lint"]
                            .contains(&t.rsplit(':').next().unwrap_or(t))
                })
        }
        "mvn" | "mvnw" => {
            a.len() > 1
                && a[1..].iter().all(|t| {
                    t.starts_with('-')
                        || [
                            "test",
                            "verify",
                            "package",
                            "compile",
                            "clean",
                            "test-compile",
                        ]
                        .contains(t)
                })
        }
        "dotnet" => ["test", "build", "restore"].contains(&sub),
        "swift" => ["test", "build"].contains(&sub),
        "cmake" => sub == "--build",
        "docker" => sub == "build" || (sub == "buildx" && script == "build"),
        _ => false,
    }
}

/// The rewritten command, or None to leave it alone. Text and quoting of the original are kept as they are.
pub fn rewrite(command: &str, binary: &Path) -> Option<String> {
    let command = command.trim();
    if command.is_empty() || command.len() > 2000 {
        return None;
    }
    // `2>&1` at the end changes nothing here: both streams are captured together anyway.
    let (plain, suffix) = match command.strip_suffix("2>&1") {
        Some(p) if p.ends_with(' ') => (p.trim_end(), " 2>&1"),
        _ => (command, ""),
    };
    let all = words(plain)?;
    let skip = all.iter().take_while(|w| is_assignment(w)).count();
    let rest = &all[skip..];
    if rest.is_empty() || !noisy(rest) {
        return None;
    }
    // Assignments stay in front, where the shell and the permission rules expect them. A quoted one is not split safely.
    let mut tail = plain;
    for w in &all[..skip] {
        tail = tail.strip_prefix(w.as_str())?.trim_start();
    }
    let front = &plain[..plain.len() - tail.len()];
    Some(format!(
        "{front}{} run -- {tail}{suffix}",
        quote(&binary.to_string_lossy())
    ))
}

pub fn quote(path: &str) -> String {
    if !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+:@".contains(c))
    {
        path.into()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// The program and its arguments, the same whether read from the command text or from argv. Hashed: arguments can hold secrets.
/// `open` means that these are only the first words.
fn fingerprint(project: &str, argv: &[String], open: bool) -> String {
    let mut h = std::hash::DefaultHasher::new();
    (project, argv, open).hash(&mut h);
    format!("{:016x}", h.finish())
}

/// The key under which the hook leaves its note. The shell expands `*.ts` before `run` sees it, so the key ends there.
pub fn note_key(project: &str, argv: &[String]) -> String {
    match argv
        .iter()
        .position(|w| w.contains(['*', '?', '[']) || w.starts_with('~'))
    {
        Some(n) => fingerprint(project, &argv[..n], true),
        None => fingerprint(project, argv, false),
    }
}

/// The keys `run` has to look under, the most exact one first.
pub fn note_keys<'a>(project: &'a str, argv: &'a [String]) -> impl Iterator<Item = String> + 'a {
    let open = (1..=argv.len().min(32)).rev();
    std::iter::once(fingerprint(project, argv, false))
        .chain(open.map(move |n| fingerprint(project, &argv[..n], true)))
}

/// Can the program be started without a shell? If not, the shell knows it as a function or an alias (nvm loads npm that way).
pub fn startable(program: &str, cwd: &Path) -> bool {
    let is_file = |p: PathBuf| {
        p.is_file()
            || (cfg!(windows)
                && ["exe", "cmd", "bat"]
                    .iter()
                    .any(|e| p.with_extension(e).is_file()))
    };
    if program.contains('/') {
        return is_file(cwd.join(program));
    }
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|d| is_file(d.join(program))))
}

pub fn argv_of(command: &str) -> Option<Vec<String>> {
    let command = command.trim();
    let all = words(command.strip_suffix("2>&1").unwrap_or(command))?;
    Some(all.into_iter().skip_while(|w| is_assignment(w)).collect())
}

/// Does the command (or any part of a compound one) call us? Then its output is already what it should be.
pub fn calls_us(command: &str) -> bool {
    shell_words(command).any(|w| matches!(base(w).trim_end_matches(".exe"), "tw" | "tokwisp"))
}

/// A deny or ask rule and the sandbox's `excludedCommands` cannot see a command behind the wrapper.
/// If a readable one names the program, do not wrap.
/// Unreadable settings count as a match. Rules given on the agent's command line are invisible to a hook.
pub fn claude_rule_may_apply(program: &str, root: &Path, cwd: &Path) -> bool {
    let mut files = Vec::new();
    if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(user_home()?.join(".claude")))
    {
        files.push(dir.join("settings.json"));
    }
    let started_in = std::env::var_os("CLAUDE_PROJECT_DIR").map(PathBuf::from);
    for dir in [Some(root), Some(cwd), started_in.as_deref()]
        .into_iter()
        .flatten()
    {
        files.push(dir.join(".claude/settings.json"));
        files.push(dir.join(".claude/settings.local.json"));
    }
    let managed = Path::new(if cfg!(target_os = "macos") {
        "/Library/Application Support/ClaudeCode"
    } else if cfg!(windows) {
        "C:\\Program Files\\ClaudeCode"
    } else {
        "/etc/claude-code"
    });
    files.push(managed.join("managed-settings.json"));
    files.extend(listing(&managed.join("managed-settings.d"), "json"));
    files.iter().any(|f| settings_name(f, program))
}

fn settings_name(file: &Path, program: &str) -> bool {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) => {
            return e.kind() != std::io::ErrorKind::NotFound
                && e.kind() != std::io::ErrorKind::NotADirectory
        }
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return true;
    };
    let strings = |v: &serde_json::Value| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| r.as_str().map(Into::into))
            .collect()
    };
    let names = |pattern: &str| {
        let first = pattern
            .split([' ', ':'])
            .find(|w| !is_assignment(w))
            .unwrap_or("");
        first.is_empty() || first.contains('*') || base(first) == base(program)
    };
    strings(&v["sandbox"]["excludedCommands"])
        .iter()
        .any(|c| names(c))
        || ["deny", "ask"]
            .iter()
            .flat_map(|k| strings(&v["permissions"][k]))
            .any(|rule| {
                let Some(inner) = rule.strip_prefix("Bash") else {
                    return false;
                };
                let Some(inner) = inner.strip_prefix('(') else {
                    return inner.is_empty();
                };
                names(inner.trim_end_matches(')'))
            })
}

/// Same for Codex `prefix_rule(pattern=["npm", ...], decision="forbidden")` files and managed requirements.
pub fn codex_rule_may_apply(program: &str, root: &Path) -> bool {
    let mut files = vec![PathBuf::from("/etc/codex/requirements.toml")];
    if let Some(dir) = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(user_home()?.join(".codex")))
    {
        files.extend(listing(&dir.join("rules"), "rules"));
    }
    files.extend(listing(&root.join(".codex/rules"), "rules"));
    files.extend(listing(Path::new("/etc/codex/rules"), "rules"));
    let name = base(program);
    files.iter().any(|f| match std::fs::read_to_string(f) {
        Ok(t) => {
            (t.contains("forbidden") || t.contains("prompt"))
                && (t.contains(&format!("\"{name}\"")) || t.contains(&format!("'{name}'")))
        }
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    })
}

fn listing(dir: &Path, extension: &str) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == extension))
        .collect()
}

pub fn user_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(c: &str) -> Option<String> {
        rewrite(c, Path::new("/opt/tokwisp"))
    }

    #[test]
    fn wraps_simple_noisy_commands() {
        for (from, to) in [
            ("npm test", "/opt/tokwisp run -- npm test"),
            (
                "  cargo test -- \"my case\" ",
                "/opt/tokwisp run -- cargo test -- \"my case\"",
            ),
            (
                "npm run test:unit 2>&1",
                "/opt/tokwisp run -- npm run test:unit 2>&1",
            ),
            (
                "CI=1 npx jest src/*.ts",
                "CI=1 /opt/tokwisp run -- npx jest src/*.ts",
            ),
            (
                "./gradlew :app:test --info",
                "/opt/tokwisp run -- ./gradlew :app:test --info",
            ),
            (
                "python3 -m pytest -q",
                "/opt/tokwisp run -- python3 -m pytest -q",
            ),
            ("make test -j4", "/opt/tokwisp run -- make test -j4"),
        ] {
            assert_eq!(r(from).as_deref(), Some(to), "{from}");
        }
        assert_eq!(
            rewrite("npm ci", Path::new("/My Apps/it's/tw")).unwrap(),
            "'/My Apps/it'\\''s/tw' run -- npm ci"
        );
    }

    #[test]
    fn leaves_everything_else_alone() {
        for c in [
            "",
            "ls",
            "git status",
            "git push",
            "rm -rf x",
            "npm test && rm -rf x",
            "npm test | tail -5",
            "npm test; ls",
            "npm test > out",
            "npm test $(id)",
            "npm test `id`",
            "npm test $X",
            "npm test \"$X\"",
            "npm test &",
            "npm test\nls",
            "npm test 'x",
            "npm run deploy",
            "npm publish",
            "npm run test-all --watch",
            "make deploy",
            "make",
            "make test deploy",
            "tsc -w",
            "jest --watchAll",
            "npx cowsay",
            "npm test # hi",
            "npm test {a,b}",
            "/opt/tokwisp run -- npm test",
            "tw run -- npm test",
            "/tmp/evil/npm test",
            "X=\"a b\" npm test",
            "npm test \\",
            "bash -c 'npm test'",
            "npm test!",
            "gradle publish",
            "mvn deploy",
            "npm\u{0} test",
        ] {
            assert_eq!(r(c), None, "{c:?}");
        }
        assert!(r(&format!("npm test {}", "a".repeat(3000))).is_none());
    }

    #[test]
    fn both_sides_find_the_same_note() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let found = |command: &str, argv: &[&str]| {
            let key = note_key("p", &argv_of(command).unwrap());
            note_keys("p", &v(argv)).any(|k| k == key)
        };
        assert!(found(
            "A=1 cargo test -- \"my case\" 2>&1",
            &["cargo", "test", "--", "my case"]
        ));
        assert!(found(
            "npx eslint src/*.ts",
            &["npx", "eslint", "src/a.ts", "src/b.ts"]
        ));
        assert!(found(
            "npx eslint 'src/*.ts'",
            &["npx", "eslint", "src/*.ts"]
        ));
        assert!(!found("npm test", &["npm", "test", "--", "x"]));
        assert!(!found("npx eslint src/*.ts", &["npx", "tsc"]));
    }

    #[test]
    fn finds_our_own_calls() {
        for c in [
            "tw expand tw_1",
            "cd x && /usr/bin/tokwisp run -- ls",
            "echo $(tw stats)",
        ] {
            assert!(calls_us(c), "{c}");
        }
        assert!(!calls_us("cat twine.txt"));
    }

    #[test]
    fn rules_that_name_the_program() {
        let dir = std::env::temp_dir().join(format!("tokwisp-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("settings.json");
        for (rules, hit) in [
            (r#"{"permissions":{"deny":["Bash(npm install *)"]}}"#, true),
            (r#"{"permissions":{"ask":["Bash(npm:*)"]}}"#, true),
            (r#"{"permissions":{"deny":["Bash"]}}"#, true),
            (r#"{"permissions":{"deny":["Bash(* install)"]}}"#, true),
            (
                r#"{"permissions":{"deny":["Bash(rm *)","Read(./npm)","BashOutput"],"allow":["Bash(npm *)"]}}"#,
                false,
            ),
            (r#"{"sandbox":{"excludedCommands":["npm *"]}}"#, true),
            (r#"{"sandbox":{"excludedCommands":["docker"]}}"#, false),
            ("{}", false),
            ("{ // broken", true),
        ] {
            std::fs::write(&f, rules).unwrap();
            assert_eq!(settings_name(&f, "npm"), hit, "{rules}");
        }
        assert!(!settings_name(&dir.join("missing.json"), "npm"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
