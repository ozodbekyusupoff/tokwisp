//! Code questions, answered the same way for the command line and for MCP.
use super::core::*;
use super::wrap::user_home;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use tokwisp_context::{extract, outline, render_outline, Hit, Index, Symbol};
use tokwisp_tokens::estimate;

/// No answer is longer than this many estimated tokens; longer ones say how to get the rest.
pub const MAX_ANSWER: usize = 8000;
/// A file up to this size is returned whole when nothing narrower was asked for.
const SMALL_FILE: usize = 1500;
const MAX_FILE: u64 = 10 << 20;

pub fn index(ctx: &Ctx) -> Result<Index, String> {
    let root = ctx
        .root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", ctx.root.display()))?;
    let home = user_home().and_then(|h| h.canonicalize().ok());
    if root.parent().is_none() || Some(&root) == home.as_ref() {
        return Err(format!(
            "{} is not a project folder; start inside a project",
            root.display()
        ));
    }
    Index::open(&root, &index_file(&ctx.project)?)
}

pub fn index_file(project: &str) -> Result<PathBuf, String> {
    let dir = tokwisp_store::home().join("index");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(dir.join(format!("{project}.db")))
}

pub fn load(path: &Path) -> Result<String, String> {
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let meta = std::fs::metadata(path).map_err(|e| fail(&e))?;
    if !meta.is_file() {
        return Err(fail(&"not a file"));
    }
    if meta.len() > MAX_FILE {
        return Err(fail(&"larger than 10 MB"));
    }
    String::from_utf8(std::fs::read(path).map_err(|e| fail(&e))?)
        .map_err(|_| fail(&"not a text file"))
}

/// Resolves a path a model asked for. Links are followed first, so nothing outside the root is reachable.
pub fn inside(root: &Path, path: &str) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", root.display()))?;
    let asked = root.join(path);
    if secret(&asked) {
        return Err(format!("{path}: files that hold secrets are not read"));
    }
    // The same answer for "outside" and "outside and missing": nothing is revealed about other folders.
    let outside = || format!("{path}: outside the project");
    let real = match asked.canonicalize() {
        Ok(p) => p,
        Err(_)
            if Path::new(path)
                .components()
                .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) =>
        {
            return Err(outside())
        }
        Err(e) => return Err(format!("{path}: {e}")),
    };
    if !real.starts_with(&root) {
        return Err(outside());
    }
    if secret(real.strip_prefix(&root).unwrap_or(&real)) {
        return Err(format!("{path}: files that hold secrets are not read"));
    }
    Ok(real)
}

const SECRET_ENDINGS: &[&str] = &[
    ".env",
    ".pem",
    ".key",
    ".p12",
    ".pfx",
    ".jks",
    ".keystore",
    ".kdbx",
    ".ppk",
];
const SECRET_NAMES: &[&str] = &[
    ".netrc",
    "_netrc",
    ".npmrc",
    ".pypirc",
    ".pgpass",
    ".htpasswd",
    ".git-credentials",
    "credentials",
    "credentials.json",
    "secrets.json",
    "secrets.yml",
    "secrets.yaml",
    "service-account.json",
];
const SECRET_KEYS: &[&str] = &["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"];

pub fn secret(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let example = [".example", ".sample", ".template", ".dist"]
        .iter()
        .any(|e| name.ends_with(e));
    let folder = path.components().any(|c| {
        let c = c.as_os_str().to_string_lossy().to_lowercase();
        [".git", ".ssh", ".aws", ".gnupg", ".kube"].contains(&c.as_str())
    });
    folder
        || (!example
            && (name.starts_with(".env.")
                || SECRET_ENDINGS.iter().any(|e| name.ends_with(e))
                || SECRET_NAMES.contains(&name.as_str())
                || (SECRET_KEYS.iter().any(|k| name.starts_with(k)) && !name.ends_with(".pub"))))
}

