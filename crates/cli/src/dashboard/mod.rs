//! Local dashboard server. API: docs/CONTRACTS.md. Only this computer can reach it, and only with the token of this start.
mod http;

use http::{Reply, Request};
use serde_json::{json, Value};
use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use subtle::ConstantTimeEq;
use tokwisp_store::{Config, Event, Filter, Pricing, Store};

mod assets {
    include!(concat!(env!("OUT_DIR"), "/assets.rs"));
}

const MAX_CONNECTIONS: usize = 32;
const NOT_BUILT: &str = "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>TokWisp</title><h1>TokWisp</h1><p>The dashboard assets were not built into this program. Build them with <code>npm ci &amp;&amp; npm run build</code> in <code>apps/dashboard</code>, then build tokwisp again. Until then <code>tokwisp stats</code> shows the same numbers.</p></html>";
const USAGE: &str = "usage: tokwisp dashboard [--port n] [--no-open] [--demo]";

struct Server {
    port: u16,
    token: String,
    demo: Option<Demo>,
}

/// A temporary database and settings that live only as long as the server.
struct Demo {
    db: PathBuf,
    config: Mutex<Config>,
}

pub fn dashboard(args: &[String]) -> i32 {
    let (mut port, mut open, mut demo) = (None, true, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return 0;
            }
            "--no-open" => open = false,
            "--demo" => demo = true,
            _ => {
                let value = if a == "--port" {
                    it.next().map(String::as_str)
                } else {
                    a.strip_prefix("--port=")
                };
                port = value.and_then(|v| v.parse::<u16>().ok());
                if port.is_none() {
                    eprintln!("{USAGE}");
                    return 2;
                }
            }
        }
    }
    match serve(port, open, demo) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tokwisp: {e}");
            1
        }
    }
}

fn serve(port: Option<u16>, open: bool, demo: bool) -> Result<(), String> {
    let temp = if demo {
        Some(tempfile::tempdir().map_err(|e| e.to_string())?)
    } else {
        None
    };
    let config = if demo {
        Config::default()
    } else {
        Config::load(None)?
    };
    // Said once here: a page has no place for it.
    crate::cmd::core::pricing(&config)?;
    let wanted = port.unwrap_or(config.dashboard_port);
    let demo = match &temp {
        Some(dir) => {
            let db = dir.path().join("demo.db");
            Store::open_at(&db)?.seed_demo()?;
            Some(Demo {
                db,
                config: Mutex::new(config),
            })
        }
        None => {
            Store::open()?;
            None
        }
    };
    let bind = |p: u16| TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, p)));
    let listener = bind(wanted)
        .or_else(|_| bind(0))
        .map_err(|e| format!("cannot listen on 127.0.0.1: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(|e| format!("no random numbers: {e}"))?;
    let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    let url = format!("http://127.0.0.1:{port}/#t={token}");
    let mut note = String::new();
    if port != wanted && wanted != 0 {
        note = format!("Port {wanted} is in use, so another one was chosen.\n");
    }
    let kind = if demo.is_some() { " (demo data)" } else { "" };
    note += &format!(
        "TokWisp dashboard{kind}: {url}\nThe link is private to this computer. Stop with Ctrl-C.\n"
    );
    // Unlike println!, this does not end the server when the reader of a pipe is gone.
    let mut out = std::io::stdout();
    let _ = out.write_all(note.as_bytes()).and_then(|()| out.flush());

    let temp = Mutex::new(temp);
    ctrlc::set_handler(move || {
        if let Ok(mut t) = temp.lock() {
            t.take(); // removes the demo files
        }
        std::process::exit(0);
    })
    .map_err(|e| e.to_string())?;
    if open {
        open_browser(&url);
    }

    let server = Server { port, token, demo };
    let active = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for stream in listener.incoming().flatten() {
            if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                active.fetch_sub(1, Ordering::SeqCst);
                continue; // dropping it closes the connection
            }
            let (server, active) = (&server, &active);
            scope.spawn(move || {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    server.connection(stream)
                }));
                active.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    Ok(())
}

fn open_browser(url: &str) {
    let mut c = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("xdg-open")
    };
    let started = c
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match started {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(_) => {
            let _ = std::io::stdout()
                .write_all(b"No browser could be started; open the link yourself.\n");
        }
    }
}

type Answer = Result<Reply, Reply>;

fn error(status: u16, message: &str) -> Reply {
    Reply {
        status,
        kind: "text/plain; charset=utf-8",
        body: message.as_bytes().to_vec(),
        download: None,
    }
}

fn failed(e: String) -> Reply {
    error(500, &e)
}

fn ok(v: &Value) -> Reply {
    Reply {
        status: 200,
        kind: "application/json",
        body: v.to_string().into_bytes(),
        download: None,
    }
}

