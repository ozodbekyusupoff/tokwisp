//! The dashboard server as a browser, and as an attacker, sees it.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use tokwisp_store::{Event, Reach, Store};

struct Running {
    child: Child,
    port: u16,
    token: String,
    home: tempfile::TempDir,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Got {
    status: u16,
    head: String,
    body: String,
}

impl Got {
    fn json(&self) -> Value {
        assert_eq!(self.status, 200, "{}", self.body);
        serde_json::from_str(&self.body).unwrap()
    }
}

fn start(home: tempfile::TempDir, args: &[&str]) -> Running {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tokwisp"))
        .args(["dashboard", "--no-open"])
        .args(args)
        .env("TOKWISP_HOME", home.path())
        .env("TMPDIR", home.path())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let url = lines
        .find_map(|l| {
            l.unwrap()
                .split_once("http://127.0.0.1:")
                .map(|(_, r)| r.to_string())
        })
        .unwrap();
    let (port, token) = url.split_once("/#t=").unwrap();
    Running {
        child,
        port: port.parse().unwrap(),
        token: token.into(),
        home,
    }
}

fn raw(port: u16, request: &str) -> Got {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    Got {
        status: head
            .split(' ')
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0),
        head: head.to_lowercase(),
        body: body.into(),
    }
}

impl Running {
    fn call(&self, method: &str, path: &str, body: &str) -> Got {
        raw(self.port, &format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-TokWisp-Token: {}\r\nContent-Length: {}\r\n\r\n{body}",
            self.port, self.token, body.len()
        ))
    }
    fn get(&self, path: &str) -> Got {
        self.call("GET", path, "")
    }
}

fn event(tool: &str, session: &str) -> Event {
    Event {
        ts: 1_798_000_000_000,
        session: session.into(),
        project: "app-1a2b3c4d".into(),
        agent: "claude-code".into(),
        source: "hook".into(),
        tool: tool.into(),
        kind: "test".into(),
        mode: "safe".into(),
        reach: Some(Reach::Model),
        original_tokens: 1000,
        optimized_tokens: 100,
        method: "estimate".into(),
        ..Default::default()
    }
}

fn database(home: &Path) -> std::path::PathBuf {
    home.join("tokwisp.db")
}

fn real() -> Running {
    let home = tempfile::tempdir().unwrap();
    let store = Store::open_at(&database(home.path())).unwrap();
    store
        .add_event(&event("=HYPERLINK(\"http://evil\",\"x\")", "s1"))
        .unwrap();
    store.add_event(&event("Bash:npm test", "s2")).unwrap();
    store
        .put("app-1a2b3c4d", "original text", &Default::default())
        .unwrap();
    store
        .remember(
            "app-1a2b3c4d",
            "decision",
            "use sqlite",
            &Default::default(),
        )
        .unwrap();
    start(home, &["--port", "0"])
}

