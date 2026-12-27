//! The engine commands. Each takes the arguments after its name and returns the exit code or a message for stderr.
pub mod code;
pub mod core;
pub mod wrap;

use self::core::*;
use serde_json::{json, Value};
use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use tokwisp_compress::{compress as shorten, Input};
use tokwisp_store::{Config, Reach};
use tokwisp_tokens::estimate;

type Done = Result<i32, String>;

fn out(text: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(text.as_bytes());
    if !text.is_empty() && !text.ends_with('\n') {
        let _ = o.write_all(b"\n");
    }
}

fn one<'a>(a: &'a Args, what: &str) -> Result<&'a str, String> {
    match a.rest.as_slice() {
        [x] => Ok(x),
        [] => Err(format!("{what} is missing")),
        _ => Err(format!("expected one {what}")),
    }
}

pub fn compress(args: &[String]) -> Done {
    let a = Args::parse(
        args,
        &["command", "exit-code", "mode", "query", "model"],
        &["json"],
    )?;
    let ctx = Ctx::here()?;
    let mut raw = Vec::new();
    std::io::stdin()
        .read_to_end(&mut raw)
        .map_err(|e| format!("stdin: {e}"))?;
    let text = match String::from_utf8(raw) {
        Ok(t) => t,
        Err(e) if !a.has("json") => {
            let _ = std::io::stdout().write_all(e.as_bytes());
            return Ok(0);
        }
        Err(_) => return Err("stdin is not UTF-8 text".into()),
    };
    let exit_code = a
        .get("exit-code")
        .map(|c| {
            c.parse()
                .map_err(|_| format!("--exit-code needs a number, not '{c}'"))
        })
        .transpose()?;
    let input = Input {
        text: &text,
        command: a.get("command"),
        exit_code,
        mode: ctx.mode(a.get("mode"))?,
        query: a.get("query"),
    };
    if a.has("json") {
        let o = shorten(&input);
        let (before, after) = (
            tokwisp_tokens::count(&text, a.get("model")),
            tokwisp_tokens::count(&o.text, a.get("model")),
        );
        let mut v = serde_json::to_value(&o).map_err(|e| e.to_string())?;
        v["original_tokens"] = before.tokens.into();
        v["optimized_tokens"] = after.tokens.into();
        v["method"] = json!(before.method);
        out(&v.to_string());
        return Ok(0);
    }
    if disabled() || !ctx.cfg.enabled {
        let _ = std::io::stdout().write_all(text.as_bytes());
        return Ok(0);
    }
    match shrink(&ctx, &input, ctx.cfg.min_tokens) {
        Some(s) => {
            out(&s.text);
            let tool = a.get("command").map_or("compress".into(), |c| {
                label(&c.split_whitespace().map(Into::into).collect::<Vec<_>>())
            });
            let e = filled(
                event(&ctx, &cli_caller(), "run", tool, Some(Reach::Printed)),
                &s,
                s.original,
            );
            if let Ok(store) = ctx.store() {
                let _ = store.add_event(&e);
            }
        }
        None => {
            let _ = std::io::stdout().write_all(text.as_bytes());
        }
    }
    Ok(0)
}

pub fn expand(args: &[String]) -> Done {
    let a = Args::parse(args, &["lines", "grep", "head", "tail"], &["json"])?;
    let r = one(&a, "reference")?;
    let ctx = Ctx::here()?;
    let full = ctx
        .store()?
        .get(&ctx.project, r)?
        .ok_or_else(|| format!("{}: unknown, expired, or from another project", clean(r)))?;
    let whole = ["lines", "grep", "head", "tail"].iter().all(|f| !a.has(f));
    let part = if whole {
        full
    } else {
        slice(
            &full,
            a.get("lines"),
            a.get("grep"),
            a.number("head")?,
            a.number("tail")?,
        )?
    };
    record_expansion(&ctx, r, estimate(&part));
    if a.has("json") {
        out(&json!({"reference": r, "text": part}).to_string());
    } else if std::io::stdout().is_terminal() {
        out(&clean(&part));
    } else {
        // An agent or a file gets the exact bytes.
        let _ = std::io::stdout().write_all(part.as_bytes());
    }
    Ok(i32::from(!whole && part.is_empty()))
}

