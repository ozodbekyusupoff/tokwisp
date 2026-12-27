//! What kind of output this is: from the command if it is known, and always from the text itself.
use crate::{filters, git, json, list, signal};

/// In order of priority: the first one found names the output.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    Json,
    Source,
    GitDiff,
    Test,
    Lint,
    Build,
    Docker,
    Install,
    GitLog,
    GitStatus,
    Table,
    Grep,
    Listing,
    Log,
    Trace,
    Text,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Json => "json",
            Kind::Source => "source",
            Kind::GitDiff => "git-diff",
            Kind::Test => "test",
            Kind::Lint => "lint",
            Kind::Build => "build",
            Kind::Docker => "docker",
            Kind::Install => "install",
            Kind::GitLog => "git-log",
            Kind::GitStatus => "git-status",
            Kind::Table => "table",
            Kind::Grep => "search",
            Kind::Listing => "listing",
            Kind::Log => "log",
            Kind::Trace => "stack-trace",
            Kind::Text => "text",
        }
    }
}

/// Never empty. Several kinds when one command line ran several tools.
pub fn detect(command: Option<&str>, text: &str) -> Vec<Kind> {
    let asked = command.map(|c| from_command(c, 0)).unwrap_or_default();
    if asked.contains(&Kind::Source) {
        let start = text.trim_start();
        // A small JSON file is probably about to be edited: keep it as it is on disk.
        let data =
            start.starts_with(['{', '[']) && text.len() > 4096 && json::parse(text).is_some();
        if data {
            return vec![Kind::Json];
        }
        // Next to a file, another program may have failed: its errors count.
        return if asked.iter().all(|k| *k == Kind::Source) {
            vec![Kind::Source]
        } else {
            vec![Kind::Source, Kind::Text]
        };
    }
    if text.trim_start().starts_with(['{', '[']) && json::parse(text).is_some() {
        return vec![Kind::Json];
    }
    let mut kinds = asked;
    kinds.sort();
    kinds.dedup();
    let settled = kinds
        .first()
        .is_some_and(|k| matches!(k, Kind::Grep | Kind::Listing));
    if !settled {
        let mut seen = from_text(text, !kinds.is_empty());
        seen.sort();
        for k in seen {
            if !kinds.contains(&k) {
                kinds.push(k);
            }
        }
    }
    if kinds.is_empty() {
        kinds.push(Kind::Text);
    }
    kinds
}

/// Splits a command line into simple commands (words without quotes), and says which ones read from a pipe.
fn commands(line: &str) -> Vec<(Vec<String>, bool)> {
    let mut out = vec![];
    let mut words = vec![];
    let mut word = String::new();
    let mut quote = None;
    let (mut open, mut piped) = (false, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => word.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                open = true;
            }
            (None, '\\') => word.extend(chars.next()),
            (None, ' ' | '\t' | '\n' | ';' | '|' | '&' | '(' | ')') => {
                // "2>&1" is not a separator
                if c == '&' && word.ends_with('>') {
                    word.push(c);
                    continue;
                }
                if open || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    open = false;
                }
                if !matches!(c, ' ' | '\t') {
                    let twice = chars.next_if_eq(&c).is_some();
                    if !words.is_empty() {
                        out.push((std::mem::take(&mut words), piped));
                    }
                    piped = c == '|' && !twice;
                }
            }
            (None, _) => word.push(c),
        }
    }
    if open || !word.is_empty() {
        words.push(word);
    }
    if !words.is_empty() {
        out.push((words, piped));
    }
    out
}

fn from_command(line: &str, depth: usize) -> Vec<Kind> {
    let mut kinds = vec![];
    let mut other = false;
    for (words, piped) in commands(line) {
        let found = simple(&words, depth);
        other |= found.is_empty() && !matches!(words[0].as_str(), "cd" | "echo" | "head" | "tail");
        // `npm test | tail` still shows test output; `cat x | jq .` shows what jq prints.
        if !piped || (kinds.is_empty() && !found.is_empty()) {
            kinds.extend(found);
        }
    }
    if other && kinds.contains(&Kind::Source) {
        kinds.push(Kind::Text);
    }
    kinds
}