impl Server {
    fn connection(&self, stream: TcpStream) {
        let reply = match http::read(&stream) {
            Ok(r) => self.answer(&r).unwrap_or_else(|e| e),
            Err(e) => match e {
                0 => return, // closed or timed out
                status => error(status, "bad request"),
            },
        };
        http::write(&stream, &reply);
    }

    fn answer(&self, r: &Request) -> Answer {
        // A web page that points its own domain at 127.0.0.1 still sends its own name here.
        let hosts = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        if !hosts.contains(&r.host.to_ascii_lowercase()) {
            return Err(error(403, "this address is not allowed"));
        }
        let Some(name) = r.path.strip_prefix("/api/") else {
            return if r.method == "GET" {
                Ok(asset(&r.path))
            } else {
                Err(error(405, "method not allowed"))
            };
        };
        let sent = r.token.as_deref().unwrap_or("");
        if !bool::from(sent.as_bytes().ct_eq(self.token.as_bytes())) {
            return Err(error(401, "missing or wrong token"));
        }
        self.api(r, name)
    }

    fn store(&self) -> Result<Store, Reply> {
        match &self.demo {
            Some(d) => Store::open_at(&d.db),
            None => Store::open(),
        }
        .map_err(failed)
    }

    fn config(&self) -> Result<Config, Reply> {
        match &self.demo {
            Some(d) => Ok(d.config.lock().unwrap_or_else(|e| e.into_inner()).clone()),
            None => Config::load(None).map_err(failed),
        }
    }

    fn api(&self, r: &Request, name: &str) -> Answer {
        let query = |key: &str| {
            form_urlencoded::parse(r.query.as_bytes())
                .find(|(k, v)| k == key && !v.is_empty())
                .map(|(_, v)| v.into_owned())
        };
        let number = |key: &str| match query(key) {
            None => Ok(None),
            Some(v) => v
                .parse::<i64>()
                .map(Some)
                .map_err(|_| error(400, &format!("{key} must be a number"))),
        };
        let filter = || -> Result<Filter, Reply> {
            Ok(Filter {
                from: number("from")?,
                to: number("to")?,
                project: query("project"),
                model: query("model"),
                agent: query("agent"),
                session: query("session"),
            })
        };
        let pricing = || {
            Pricing::load_or_bundled(&self.config()?)
                .map(|(p, _)| p)
                .map_err(failed)
        };
        match (r.method.as_str(), name) {
            ("GET", "overview") => {
                let mut v = self
                    .store()?
                    .overview(&filter()?, &pricing()?)
                    .map_err(failed)?;
                v["demo"] = json!(self.demo.is_some());
                Ok(ok(&v))
            }
            ("GET", "sessions") => Ok(ok(&self
                .store()?
                .sessions(&filter()?, &pricing()?)
                .map_err(failed)?)),
            ("GET", "session") => {
                let id = query("id").ok_or_else(|| error(400, "id is missing"))?;
                let v = self.store()?.session(&id, &pricing()?).map_err(failed)?;
                if v.is_null() {
                    return Err(error(404, "no such session"));
                }
                Ok(ok(&v))
            }
            ("GET", "events") => {
                let limit = number("limit")?.unwrap_or(200).clamp(1, 1000) as usize;
                Ok(ok(&json!(self
                    .store()?
                    .events(&filter()?, limit)
                    .map_err(failed)?)))
            }
            ("GET", "benchmarks") => {
                let list: Vec<Value> = assets::BENCHMARKS
                    .iter()
                    .filter(|(name, _)| name.ends_with(".json"))
                    .filter_map(|(_, bytes)| serde_json::from_slice(bytes).ok())
                    .collect();
                Ok(ok(&json!(list)))
            }
            ("GET", "config") => Ok(ok(&json!(self.config()?))),
            ("PUT", "config") => {
                let now = self.config()?;
                let new = merge(&now, &r.body).map_err(|e| error(400, &e))?;
                match &self.demo {
                    Some(d) => *d.config.lock().unwrap_or_else(|e| e.into_inner()) = new.clone(),
                    None => new.save().map_err(|e| error(400, &e))?,
                }
                Ok(ok(&json!(new)))
            }
            ("GET", "pricing") => Ok(ok(&pricing()?.data)),
            ("GET", "privacy") => Ok(ok(&self.store()?.privacy().map_err(failed)?)),
            ("POST", "delete") => {
                let body: Value = serde_json::from_slice(&r.body)
                    .map_err(|_| error(400, "the body is not JSON"))?;
                let store = self.store()?;
                // The demo has no index of its own; the real one is not its to delete.
                let index = || match self.demo {
                    Some(_) => Ok(()),
                    None => crate::cmd::clear_index(None),
                };
                match body["what"].as_str() {
                    Some("cache") => store.clear_cache(None).and_then(|_| index()),
                    Some("memory") => store.clear_memory().map(|_| ()),
                    Some("analytics") => store.clear_analytics().map(|_| ()),
                    Some("all") => store.wipe().and_then(|()| index()),
                    _ => return Err(error(400, "what must be cache, memory, analytics or all")),
                }
                .map_err(failed)?;
                Ok(ok(&json!({"ok": true})))
            }
            ("GET", "export") => {
                let events = self
                    .store()?
                    .events(&filter()?, usize::MAX >> 1)
                    .map_err(failed)?;
                match query("format").as_deref() {
                    Some("csv") => Ok(Reply {
                        status: 200,
                        kind: "text/csv; charset=utf-8",
                        body: csv(&events).into_bytes(),
                        download: Some("tokwisp-events.csv"),
                    }),
                    Some("json") => Ok(Reply {
                        download: Some("tokwisp-events.json"),
                        ..ok(&json!(events))
                    }),
                    _ => Err(error(400, "format must be csv or json")),
                }
            }
            (
                _,
                "overview" | "sessions" | "session" | "events" | "benchmarks" | "config"
                | "pricing" | "privacy" | "delete" | "export",
            ) => Err(error(405, "method not allowed")),
            _ => Err(error(404, "no such endpoint")),
        }
    }
}