pub fn outline(args: &[String]) -> Done {
    let a = Args::parse(args, &[], &["json"])?;
    let shown = one(&a, "file")?;
    let path = Path::new(shown);
    let source = code::load(path)?;
    if a.has("json") {
        out(
            &serde_json::to_string(&tokwisp_context::outline(path, &source))
                .map_err(|e| e.to_string())?,
        );
    } else {
        out(&code::outline_text(path, shown, &source)?);
    }
    Ok(0)
}

pub fn symbol(args: &[String]) -> Done {
    let a = Args::parse(args, &[], &["json"])?;
    let [shown, name] = a.rest.as_slice() else {
        return Err("usage: tokwisp symbol <file> <name>".into());
    };
    let path = Path::new(shown);
    let source = code::load(path)?;
    if a.has("json") {
        let found: Vec<Value> = tokwisp_context::extract(path, &source, name)
            .iter()
            .map(|(s, text)| json!({"symbol": s, "text": text}))
            .collect();
        out(&Value::from(found).to_string());
    } else {
        out(&code::symbol_text(path, shown, &source, name)?);
    }
    Ok(0)
}

pub fn search(args: &[String]) -> Done {
    let a = Args::parse(args, &["limit"], &["json"])?;
    if a.rest.is_empty() {
        return Err("usage: tokwisp search <query> [--limit n]".into());
    }
    let ctx = Ctx::here()?;
    let hits = code::index(&ctx)?.search(
        &a.rest.join(" "),
        a.number("limit")?.unwrap_or(10).clamp(1, 200),
    )?;
    if a.has("json") {
        out(&serde_json::to_string(&hits).map_err(|e| e.to_string())?);
    } else if hits.is_empty() {
        out("nothing found");
    } else {
        out(&clean(&code::hits_text(&ctx.root, &hits)));
    }
    Ok(i32::from(hits.is_empty()))
}

pub fn map(args: &[String]) -> Done {
    let a = Args::parse(args, &["budget"], &["json"])?;
    let text = code::index(&Ctx::here()?)?.map(a.number("budget")?.unwrap_or(2000))?;
    out(&if a.has("json") {
        json!({"text": text}).to_string()
    } else {
        clean(&text)
    });
    Ok(0)
}

pub fn context(args: &[String]) -> Done {
    let a = Args::parse(args, &["budget"], &["json"])?;
    if a.rest.is_empty() {
        return Err("usage: tokwisp context <task> [--budget n]".into());
    }
    let text = code::index(&Ctx::here()?)?
        .context(&a.rest.join(" "), a.number("budget")?.unwrap_or(4000))?;
    out(&if a.has("json") {
        json!({"text": text}).to_string()
    } else {
        clean(&text)
    });
    Ok(0)
}

pub fn refs(args: &[String]) -> Done {
    let a = Args::parse(args, &["limit"], &["json"])?;
    let name = one(&a, "name")?;
    let ctx = Ctx::here()?;
    if a.has("json") {
        let hits = code::index(&ctx)?.references(name, a.number("limit")?.unwrap_or(200))?;
        out(&serde_json::to_string(&hits).map_err(|e| e.to_string())?);
    } else {
        out(&clean(&code::symbols_text(&ctx, name, true)?));
    }
    Ok(0)
}

pub fn mode(args: &[String]) -> Done {
    let a = Args::parse(args, &[], &[])?;
    if a.rest.is_empty() {
        out(&Ctx::here()?.cfg.mode);
        return Ok(0);
    }
    set("mode", one(&a, "mode")?)
}

pub fn config(args: &[String]) -> Done {
    let a = Args::parse(args, &[], &["json"])?;
    let words: Vec<&str> = a.rest.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["get"] => {
            let v = serde_json::to_string_pretty(&Ctx::here()?.cfg).map_err(|e| e.to_string())?;
            out(&v);
        }
        ["path"] => out(&tokwisp_store::home().display().to_string()),
        ["get", key] => {
            let v = serde_json::to_value(&Ctx::here()?.cfg).map_err(|e| e.to_string())?;
            let found = v
                .pointer(&pointer(key))
                .ok_or_else(|| format!("no setting {key}"))?;
            out(&found
                .as_str()
                .filter(|_| !a.has("json"))
                .map_or_else(|| found.to_string(), Into::into));
        }
        ["set", key, value] => return set(key, value),
        _ => return Err("usage: tokwisp config [get [key] | set key value | path]".into()),
    }
    Ok(0)
}

fn pointer(key: &str) -> String {
    format!("/{}", key.replace('.', "/"))
}