#[test]
fn every_endpoint_answers() {
    let s = real();
    let v = s.get("/api/overview").json();
    assert_eq!(
        (&v["demo"], &v["totals"]["events"], &v["totals"]["original"]),
        (&json!(false), &json!(2), &json!(2000))
    );
    for key in [
        "usage",
        "cost",
        "daily",
        "techniques",
        "tools",
        "projects",
        "models",
    ] {
        assert!(v.get(key).is_some(), "{key}");
    }
    assert_eq!(
        s.get("/api/overview?session=s2").json()["totals"]["events"],
        1
    );
    assert_eq!(
        s.get("/api/overview?from=1798000000001").json()["totals"]["events"],
        0
    );
    assert_eq!(s.get("/api/sessions").json().as_array().unwrap().len(), 2);
    assert_eq!(s.get("/api/session?id=s1").json()["id"], "s1");
    assert_eq!(s.get("/api/session?id=nope").status, 404);
    assert_eq!(s.get("/api/session").status, 400);
    assert_eq!(
        s.get("/api/events?limit=1")
            .json()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(s.get("/api/events?limit=x").status, 400);
    assert!(s.get("/api/benchmarks").json().is_array());
    assert!(s.get("/api/pricing").json()["providers"].is_object());
    let p = s.get("/api/privacy").json();
    assert_eq!((&p["references"], &p["memories"]), (&json!(1), &json!(1)));
    assert!(p["db_bytes"].as_i64().unwrap() > 0 && p["home"].is_string());
    assert_eq!(s.get("/api/nope").status, 404);
    assert_eq!(s.call("POST", "/api/overview", "").status, 405);
    assert_eq!(s.call("PUT", "/", "").status, 405);

    let page = s.get("/");
    assert_eq!(page.status, 200);
    assert!(page
        .head
        .contains("content-security-policy: default-src 'none'; script-src 'self'"));
    for h in [
        "x-content-type-options: nosniff",
        "x-frame-options: deny",
        "referrer-policy: no-referrer",
        "cache-control: no-store",
    ] {
        assert!(page.head.contains(h), "{h}");
    }
    assert!(!page.head.contains("access-control"));
}

#[test]
fn strangers_get_nothing() {
    let s = real();
    let (port, token) = (s.port, &s.token);
    assert_eq!(token.len(), 64);
    let ask = |host: &str, extra: &str| {
        raw(
            port,
            &format!("GET /api/overview HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n"),
        )
    };
    let good = format!("X-TokWisp-Token: {token}\r\n");
    assert_eq!(ask(&format!("localhost:{port}"), &good).status, 200);
    // DNS rebinding: the right address, but the name of the attacker's site.
    for host in [
        "evil.example",
        &format!("evil.example:{port}"),
        "127.0.0.1",
        "localhost",
        &format!("127.0.0.1:{}", port ^ 1),
        &format!("[::1]:{port}"),
    ] {
        let r = ask(host, &good);
        assert_eq!(r.status, 403, "{host}");
        assert!(!r.body.contains("totals"));
    }
    assert_eq!(
        raw(port, "GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n").status,
        403
    );
    let host = format!("127.0.0.1:{port}");
    for bad in [
        "",
        "X-TokWisp-Token: \r\n",
        "X-TokWisp-Token: 00\r\n",
        &format!("X-TokWisp-Token: {}0\r\n", &token[..63]),
        &format!("X-TokWisp-Token: {token}0\r\n"),
        &format!("Cookie: token={token}\r\n"),
    ] {
        let r = ask(&host, bad);
        let expected = if format!("{}0", &token[..63]) == *token {
            200
        } else {
            401
        };
        assert!(
            r.status == 401 || (r.status == expected && bad.contains(token.as_str())),
            "{bad} {}",
            r.status
        );
    }
    assert_eq!(
        ask(&host, &format!("{good}{good}")).status,
        400,
        "a repeated header"
    );
    assert_eq!(
        raw(
            port,
            &format!("GET /api/overview?token={token} HTTP/1.1\r\nHost: {host}\r\n\r\n")
        )
        .status,
        401
    );
    assert_eq!(raw(port, "nonsense\r\n\r\n").status, 400);
    assert_eq!(
        raw(
            port,
            &format!(
                "GET /{} HTTP/1.1\r\nHost: {host}\r\n\r\n",
                "a".repeat(20_000)
            )
        )
        .status,
        431
    );

    std::fs::write(s.home.path().join("secret.txt"), "secret").unwrap();
    for path in [
        "/../secret.txt",
        "/..%2fsecret.txt",
        "/assets/../../secret.txt",
        "//etc/passwd",
        "/%2e%2e/%2e%2e/etc/passwd",
        "/config.json",
        "/tokwisp.db",
    ] {
        assert_eq!(s.get(path).status, 404, "{path}");
    }
}

#[test]
fn settings_are_checked_and_saved() {
    let s = real();
    assert_eq!(s.get("/api/config").json()["enabled"], true);
    let v = s
        .call(
            "PUT",
            "/api/config",
            r#"{"mode":"safe","statusline":{"ascii":true}}"#,
        )
        .json();
    assert_eq!(
        (&v["mode"], &v["statusline"]["ascii"], &v["enabled"]),
        (&json!("safe"), &json!(true), &json!(true))
    );
    assert_eq!(s.get("/api/config").json(), v);
    for bad in [
        "",
        "[]",
        r#"{"mode":"turbo"}"#,
        r#"{"mode":"extreme"}"#,
        r#"{"nope":1}"#,
        r#"{"enabled":"yes"}"#,
        r#"{"statusline":{"x":1}}"#,
        // A shell command that would run later, and a path that would be read.
        r#"{"statusline":{"chain":"rm -rf ~"}}"#,
        r#"{"pricing_override":"/etc/passwd"}"#,
    ] {
        assert_eq!(s.call("PUT", "/api/config", bad).status, 400, "{bad}");
    }
    assert_eq!(s.get("/api/config").json(), v);
    assert_eq!(
        s.call(
            "PUT",
            "/api/config",
            &format!("{{\"mode\":\"{}\"}}", "x".repeat(70_000))
        )
        .status,
        413
    );
}

#[test]
fn exports_are_complete_and_harmless() {
    let s = real();
    let r = s.get("/api/export?format=csv");
    assert!(r
        .head
        .contains("content-disposition: attachment; filename=\"tokwisp-events.csv\""));
    assert_eq!(r.body.lines().count(), 3);
    assert!(
        r.body
            .contains("\"'=HYPERLINK(\"\"http://evil\"\",\"\"x\"\")\""),
        "{}",
        r.body
    );
    assert!(!r.body.contains(",=") && !r.body.contains(",\"="));
    assert_eq!(
        s.get("/api/export?format=json")
            .json()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(s.get("/api/export?format=xml").status, 400);
}

#[test]
fn delete_removes_only_what_was_asked() {
    let s = real();
    let count = || {
        let p = s.get("/api/privacy").json();
        (
            p["references"].as_i64().unwrap(),
            p["memories"].as_i64().unwrap(),
            s.get("/api/events").json().as_array().unwrap().len(),
        )
    };
    let delete = |what: &str| {
        s.call("POST", "/api/delete", &json!({"what": what}).to_string())
            .status
    };
    assert_eq!(count(), (1, 1, 2));
    for bad in ["", "everything"] {
        assert_eq!(delete(bad), 400);
    }
    assert_eq!(s.call("POST", "/api/delete", "no json").status, 400);
    assert_eq!(s.get("/api/delete").status, 405);
    // The code index holds text of the project too, so it goes with the cache.
    let index = s.home.path().join("index");
    let fill = || {
        std::fs::create_dir_all(&index).unwrap();
        for f in ["app-1a2b3c4d.db", "app-1a2b3c4d.db-wal"] {
            std::fs::write(index.join(f), "x").unwrap();
        }
    };
    let left = || std::fs::read_dir(&index).unwrap().count();
    fill();
    assert_eq!((delete("cache"), count()), (200, (0, 1, 2)));
    assert_eq!(left(), 0);
    fill();
    assert_eq!((delete("memory"), count()), (200, (0, 0, 2)));
    assert_eq!((delete("analytics"), count()), (200, (0, 0, 0)));
    let store = Store::open_at(&database(s.home.path())).unwrap();
    store.add_event(&event("Read", "s3")).unwrap();
    assert_eq!(left(), 2, "only what was asked");
    assert_eq!((delete("all"), count()), (200, (0, 0, 0)));
    assert_eq!(left(), 0);
}

#[test]
fn demo_never_touches_real_data() {
    let home = tempfile::tempdir().unwrap();
    let index = home.path().join("index");
    std::fs::create_dir(&index).unwrap();
    std::fs::write(index.join("real.db"), "x").unwrap();
    let s = start(home, &["--demo", "--port", "0"]);
    let v = s.get("/api/overview").json();
    assert_eq!(v["demo"], true);
    assert!(v["totals"]["events"].as_i64().unwrap() > 0);
    assert_eq!(
        s.call("PUT", "/api/config", r#"{"mode":"safe"}"#).json()["mode"],
        "safe"
    );
    assert_eq!(s.get("/api/config").json()["mode"], "safe");
    assert_eq!(
        s.call("POST", "/api/delete", r#"{"what":"all"}"#).status,
        200
    );
    assert!(!database(s.home.path()).exists() && !s.home.path().join("config.json").exists());
    assert!(index.join("real.db").exists());
    std::fs::remove_dir_all(index).unwrap();

    // Ctrl-C removes the temporary files.
    #[cfg(unix)]
    {
        let mut s = s;
        Command::new("kill")
            .args(["-INT", &s.child.id().to_string()])
            .status()
            .unwrap();
        assert_eq!(s.child.wait().unwrap().code(), Some(0));
        assert_eq!(std::fs::read_dir(s.home.path()).unwrap().count(), 0);
    }
}

#[test]
fn a_busy_port_is_not_fatal_and_a_silent_client_does_not_block() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let s = start(tempfile::tempdir().unwrap(), &["--port", &port.to_string()]);
    assert_ne!(s.port, port);
    let _silent = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    assert_eq!(s.get("/api/overview").status, 200);
}