fn simple(words: &[String], depth: usize) -> Vec<Kind> {
    use Kind::*;
    let mut w = words;
    loop {
        let Some(first) = w.first() else {
            return vec![];
        };
        let name = first.rsplit('/').next().unwrap_or(first);
        let skip = match name {
            _ if first.contains('=') && !first.starts_with('-') => 1,
            "sudo" | "env" | "time" | "nice" | "nohup" | "command" | "exec" | "npx" | "bunx"
            | "xargs" | "stdbuf" | "tokwisp" | "tw" | "doas" => 1,
            "timeout" => 2,
            "pnpm" | "yarn" | "npm" | "bun"
                if w.get(1)
                    .is_some_and(|a| matches!(a.as_str(), "exec" | "dlx" | "x")) =>
            {
                2
            }
            "uv" | "poetry" | "pipenv" | "pdm" | "hatch" | "rye"
                if w.get(1).is_some_and(|a| a == "run") =>
            {
                2
            }
            "bundle" if w.get(1).is_some_and(|a| a == "exec") => 2,
            "python" | "python3" | "py" if w.get(1).is_some_and(|a| a == "-m") => 2,
            _ if name.starts_with('-') || name == "run" || name == "--" => 1,
            _ => break,
        };
        w = &w[skip.min(w.len())..];
    }
    let prog = w[0].rsplit('/').next().unwrap_or(&w[0]);
    let args: Vec<&str> = w[1..].iter().map(String::as_str).collect();
    let mut plain = args.iter().copied().filter(|a| !a.starts_with('-'));
    let sub = plain.next().unwrap_or("");
    let script = if matches!(sub, "run" | "run-script") {
        plain.next().unwrap_or("")
    } else {
        sub
    };
    match prog {
        "sh" | "bash" | "zsh" if depth < 3 => match args
            .iter()
            .position(|a| a.starts_with('-') && a.ends_with('c'))
        {
            Some(p) => args
                .get(p + 1)
                .map(|c| from_command(c, depth + 1))
                .unwrap_or_default(),
            None => vec![],
        },
        "git" => {
            // `git -C dir diff`
            let sub = args
                .iter()
                .copied()
                .find(|a| {
                    matches!(
                        *a,
                        "diff"
                            | "show"
                            | "log"
                            | "reflog"
                            | "shortlog"
                            | "status"
                            | "grep"
                            | "ls-files"
                            | "ls-tree"
                            | "stash"
                    )
                })
                .unwrap_or("");
            match sub {
                // `git show HEAD:src/a.rs` prints the file
                "show" if args.iter().any(|a| is_blob(a)) => vec![Source],
                "diff" | "show" => vec![GitDiff],
                "log" | "reflog" | "shortlog" => vec![GitLog],
                "status" => vec![GitStatus],
                "grep" => vec![Grep],
                "ls-files" | "ls-tree" => vec![Listing],
                _ => vec![],
            }
        }
        "npm" | "pnpm" | "yarn" | "bun" => match script {
            "i" | "ci" | "install" | "add" | "update" | "up" | "upgrade" | "remove"
            | "uninstall" | "audit" | "dedupe" => vec![Install],
            "" if prog == "yarn" => vec![Install],
            s if s == "t" || s.starts_with("test") || s.contains("e2e") => vec![Test],
            s if s.starts_with("build") => vec![Build],
            s if s.contains("lint") || s.contains("typecheck") || s.contains("type-check") => {
                vec![Lint]
            }
            _ => vec![],
        },
        "cargo" => match sub.trim_start_matches('+') {
            "test" | "t" | "nextest" | "bench" => vec![Test, Build],
            "clippy" => vec![Lint, Build],
            "add" | "fetch" | "update" => vec![Install],
            "tree" => vec![],
            _ => vec![Build],
        },
        "go" => match sub {
            "test" => vec![Test, Build],
            "mod" | "get" | "install" => vec![Install],
            "build" | "vet" | "run" => vec![Build],
            _ => vec![],
        },
        "node" | "deno" if args.contains(&"--test") || sub == "test" => vec![Test],
        "dotnet" | "swift" | "xcodebuild" | "bazel" | "gradle" | "gradlew" | "mvn" | "mvnw"
        | "make" | "gmake" | "just" | "sbt" => {
            if args
                .iter()
                .any(|a| a.contains("test") || a.contains("check") || a.contains("verify"))
            {
                vec![Test, Build]
            } else {
                vec![Build]
            }
        }
        "pytest" | "py.test" | "tox" | "nox" | "unittest" | "jest" | "vitest" | "mocha" | "ava"
        | "playwright" | "cypress" | "rspec" | "phpunit" | "pest" | "ctest" | "tap" => vec![Test],
        "tsc" | "gcc" | "g++" | "cc" | "clang" | "clang++" | "cmake" | "ninja" | "meson"
        | "rustc" | "javac" | "webpack" | "vite" | "next" | "rollup" | "esbuild" | "msbuild"
        | "turbo" | "nx" => vec![Build],
        "eslint" | "ruff" | "mypy" | "flake8" | "pylint" | "biome" | "stylelint" | "shellcheck"
        | "golangci-lint" | "pyright" | "prettier" | "rubocop" | "oxlint" | "black" => vec![Lint],
        "pip" | "pip3" | "pipx" | "uv" | "poetry" | "pdm" | "bundle" | "gem" | "composer"
        | "apt" | "apt-get" | "brew" | "dnf" | "yum" | "apk" | "conda" => vec![Install],
        "docker" | "podman" | "nerdctl" | "docker-compose" | "buildah" => {
            match args.iter().copied().find(|a| {
                matches!(
                    *a,
                    "build" | "pull" | "push" | "ps" | "images" | "ls" | "logs" | "stats" | "up"
                )
            }) {
                Some("ps" | "images" | "ls" | "stats") => vec![Table],
                Some("logs") => vec![Log],
                Some(_) => vec![Docker],
                None => vec![],
            }
        }
        "kubectl" | "oc" | "helm" => match sub {
            "get" | "top" | "list" => vec![Table],
            "logs" => vec![Log],
            _ => vec![],
        },
        "journalctl" | "dmesg" => vec![Log],
        "ls" | "find" | "fd" | "fdfind" | "tree" | "exa" | "eza" => vec![Listing],
        "grep" | "rg" | "ag" | "ack" | "egrep" | "fgrep" => {
            if args.iter().any(|a| a.contains(".log")) {
                vec![Log]
            } else {
                vec![Grep]
            }
        }
        "cat" | "bat" | "head" | "tail" | "sed" | "nl" | "less" | "more"
            if args.iter().any(|a| is_source(a)) =>
        {
            vec![Source]
        }
        _ => vec![],
    }
}