/// Cuts at a line end and says so.
pub fn bounded(text: String, more: &str) -> String {
    if estimate(&text) <= MAX_ANSWER {
        return text;
    }
    let mut out = String::new();
    let mut used = 0;
    let total = text.lines().count();
    for (i, l) in text.lines().enumerate() {
        used += estimate(l) + 1;
        if used > MAX_ANSWER {
            if i == 0 {
                out.extend(l.chars().take(MAX_ANSWER));
                out.push('\n');
            }
            out.push_str(&format!(
                "[TokWisp: cut after line {} of {total}; {more}]",
                i.max(1)
            ));
            return out;
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

fn line_at(s: &Symbol) -> String {
    format!("{}-{} {}", s.start, s.end, s.signature)
}

pub fn outline_text(path: &Path, shown: &str, source: &str) -> Result<String, String> {
    let o = outline(path, source);
    if o.symbols.is_empty() {
        return Err(format!(
            "{shown}: no outline for this file ({} lines); read it instead",
            o.lines
        ));
    }
    Ok(render_outline(Path::new(shown), &o))
}

pub fn symbol_text(path: &Path, shown: &str, source: &str, name: &str) -> Result<String, String> {
    let found = extract(path, source, name);
    if found.is_empty() {
        return Err(format!("{shown}: no symbol named {name}"));
    }
    Ok(found
        .iter()
        .map(|(s, body)| {
            format!(
                "{shown} lines {}-{}\n{}\n",
                s.start,
                s.end,
                body.trim_end_matches('\n')
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

/// Text of an answer, and whether it stands in for a longer read of the whole file.
pub fn read(
    path: &Path,
    shown: &str,
    symbol: Option<&str>,
    lines: Option<&str>,
    full: bool,
) -> Result<(String, bool), String> {
    let source = load(path)?;
    let total = source.lines().count();
    if let Some(name) = symbol {
        return Ok((
            bounded(symbol_text(path, shown, &source, name)?, "ask for lines"),
            true,
        ));
    }
    if let Some(r) = lines {
        let (from, to) = range(r)?;
        let part = slice(&source, Some(r), None, None, None)?;
        return Ok((
            bounded(
                format!("{shown} lines {from}-{} of {total}\n{part}", to.min(total)),
                "ask for fewer lines",
            ),
            true,
        ));
    }
    if full || estimate(&source) <= SMALL_FILE {
        return Ok((bounded(source, "ask for lines"), false));
    }
    match outline_text(path, shown, &source) {
        Ok(o) => Ok((
            bounded(
                format!("{o}\n[TokWisp: outline of {total} lines; ask for symbol, lines or full]"),
                "ask for lines",
            ),
            true,
        )),
        Err(_) => {
            let head = slice(&source, None, None, Some(100), None)?;
            Ok((
                bounded(
                    format!(
                        "{head}[TokWisp: first {} of {total} lines; ask for lines or full]",
                        total.min(100)
                    ),
                    "ask for lines",
                ),
                true,
            ))
        }
    }
}

fn relative<'a>(root: &Path, path: &'a Path) -> std::path::Display<'a> {
    path.strip_prefix(root).unwrap_or(path).display()
}

pub fn hits_text(root: &Path, hits: &[Hit]) -> String {
    let root = root.canonicalize().unwrap_or_else(|_| root.into());
    hits.iter()
        .map(|h| {
            let to = if h.end > h.line {
                format!("-{}", h.end)
            } else {
                String::new()
            };
            let symbol = h
                .symbol
                .as_deref()
                .map(|s| format!(" {s}"))
                .unwrap_or_default();
            format!(
                "{}:{}{to}{symbol}\n{}\n",
                relative(&root, &h.path),
                h.line,
                h.text.trim_end()
            )
        })
        .collect()
}

/// Definitions, and with `refs` the lines that use the symbol.
pub fn symbols_text(ctx: &Ctx, name: &str, refs: bool) -> Result<String, String> {
    let index = index(ctx)?;
    let root = ctx.root.canonicalize().unwrap_or_else(|_| ctx.root.clone());
    let mut out: String = index
        .definitions(name)?
        .iter()
        .map(|(p, s)| format!("{}:{}\n", relative(&root, p), line_at(s)))
        .collect();
    if out.is_empty() {
        out = format!("no definition of {name}\n");
    }
    if refs {
        let used = index.references(name, 50)?;
        out.push_str(&format!(
            "used in {} places{}\n",
            used.len(),
            if used.len() == 50 { " or more" } else { "" }
        ));
        for h in used {
            out.push_str(&format!(
                "{}:{} {}\n",
                relative(&root, &h.path),
                h.line,
                h.text.trim()
            ));
        }
    }
    Ok(bounded(out, "use a more specific name"))
}

/// Uncommitted changes, plus the names of new files. Secret files are left out, no repository-defined program runs.
pub fn git_diff(root: &Path, path: Option<&Path>) -> Result<String, String> {
    let git = |args: &[&str]| -> Result<String, String> {
        let mut c = Command::new("git");
        c.arg("-C")
            .arg(root)
            .args([
                "--no-pager",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.quotepath=false",
            ])
            .args(args);
        c.arg("--").arg(path.unwrap_or(Path::new(".")));
        // The names `secret` knows, as patterns.
        let endings = SECRET_ENDINGS.iter().map(|e| format!("*{e}"));
        let keys = SECRET_KEYS.iter().map(|k| format!("{k}*"));
        let names = SECRET_NAMES.iter().map(|n| n.to_string());
        for p in endings.chain(keys).chain(names).chain([".env.*".into()]) {
            c.arg(format!(":(exclude,glob,icase,top)**/{p}"));
        }
        c.env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_LITERAL_PATHSPECS", "0")
            .stdin(Stdio::null());
        let o = c.output().map_err(|e| format!("git: {e}"))?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).into_owned())
        } else {
            Err(clean(String::from_utf8_lossy(&o.stderr).trim()))
        }
    };
    const DIFF: [&str; 4] = ["diff", "--no-ext-diff", "--no-textconv", "--no-color"];
    let mut out = match git(&[&DIFF[..], &["HEAD"]].concat()) {
        Ok(d) => d,
        // Before the first commit there is no HEAD.
        Err(first) => git(&DIFF).map_err(|_| first)?,
    };
    let new = git(&["ls-files", "--others", "--exclude-standard"])?;
    let names: Vec<&str> = new.lines().collect();
    if !names.is_empty() {
        let more = names.len().saturating_sub(50);
        out.push_str("New files, not in git yet:\n");
        for n in names.iter().take(50) {
            out.push_str(&format!("{n}\n"));
        }
        if more > 0 {
            out.push_str(&format!("and {more} more\n"));
        }
    }
    if out.is_empty() {
        out.push_str("no uncommitted changes\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_names() {
        for s in [
            ".env",
            "a/.env.local",
            "prod.env",
            "k/server.pem",
            "id_rsa",
            ".git/config",
            "x/.ssh/config",
            ".npmrc",
            "Credentials",
        ] {
            assert!(secret(Path::new(s)), "{s}");
        }
        for s in [
            "src/env.rs",
            ".env.example",
            "id_rsa.pub",
            "keys.ts",
            "environment.md",
            ".gitignore",
        ] {
            assert!(!secret(Path::new(s)), "{s}");
        }
    }
}
