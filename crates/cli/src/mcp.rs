//! Stdio MCP server: JSON-RPC, one message per line. Speaks 2026-07-28 (stateless) and the older `initialize` revisions.
use crate::cmd::code;
use crate::cmd::core::*;
use crate::hook::canonical_agent;
use crate::run::would_have_received;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokwisp_compress::Input;
use tokwisp_store::{Filter, Reach};
use tokwisp_tokens::estimate;

const MODERN: &str = "2026-07-28";
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const MAX_LINE: u64 = 16 << 20;
const INSTRUCTIONS: &str = "Read code by outline, symbol or line range instead of whole files, search the project by name or meaning, and expand shortened output (tw_…) with tw_expand.";

/// Every word here is paid for in each session that loads it: a test keeps the total under 700 tokens.
pub fn tools() -> Value {
    let s = || json!({"type": "string"});
    let i = || json!({"type": "integer"});
    let b = || json!({"type": "boolean"});
    let tool = |name: &str, about: &str, required: &[&str], fields: Value| {
        let mut schema = json!({"type": "object", "properties": fields});
        if !required.is_empty() {
            schema["required"] = json!(required);
        }
        json!({"name": name, "description": about, "inputSchema": schema,
               "annotations": {"readOnlyHint": name != "tw_memory", "destructiveHint": false, "openWorldHint": false}})
    };
    json!([
        tool("tw_read", "Read a file: one symbol, lines \"10-40\", or full. A large file alone gives its outline.", &["path"],
            json!({"path": s(), "symbol": s(), "lines": s(), "full": b()})),
        tool("tw_outline", "Signatures and line ranges in a source file.", &["path"], json!({"path": s()})),
        tool("tw_symbols", "Where a symbol is defined, and used with refs.", &["name"], json!({"name": s(), "refs": b()})),
        tool("tw_search", "Search project code by identifier or words.", &["query"], json!({"query": s(), "limit": i()})),
        tool("tw_context", "Most relevant code for a task, within a token budget.", &["task"], json!({"task": s(), "budget": i()})),
        tool("tw_project_map", "Key files and symbols of the project.", &[], json!({"budget": i()})),
        tool("tw_diff", "Uncommitted git changes.", &[], json!({"path": s()})),
        tool("tw_expand", "Full text behind a tw_ reference, or a part.", &["ref"], json!({"ref": s(), "lines": s(), "grep": s()})),
        tool("tw_memory", "Project notes kept between sessions.", &["op"],
            json!({"op": {"enum": ["list", "add", "forget"]},
                   "kind": {"enum": ["decision", "task", "location", "preference", "constraint", "state", "error"]},
                   "text": s(), "id": i()})),
        tool("tw_stats", "Tokens saved in this project.", &[], json!({})),
    ])
}

struct Server {
    root: PathBuf,
    session: String,
    agent: Mutex<String>,
    /// Ids of running calls the client no longer wants.
    cancelled: Mutex<HashSet<String>>,
    /// The index is one database that opening refreshes: one call at a time.
    index: Mutex<()>,
}