/// The current settings with the given keys replaced. `Config::save` checks the values.
fn merge(now: &Config, body: &[u8]) -> Result<Config, String> {
    let patch: Value = serde_json::from_slice(body).map_err(|_| "the body is not JSON")?;
    let patch = patch.as_object().ok_or("the body must be an object")?;
    let mut all = json!(now);
    for (k, v) in patch {
        match (all.get_mut(k), v) {
            (Some(Value::Object(old)), Value::Object(new)) => old.extend(new.clone()),
            (Some(old), v) => *old = v.clone(),
            (None, _) => return Err(format!("unknown setting: {k}")),
        }
    }
    let new: Config = serde_json::from_value(all).map_err(|e| e.to_string())?;
    // This one is a shell command that runs later; it is only ever set by `tokwisp init`.
    if new.statusline.chain != now.statusline.chain
        || new.pricing_override != now.pricing_override
        || new.version != now.version
    {
        return Err("this setting can only be changed on the command line".into());
    }
    Ok(new)
}

fn csv(events: &[Event]) -> String {
    let mut out = String::from(
        "id,ts,session,project,agent,model,source,tool,kind,mode,reach,original_tokens,optimized_tokens,overhead_tokens,method,latency_us,reference,techniques\r\n",
    );
    for e in events {
        let reach = json!(e.reach);
        let row = [
            e.id.to_string(),
            e.ts.to_string(),
            cell(&e.session),
            cell(&e.project),
            cell(&e.agent),
            cell(e.model.as_deref().unwrap_or("")),
            cell(&e.source),
            cell(&e.tool),
            cell(&e.kind),
            cell(&e.mode),
            cell(reach.as_str().unwrap_or("")),
            e.original_tokens.to_string(),
            e.optimized_tokens.to_string(),
            e.overhead_tokens.to_string(),
            cell(&e.method),
            e.latency_us.to_string(),
            cell(e.reference.as_deref().unwrap_or("")),
            cell(&json!(e.techniques).to_string()),
        ];
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Quoted, and never something a spreadsheet would run as a formula (tool names contain commands).
fn cell(text: &str) -> String {
    let formula =
        text.trim_start().starts_with(['=', '+', '-', '@']) || text.starts_with(['\t', '\r', '\n']);
    format!(
        "\"{}{}\"",
        if formula { "'" } else { "" },
        text.replace('"', "\"\"")
    )
}

/// Files come from a fixed list in the binary, so no path can reach the disk.
fn asset(path: &str) -> Reply {
    let name = match path.trim_start_matches('/') {
        "" => "index.html",
        other => other,
    };
    if let Some((name, bytes)) = assets::DASHBOARD.iter().find(|(n, _)| *n == name) {
        let kind = match name.rsplit('.').next().unwrap_or("") {
            "html" => "text/html; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "ico" => "image/x-icon",
            "woff2" => "font/woff2",
            "json" => "application/json",
            "txt" => "text/plain; charset=utf-8",
            _ => "application/octet-stream",
        };
        return Reply {
            status: 200,
            kind,
            body: bytes.to_vec(),
            download: None,
        };
    }
    if name == "index.html" {
        return Reply {
            status: 200,
            kind: "text/html; charset=utf-8",
            body: NOT_BUILT.into(),
            download: None,
        };
    }
    error(404, "not found")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_cannot_be_formulas() {
        for bad in ["=1+1", "+1", "-1", "@SUM(A1)", "\t=1", "  =1"] {
            assert!(cell(bad).starts_with("\"'"), "{bad:?}");
        }
        assert_eq!(cell("Bash:npm test"), "\"Bash:npm test\"");
        assert_eq!(cell("a\"b,c\nd"), "\"a\"\"b,c\nd\"");
    }
}