/// "HEAD~2:src/a.rs", but not "--format=%h:%s" or ":/message".
fn is_blob(arg: &str) -> bool {
    !arg.starts_with('-')
        && arg
            .split_once(':')
            .is_some_and(|(_, path)| !path.is_empty() && !path.starts_with('/'))
}

fn is_source(arg: &str) -> bool {
    const EXT: [&str; 52] = [
        "rs", "py", "js", "ts", "tsx", "jsx", "mjs", "cjs", "go", "java", "kt", "c", "h", "cc",
        "cpp", "hpp", "cs", "rb", "php", "swift", "scala", "sh", "bash", "zsh", "sql", "html",
        "css", "scss", "vue", "svelte", "json", "jsonc", "yaml", "yml", "toml", "md", "mdx", "xml",
        "ini", "cfg", "conf", "env", "proto", "graphql", "tf", "lua", "dart", "ex", "exs",
        "gradle", "r", "zig",
    ];
    let name = arg.rsplit('/').next().unwrap_or(arg);
    matches!(
        name,
        "Dockerfile" | "Makefile" | "Gemfile" | "Rakefile" | ".gitignore" | ".env"
    ) || name.rsplit_once('.').is_some_and(|(_, e)| EXT.contains(&e))
}

/// `known`: the command already says something, so weak evidence is not needed.
fn from_text(text: &str, known: bool) -> Vec<Kind> {
    use Kind::*;
    let mut kinds = vec![];
    if text.starts_with("diff --git ")
        || text.contains("\ndiff --git ")
        || (text.contains("\n@@ -") && text.contains("--- ") && text.contains("\n+++ "))
    {
        kinds.push(GitDiff);
    }
    let mut sample: Vec<&str> = text.lines().take(2000).collect();
    if sample.len() == 2000 {
        sample.extend(text.lines().rev().take(1000));
    }
    let (
        mut n,
        mut test,
        mut ticks,
        mut summary,
        mut install,
        mut build,
        mut docker,
        mut lint,
        mut stamps,
        mut frames,
        mut hits,
        mut paths,
        mut status,
        mut commits,
        mut short,
        mut folders,
        mut words,
    ) = (0usize, 0, 0, false, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    for line in &sample {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        n += 1;
        summary |= filters::is_test_summary(t);
        if filters::passed(t).is_some() {
            if t.starts_with(['✓', '✔', '√', '✅']) {
                ticks += 1;
            } else {
                test += 1;
            }
        }
        match filters::tool_of(t) {
            Some(Install) => install += 1,
            Some(Docker) => docker += 1,
            Some(Lint) => lint += 1,
            Some(_) => build += 1,
            None => {}
        }
        // "api-1  | [info] …"
        let own = t
            .split_once(" | ")
            .filter(|p| p.0.len() < 40)
            .map_or(t, |p| p.1);
        let is_log = signal::stamp(own) > 0 || level(own) || signal::status(t) > 0;
        stamps += usize::from(is_log);
        frames += usize::from(filters::is_frame(t));
        hits += usize::from(!is_log && list::hit(line).is_some());
        paths += usize::from(list::is_path(line) || list::is_long(line) || t.contains("── "));
        status += usize::from(git::is_status(line));
        commits += usize::from(git::commit_hash(line).is_some());
        folders += usize::from(list::is_section(line));
        words += usize::from(!t.contains(' '));
        short += usize::from(git::is_short_commit(line));
    }
    if commits > 0 || (short >= 5 && short * 5 >= n * 4) {
        kinds.push(GitLog);
    }
    let branch = text.contains("On branch ") || text.contains("HEAD detached");
    if (branch && (status > 0 || text.contains("nothing to commit")))
        || (!known && status * 10 >= n * 9 && status > 0)
    {
        kinds.push(GitStatus);
    }
    if test > 0 || summary || (ticks > 5 && !known) {
        kinds.push(Test);
    }
    for (hits, kind) in [
        (install, Install),
        (docker, Docker),
        (lint, Lint),
        (build, Build),
    ] {
        if hits >= 2 || (hits == 1 && n < 20) {
            kinds.push(kind);
        }
    }
    if n > 0 && kinds.is_empty() && !known {
        if hits >= 3 && hits * 5 >= n * 4 {
            kinds.push(Grep);
        } else if (paths >= 8 && paths * 5 >= n * 4) || (folders >= 3 && words * 10 >= n * 9) {
            kinds.push(Listing);
        } else if filters::header(sample[0]).is_some() && n > 2 {
            kinds.push(Table);
        }
    }
    if n > 0 && stamps >= 3 && stamps * 5 >= n * 2 && !kinds.contains(&GitDiff) {
        kinds.push(Log);
    }
    if kinds.is_empty()
        && !known
        && (frames >= 3 || text.contains("Traceback (most recent call last)"))
    {
        kinds.push(Trace);
    }
    kinds
}

fn level(t: &str) -> bool {
    let t = t.trim_start_matches(['[', '<']);
    [
        "INFO",
        "WARN",
        "DEBUG",
        "TRACE",
        "ERROR",
        "FATAL",
        "info]",
        "warn]",
        "error]",
        "debug]",
        "{\"level\"",
        "{\"time",
        "level=",
    ]
    .iter()
    .any(|l| t.starts_with(l))
        && !t.starts_with("INFO] ")
        && !t.starts_with("ERROR] ")
        && !t.starts_with("WARNING] ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_commands() {
        let first = |c: &str| {
            let mut k = from_command(c, 0);
            k.sort();
            k.first().copied()
        };
        for (c, k) in [
            ("cd app && npm test", Kind::Test),
            ("CI=1 FOO='a b' npx jest --ci 2>&1 | tail -50", Kind::Test),
            ("pnpm exec vitest run", Kind::Test),
            ("sudo docker compose build", Kind::Docker),
            ("bash -lc 'cargo test -p x'", Kind::Test),
            ("python3 -m pytest -q", Kind::Test),
            ("timeout 60 uv run ruff check .", Kind::Lint),
            ("git -C ../x diff HEAD~1", Kind::GitDiff),
            ("pip install -r requirements.txt", Kind::Install),
            ("cat src/main.rs", Kind::Source),
            ("rg -n foo src; echo done", Kind::Grep),
            ("grep ERROR app.log", Kind::Log),
            ("tw run -- cargo build", Kind::Build),
        ] {
            assert_eq!(first(c), Some(k), "{c}");
        }
        for c in ["echo hi", "", "'", "cd x", "\\", "a=1"] {
            assert_eq!(first(c), None, "{c}");
        }
    }
}