pub fn mcp(_: &[String]) -> i32 {
    let cwd = std::env::var_os("CLAUDE_PROJECT_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| std::env::current_dir().ok());
    let Some(cwd) = cwd else {
        eprintln!("tokwisp mcp: no current directory");
        return 1;
    };
    let server = Arc::new(Server {
        root: tokwisp_store::project_root(&cwd),
        session: format!("mcp-{}-{}", now_ms(), std::process::id()),
        agent: Mutex::new("mcp".into()),
        cancelled: Mutex::default(),
        index: Mutex::default(),
    });
    let mut calls: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut stdin = std::io::stdin().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        match (&mut stdin).take(MAX_LINE).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(n) if n as u64 == MAX_LINE && !line.ends_with(b"\n") => {
                send(&failure(None, -32600, "message too long"));
                if stdin.skip_until(b'\n').is_err() {
                    break;
                }
                continue;
            }
            Ok(_) => {}
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_slice(&line) {
            Ok(v) => v,
            Err(_) => {
                send(&failure(None, -32700, "not JSON"));
                continue;
            }
        };
        let id = message
            .get("id")
            .filter(|i| i.is_string() || i.is_i64() || i.is_u64())
            .cloned();
        let Some(method) = message["method"]
            .as_str()
            .filter(|_| message["jsonrpc"] == "2.0")
        else {
            // A stray response needs no answer.
            if message.get("result").is_none() && message.get("error").is_none() {
                send(&failure(id, -32600, "not a JSON-RPC request"));
            }
            continue;
        };
        let Some(id) = id else {
            if message.get("id").is_some() {
                send(&failure(None, -32600, "id must be a string or an integer"));
            } else if method == "notifications/cancelled" {
                lock(&server.cancelled).insert(message["params"]["requestId"].to_string());
            }
            continue;
        };
        if method == "tools/call" {
            // Calls run side by side; answers may come back in any order.
            calls.retain(|c| !c.is_finished());
            let (server, method, message) = (server.clone(), method.to_string(), message.clone());
            calls.push(std::thread::spawn(move || {
                let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    server.answer(id.clone(), &method, &message)
                }))
                .unwrap_or_else(|_| failure(Some(id.clone()), -32603, "internal error"));
                if !lock(&server.cancelled).remove(&id.to_string()) {
                    send(&answer);
                }
            }));
        } else {
            send(&server.answer(id, method, &message));
        }
    }
    // End of input means "stop"; calls that are nearly done may still answer.
    let limit = Instant::now() + Duration::from_secs(5);
    while calls.iter().any(|c| !c.is_finished()) && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(5));
    }
    0
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn send(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(format!("{v}\n").as_bytes());
    let _ = out.flush();
}

fn failure(id: Option<Value>, code: i32, message: &str) -> Value {
    let mut v = json!({"jsonrpc": "2.0"});
    if let Some(id) = id {
        v["id"] = id;
    }
    v["error"] = json!({"code": code, "message": message});
    v
}

fn server_info() -> Value {
    json!({"name": "tokwisp", "version": env!("CARGO_PKG_VERSION")})
}