/// Changes the user's own config; a project file is edited by hand.
fn set(key: &str, value: &str) -> Done {
    let mut v = serde_json::to_value(Config::load(None)?).map_err(|e| e.to_string())?;
    let slot = v
        .pointer_mut(&pointer(key))
        .filter(|s| !s.is_object())
        .ok_or_else(|| format!("no setting {key}"))?;
    let choices: &[&str] = match key {
        "mode" => &["safe", "balanced", "aggressive", "extreme", "auto"],
        "wrap" => &["never", "auto", "always"],
        "statusline.style" => &["minimal", "compact", "detailed"],
        "statusline.theme" => &["wisp", "mono", "none"],
        "version" => return Err("version is not a setting".into()),
        _ => &[],
    };
    if !choices.is_empty() && !choices.contains(&value) {
        return Err(format!("{key} must be one of {}", choices.join(", ")));
    }
    // Paths and commands that may be absent.
    let optional = ["pricing_override", "statusline.chain"].contains(&key);
    *slot = if optional && ["", "null"].contains(&value) {
        Value::Null
    } else if slot.is_string() {
        value.into()
    } else {
        serde_json::from_str(value).unwrap_or_else(|_| value.into())
    };
    let new: Config = serde_json::from_value(v).map_err(|e| format!("{key}: {e}"))?;
    if new.mode == "extreme" && !new.extreme_opt_in {
        return Err("extreme leaves out much more and is off by default; allow it first with: tokwisp config set extreme_opt_in true".into());
    }
    new.save()?;
    out(&format!(
        "{key} = {}",
        if value.is_empty() { "null" } else { value }
    ));
    if key == "wrap" && value != "never" {
        eprintln!("Careful: a hook cannot see deny rules given on the agent's command line (--disallowedTools) or by a server. A rewritten command slips past them.");
    }
    Ok(0)
}

pub fn reset(args: &[String]) -> Done {
    Args::parse(args, &[], &[])?;
    let mut new = Config::default();
    // This is the user's own status line from before `init`, not a setting of ours: losing it would break uninstall.
    // A broken config must not stop a reset.
    new.statusline.chain = Config::load(None).ok().and_then(|c| c.statusline.chain);
    new.save()?;
    out("Settings are back to their defaults.");
    Ok(0)
}

pub fn cache(args: &[String]) -> Done {
    let a = Args::parse(args, &[], &["project"])?;
    if a.rest != ["clear"] {
        return Err("usage: tokwisp cache clear [--project]".into());
    }
    let ctx = Ctx::here()?;
    let project = a.has("project").then_some(ctx.project.as_str());
    let n = ctx.store()?.clear_cache(project)?;
    clear_index(project)?;
    out(&format!(
        "Deleted {n} stored originals and the search index{}.",
        if project.is_some() {
            " of this project"
        } else {
            ""
        }
    ));
    Ok(0)
}

/// Deletes the code index of one project, or of all.
pub fn clear_index(project: Option<&str>) -> Result<(), String> {
    let gone = |p: &Path| match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", p.display())),
        _ => Ok(()),
    };
    let dir = tokwisp_store::home().join("index");
    for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        // "<id>.db" and its "-wal" and "-shm" companions.
        if project.is_none_or(|p| name.strip_prefix(p).is_some_and(|r| r.starts_with(".db"))) {
            gone(&f.path())?;
        }
    }
    Ok(())
}

pub fn memory(args: &[String]) -> Done {
    let a = Args::parse(args, &[], &["json"])?;
    let ctx = Ctx::here()?;
    let words: Vec<&str> = a.rest.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] | ["list"] if a.has("json") => {
            let notes = ctx.store()?.recall(&ctx.project, None, 1000)?;
            out(&serde_json::to_string(&notes).map_err(|e| e.to_string())?);
        }
        [] | ["list"] => out(&crate::mcp::memory(&ctx, "list", None, None, None)?),
        ["add", kind, text @ ..] if !text.is_empty() => out(&crate::mcp::memory(&ctx, "add", Some(kind), Some(&text.join(" ")), None)?),
        ["forget", id] => {
            let id = id.parse().map_err(|_| format!("{id} is not a note number"))?;
            out(&crate::mcp::memory(&ctx, "forget", None, None, Some(id))?);
        }
        ["clear"] => out(&format!("Deleted {} notes of this project.", ctx.store()?.forget(&ctx.project, None)?)),
        _ => return Err("usage: tokwisp memory [list | add <kind> <text> | forget <id> | clear]\nkinds: decision, task, location, preference, constraint, state, error".into()),
    }
    Ok(0)
}