impl Server {
    fn answer(&self, id: Value, method: &str, message: &Value) -> Value {
        let params = &message["params"];
        let meta = &params["_meta"];
        // Codex sends other _meta keys in the old protocol, so only this key marks the new one.
        let modern = !meta[VERSION_KEY].is_null() || method == "server/discover";
        if modern {
            let (Some(version), true) = (
                meta[VERSION_KEY].as_str(),
                meta["io.modelcontextprotocol/clientCapabilities"].is_object(),
            ) else {
                return failure(
                    Some(id),
                    -32602,
                    "params._meta needs protocolVersion and clientCapabilities",
                );
            };
            if version != MODERN {
                let mut f = failure(Some(id), -32022, "Unsupported protocol version");
                f["error"]["data"] = json!({"supported": supported(), "requested": version});
                return f;
            }
            if let Some(name) = meta["io.modelcontextprotocol/clientInfo"]["name"].as_str() {
                self.client(name);
            }
        }
        let mut result = match method {
            "initialize" if !modern => {
                if let Some(name) = params["clientInfo"]["name"].as_str() {
                    self.client(name);
                }
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                let version = if LEGACY.contains(&asked) {
                    asked
                } else {
                    LEGACY[0]
                };
                json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": server_info(), "instructions": INSTRUCTIONS})
            }
            "ping" if !modern => json!({}),
            "server/discover" => {
                json!({"supportedVersions": supported(), "capabilities": {"tools": {}}, "instructions": INSTRUCTIONS})
            }
            "tools/list" => {
                if !params["cursor"].is_null() {
                    return failure(Some(id), -32602, "unknown cursor");
                }
                self.count_schemas();
                json!({"tools": tools()})
            }
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return failure(Some(id), -32602, "name is missing");
                };
                let empty = Map::new();
                let arguments = match &params["arguments"] {
                    Value::Null => &empty,
                    Value::Object(o) => o,
                    _ => return failure(Some(id), -32602, "arguments must be an object"),
                };
                let (text, is_error) = match self.call(name, arguments) {
                    None => return failure(Some(id), -32602, &format!("unknown tool {name}")),
                    Some(Ok(t)) => (t, false),
                    Some(Err(e)) => (e, true),
                };
                json!({"content": [{"type": "text", "text": text}], "isError": is_error})
            }
            _ => return failure(Some(id), -32601, &format!("Method not found: {method}")),
        };
        if modern {
            result["resultType"] = "complete".into();
            result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": server_info()});
            if method != "tools/call" {
                result["ttlMs"] = 3_600_000.into();
                result["cacheScope"] = "public".into();
            }
        }
        json!({"jsonrpc": "2.0", "id": id, "result": result})
    }

    fn client(&self, name: &str) {
        let known = canonical_agent(name);
        *lock(&self.agent) = match known {
            "" if name.contains("codex") => "codex".into(),
            "" if name.contains("claude") => "claude-code".into(),
            "" => clean(name)
                .chars()
                .filter(|c| !c.is_whitespace())
                .take(32)
                .collect(),
            k => k.into(),
        };
    }

    fn who(&self) -> Caller {
        Caller {
            agent: lock(&self.agent).clone(),
            session: self.session.clone(),
            model: None,
        }
    }

    fn count_schemas(&self) {
        let Ok(ctx) = Ctx::at(&self.root) else { return };
        let mut e = event(&ctx, &self.who(), "mcp", "tools/list".into(), None);
        e.kind = "schemas".into();
        e.overhead_tokens =
            (estimate(&visible(&tools()).to_string()) + estimate(INSTRUCTIONS)) as i64;
        if let Ok(store) = ctx.store() {
            let _ = store.add_event(&e);
        }
    }

    /// None for an unknown tool. A wrong argument is an ordinary answer, so the model can correct itself.
    fn call(&self, name: &str, a: &Map<String, Value>) -> Option<Result<String, String>> {
        let known = tools();
        let schema = &known.as_array()?.iter().find(|t| t["name"] == name)?["inputSchema"];
        let started = Instant::now();
        Some(check(schema, a).and_then(|()| {
            let ctx = Ctx::at(&self.root)?;
            let (text, mut e) = self.tool(&ctx, name, a)?;
            if let Some(e) = &mut e {
                e.latency_us = started.elapsed().as_micros() as i64;
                if let Ok(store) = ctx.store() {
                    let _ = store.add_event(e);
                }
            }
            Ok(text)
        }))
    }

    fn tool(
        &self,
        ctx: &Ctx,
        name: &str,
        a: &Map<String, Value>,
    ) -> Result<(String, Option<tokwisp_store::Event>), String> {
        let s = |k: &str| a.get(k).and_then(Value::as_str);
        let n = |k: &str, default: usize, max: usize| {
            a.get(k)
                .and_then(Value::as_u64)
                .map_or(default, |v| (v as usize).clamp(1, max))
        };
        let flag = |k: &str| a.get(k).and_then(Value::as_bool).unwrap_or(false);
        let need = |k: &str| {
            s(k).filter(|v| !v.trim().is_empty())
                .ok_or_else(|| format!("{k} is empty"))
        };
        // What the agent would have read instead is unknown: the event says that the tool was used and claims nothing.
        let plain = |kind: &str| {
            let mut e = event(ctx, &self.who(), "mcp", name.into(), None);
            e.kind = kind.into();
            e
        };
        let text = match name {
            "tw_read" => {
                let asked = need("path")?;
                let path = code::inside(&ctx.root, asked)?;
                let (text, part) = code::read(&path, asked, s("symbol"), s("lines"), flag("full"))?;
                let e = plain(if part { "counterfactual" } else { "answer" });
                return Ok((text, Some(e)));
            }
            "tw_outline" => {
                let asked = need("path")?;
                let path = code::inside(&ctx.root, asked)?;
                let text = code::bounded(
                    code::outline_text(&path, asked, &code::load(&path)?)?,
                    "read by symbol",
                );
                let e = plain("counterfactual");
                return Ok((text, Some(e)));
            }
            "tw_symbols" => {
                let _one = lock(&self.index);
                code::symbols_text(ctx, need("name")?, flag("refs"))?
            }
            "tw_search" => {
                let _one = lock(&self.index);
                let found = code::index(ctx)?.search(need("query")?, n("limit", 10, 50))?;
                if found.is_empty() {
                    "nothing found".into()
                } else {
                    code::bounded(code::hits_text(&ctx.root, &found), "lower the limit")
                }
            }
            "tw_context" => {
                let _one = lock(&self.index);
                code::bounded(
                    code::index(ctx)?
                        .context(need("task")?, n("budget", 2000, code::MAX_ANSWER))?,
                    "lower the budget",
                )
            }
            "tw_project_map" => {
                let _one = lock(&self.index);
                code::bounded(
                    code::index(ctx)?.map(n("budget", 1000, code::MAX_ANSWER))?,
                    "lower the budget",
                )
            }
            "tw_diff" => {
                let path = s("path").map(|p| code::inside(&ctx.root, p)).transpose()?;
                let diff = code::git_diff(&ctx.root, path.as_deref())?;
                let input = Input {
                    text: &diff,
                    command: Some("git diff"),
                    exit_code: Some(0),
                    mode: ctx.mode(None)?,
                    query: None,
                };
                if let Some(mut s) = shrink(ctx, &input, ctx.cfg.min_tokens) {
                    // The marker line stays last, whatever is cut before it.
                    let mark = s.text[s.output.text.len()..].trim_start();
                    let body = code::bounded(s.output.text.clone(), "ask for one path");
                    s.optimized = estimate(&body);
                    let text = format!("{}\n{mark}", body.trim_end_matches('\n'));
                    let who = self.who();
                    let original = would_have_received(&who.agent, &diff, s.original, 0);
                    let e = filled(
                        event(ctx, &who, "mcp", name.into(), Some(Reach::Model)),
                        &s,
                        original,
                    );
                    return Ok((text, Some(e)));
                }
                let text = code::bounded(diff.clone(), "ask for one path");
                if text.len() < diff.len() {
                    let r = ctx.store()?.put(&ctx.project, &diff, &ctx.cfg)?;
                    let total = diff.lines().count();
                    let left = (total + 1).saturating_sub(text.lines().count());
                    format!("{text}\n{}", marker(left, total, &r))
                } else {
                    text
                }
            }
            "tw_expand" => {
                let r = need("ref")?;
                let full = ctx
                    .store()?
                    .get(&ctx.project, r)?
                    .ok_or_else(|| format!("{r}: unknown or expired"))?;
                let text = code::bounded(
                    slice(&full, s("lines"), s("grep"), None, None)?,
                    "ask for lines or grep",
                );
                record_expansion(ctx, r, estimate(&text));
                return Ok((
                    if text.is_empty() {
                        "no such lines".into()
                    } else {
                        text
                    },
                    None,
                ));
            }
            "tw_memory" => memory(
                ctx,
                need("op")?,
                s("kind"),
                s("text"),
                a.get("id").and_then(Value::as_i64),
            )?,
            _ => summary(ctx)?,
        };
        let e = plain("answer");
        Ok((text, Some(e)))
    }
}

pub fn memory(
    ctx: &Ctx,
    op: &str,
    kind: Option<&str>,
    text: Option<&str>,
    id: Option<i64>,
) -> Result<String, String> {
    let store = ctx.store()?;
    match op {
        "add" => {
            let text = text
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or("text is empty")?;
            if text.chars().count() > 1000 {
                return Err("a note has at most 1000 characters".into());
            }
            let id = store.remember(&ctx.project, kind.unwrap_or("decision"), text, &ctx.cfg)?;
            Ok(format!("saved as {id}"))
        }
        "forget" => {
            let id = id.ok_or("id is missing")?;
            Ok(if store.forget(&ctx.project, Some(id))? > 0 {
                format!("forgot {id}")
            } else {
                format!("no note {id}")
            })
        }
        _ => {
            let notes = store.recall(&ctx.project, text, 20)?;
            if notes.is_empty() {
                return Ok("no notes".into());
            }
            Ok(notes
                .iter()
                .map(|m| format!("{} {}: {}\n", m.id, clean(&m.kind), clean(&m.text)))
                .collect())
        }
    }
}

fn summary(ctx: &Ctx) -> Result<String, String> {
    let f = Filter {
        project: Some(ctx.project.clone()),
        ..Filter::default()
    };
    let o = ctx.store()?.overview(&f, &pricing(&ctx.cfg)?)?;
    let t = &o["totals"];
    Ok(format!(
        "This project: {} tokens saved net of overhead ({:.1}%) in {} results; {} tokens before, {} after, {} overhead. Token counts are estimates.",
        t["net"], t["percent"].as_f64().unwrap_or(0.0), t["events"], t["original"], t["optimized"], t["overhead"]
    ))
}

fn check(schema: &Value, a: &Map<String, Value>) -> Result<(), String> {
    let fields = schema["properties"].as_object().ok_or("no schema")?;
    for r in schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if a.get(r).is_none_or(Value::is_null) {
            return Err(format!("{r} is missing"));
        }
    }
    for (k, v) in a.iter().filter(|(_, v)| !v.is_null()) {
        let Some(f) = fields.get(k) else {
            return Err(format!(
                "unknown argument {k}; use {}",
                fields.keys().cloned().collect::<Vec<_>>().join(", ")
            ));
        };
        if let Some(choices) = f["enum"].as_array() {
            if !choices.contains(v) {
                return Err(format!(
                    "{k} must be one of {}",
                    choices
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            continue;
        }
        let fits = match f["type"].as_str() {
            Some("string") => v.is_string(),
            Some("integer") => v.is_i64() || v.is_u64(),
            Some("boolean") => v.is_boolean(),
            _ => true,
        };
        if !fits {
            return Err(format!(
                "{k} must be a {}",
                f["type"].as_str().unwrap_or("value")
            ));
        }
    }
    Ok(())
}

fn supported() -> Vec<&'static str> {
    std::iter::once(MODERN)
        .chain(LEGACY.iter().copied())
        .collect()
}

/// What a model gets to see of the tools: annotations are for the client.
fn visible(tools: &Value) -> Value {
    let mut t = tools.clone();
    for t in t
        .as_array_mut()
        .into_iter()
        .flatten()
        .filter_map(Value::as_object_mut)
    {
        t.remove("annotations");
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemas_stay_under_700_tokens() {
        let t = tools();
        assert_eq!(t.as_array().unwrap().len(), 10);
        let count = tokwisp_tokens::count(&visible(&t).to_string(), Some("gpt-5"));
        println!("schemas: {} tokens", count.tokens);
        assert_eq!(count.method, tokwisp_tokens::Method::Exact);
        assert!(count.tokens < 700, "{}", count.tokens);
    }

    #[test]
    fn arguments_are_checked() {
        let t = tools();
        let schema = |n: &str| {
            t.as_array()
                .unwrap()
                .iter()
                .find(|t| t["name"] == n)
                .unwrap()["inputSchema"]
                .clone()
        };
        let ok = |n: &str, a: Value| check(&schema(n), a.as_object().unwrap());
        assert!(ok("tw_read", json!({"path": "a", "full": true, "lines": null})).is_ok());
        assert!(ok("tw_read", json!({})).unwrap_err().contains("path"));
        assert!(ok("tw_read", json!({"path": 3})).is_err());
        assert!(ok("tw_read", json!({"path": "a", "file": "b"}))
            .unwrap_err()
            .contains("unknown argument"));
        assert!(ok("tw_memory", json!({"op": "drop"}))
            .unwrap_err()
            .contains("list, add, forget"));
    }
}
