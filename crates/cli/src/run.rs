//! `tokwisp run -- <command>`: runs it, prints the shortened output, returns its exact exit code.
use crate::cmd::core::*;
use crate::cmd::wrap;
use crate::hook::canonical_agent;
use std::io::{PipeReader, Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tokwisp_compress::Input;
use tokwisp_store::Reach;
use tokwisp_tokens::estimate;

/// Output beyond this is printed as it comes instead of being held in memory.
const CAP: usize = 64 << 20;
const USAGE: &str = "usage: tokwisp run [--mode m] [--query q] -- <command> [args]";

pub fn run(args: &[String]) -> i32 {
    let a = match Args::parse_until(args, &["mode", "query"], &["help"], true) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("tokwisp run: {e}\n{USAGE}");
            return 2;
        }
    };
    if a.has("help") || a.rest.is_empty() {
        eprintln!("{USAGE}");
        return if a.has("help") { 0 } else { 2 };
    }
    // One argument with spaces or shell syntax is a shell line; several arguments are executed as they are, no shell involved.
    let line = (a.rest.len() == 1
        && a.rest[0].contains(|c: char| !(c.is_ascii_alphanumeric() || "/._-+:@\\".contains(c))))
    .then(|| a.rest[0].clone());
    let words: Vec<String> = match &line {
        Some(l) => l.split_whitespace().map(Into::into).collect(),
        None => a.rest.clone(),
    };
    let mut command = build(&a.rest, line.as_deref());
    let ctx = Ctx::here().ok();
    let program = words
        .iter()
        .find(|w| !is_assignment(w))
        .map_or("", String::as_str);
    let mode = match ctx.as_ref().map(|c| c.mode(a.get("mode"))) {
        Some(Err(e)) => {
            eprintln!("tokwisp run: {e}");
            return 2;
        }
        Some(Ok(m)) => Some(m),
        None => None,
    };
    let (Some(ctx), Some(mode)) = (ctx, mode) else {
        return untouched(command, program);
    };
    let shown = line.unwrap_or_else(|| a.rest.join(" "));
    if disabled() || !ctx.cfg.enabled || ctx.excluded(&shown) {
        return untouched(command, program);
    }
    let Ok((reader, writer)) = std::io::pipe() else {
        return untouched(command, program);
    };
    let Ok(second) = writer.try_clone() else {
        return untouched(command, program);
    };
    // Both streams share one pipe, so their order is kept.
    command.stdout(second).stderr(writer);
    signals::install();
    let started = Instant::now();
    let child = match command.spawn() {
        Ok(c) => c,
        Err(e) => return spawn_error(program, &e),
    };
    drop(command); // Our copies of the write end; without this the pipe never ends.
    signals::watch(child.id());
    let (status, raw) = collect(child, reader);
    let ran_us = started.elapsed().as_micros() as i64;
    let code = match status {
        Ok(s) => exit_code(s),
        Err(_) => 1,
    };
    let text = match raw {
        None => return code, // Already printed.
        Some(raw) => match String::from_utf8(raw) {
            Ok(t) => t,
            Err(e) => {
                print(e.as_bytes());
                return code;
            }
        },
    };
    let input = Input {
        text: &text,
        command: Some(&shown),
        exit_code: Some(code),
        mode,
        query: a.get("query"),
    };
    // Compression must never cost the output, whatever goes wrong inside it.
    let short = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        shrink(&ctx, &input, ctx.cfg.min_tokens)
    }))
    .ok()
    .flatten();
    let Some(mut s) = short else {
        print(text.as_bytes());
        return code;
    };
    let (who, reach) = match launched_by_hook(&ctx, &a.rest) {
        Some(w) => (w, Reach::Model),
        None => (cli_caller(), Reach::Printed),
    };
    if who.agent == "claude-code" && (code != 0 || text.len() > claude_limit()) {
        fit(&ctx, &text, &mut s, CLAUDE_FAILED.min(claude_limit()));
    }
    print(s.text.as_bytes());
    if !s.text.ends_with('\n') {
        print(b"\n");
    }
    if let Ok(store) = ctx.store() {
        let mut e = filled(
            event(&ctx, &who, "run", label(&words), Some(reach)),
            &s,
            would_have_received(&who.agent, &text, s.original, code),
        );
        e.latency_us = (elapsed_us() - ran_us).max(0);
        let _ = store.add_event(&e);
    }
    code
}

/// The PreToolUse hook leaves a note under the fingerprint of the command it rewrote.
fn launched_by_hook(ctx: &Ctx, argv: &[String]) -> Option<Caller> {
    let store = ctx.store().ok()?;
    let (key, note) = wrap::note_keys(&ctx.project, argv).find_map(|k| {
        let (note, _) = store.seen("wrap", &k).ok()??;
        Some((k, note))
    })?;
    let (at, agent, session, model): (i64, String, String, Option<String>) =
        serde_json::from_str(&note).ok()?;
    // A permission prompt or a long build can lie in between; a day-old note is about something else.
    if now_ms() - at > 6 * 3_600_000 {
        return None;
    }
    // One note, one run: the same command typed by hand later is not the agent's.
    // shortcut: of two identical commands at the same time one counts as typed by hand, until notes are numbered.
    let _ = store.mark_seen("wrap", &key, "", "");
    let agent = canonical_agent(&agent);
    (!agent.is_empty()).then(|| Caller {
        agent: agent.into(),
        session,
        model,
    })
}

/// Claude Code replaces longer output with an excerpt that lacks the end: the summary and our marker line would be gone.
/// So the middle goes instead. Without a stored original nothing is cut.
fn fit(ctx: &Ctx, original: &str, s: &mut Shrunk, limit: usize) -> Option<()> {
    // Room for the two lines about what is missing, and for the "Exit code 1" that Claude Code puts in front.
    let limit = limit.checked_sub(100)?;
    let room = limit
        .checked_sub(200 + me().len())
        .filter(|_| s.text.len() > limit)?;
    let reference = match &s.reference {
        Some(r) => r.clone(),
        None => ctx
            .store()
            .ok()?
            .put(&ctx.project, original, &ctx.cfg)
            .ok()?,
    };
    let body = s.output.text.trim_end_matches('\n');
    let (mut head, mut tail) = (room / 3, body.len().checked_sub(room - room / 3)?);
    while !body.is_char_boundary(head) {
        head -= 1;
    }
    while !body.is_char_boundary(tail) {
        tail += 1;
    }
    // Whole lines, unless one line is all there is.
    head = body[..head].rfind('\n').map_or(head, |i| i + 1);
    tail = body[tail..].find('\n').map_or(tail, |i| tail + i + 1);
    let cut = body.get(head..tail)?.lines().count();
    let short = format!(
        "{}\n… {} more lines left out here\n{}\n",
        body[..head].trim_end_matches('\n'),
        thousands(cut),
        &body[tail..]
    );
    let line = marker(
        s.output.omitted_lines + cut,
        original.lines().count(),
        &reference,
    );
    (s.optimized, s.overhead) = (estimate(&short), estimate(&line));
    s.text = short + &line;
    s.reference = Some(reference);
    Some(())
}

/// What a failed command may print in Claude Code.
const CLAUDE_FAILED: usize = 10_000;
/// What a successful one may.
fn claude_limit() -> usize {
    std::env::var("BASH_MAX_OUTPUT_LENGTH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30_000)
}

/// Agents cut long output themselves. Savings are measured against what the model would have got, not the raw log.
pub fn would_have_received(agent: &str, text: &str, full: usize, code: i32) -> usize {
    let chars = |n: usize| {
        if text.len() <= n {
            return full;
        }
        let mut end = n;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        estimate(&text[..end])
    };
    match agent {
        "claude-code" if code != 0 => chars(CLAUDE_FAILED),
        // Above the limit: a file path and a preview.
        "claude-code" if text.len() > claude_limit() => chars(2_000),
        "codex" => full.min(10_000),
        "gemini-cli" => chars(40_000),
        "opencode" => chars(51_200),
        _ => full,
    }
}

fn print(bytes: &[u8]) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(bytes);
    let _ = out.flush();
}

fn build(argv: &[String], line: Option<&str>) -> Command {
    match line {
        #[cfg(windows)]
        Some(l) => {
            use std::os::windows::process::CommandExt;
            let mut c = Command::new("cmd");
            c.args(["/D", "/S", "/C"]).raw_arg(format!("\"{l}\""));
            c
        }
        #[cfg(not(windows))]
        Some(l) => {
            let mut c = Command::new("sh");
            c.args(["-c", l]);
            c
        }
        None => {
            let mut c = Command::new(find(&argv[0]));
            c.args(&argv[1..]);
            c
        }
    }
}

#[cfg(not(windows))]
fn find(program: &str) -> std::ffi::OsString {
    program.into()
}
/// npm, tsc and the like are .cmd files, which CreateProcess does not look for.
#[cfg(windows)]
fn find(program: &str) -> std::ffi::OsString {
    let path = std::path::Path::new(program);
    if path.extension().is_none() && path.components().count() == 1 {
        for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            for ext in ["exe", "cmd", "bat"] {
                let full = dir.join(format!("{program}.{ext}"));
                if full.is_file() {
                    return full.into();
                }
            }
        }
    }
    program.into()
}

fn spawn_error(program: &str, e: &std::io::Error) -> i32 {
    let missing = e.kind() == std::io::ErrorKind::NotFound;
    eprintln!(
        "tokwisp run: {}: {}",
        clean(program),
        if missing {
            "command not found".into()
        } else {
            e.to_string()
        }
    );
    if missing {
        127
    } else {
        126
    }
}

/// Runs the command as if we were not there.
#[cfg(unix)]
fn untouched(mut command: Command, program: &str) -> i32 {
    use std::os::unix::process::CommandExt;
    spawn_error(program, &command.exec())
}
#[cfg(not(unix))]
fn untouched(mut command: Command, program: &str) -> i32 {
    match command.status() {
        Ok(s) => exit_code(s),
        Err(e) => spawn_error(program, &e),
    }
}

fn exit_code(s: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(n) = s.signal() {
            return 128 + n;
        }
    }
    s.code().unwrap_or(1)
}

#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    streaming: bool,
}

/// Waits for the command itself, not for background processes it left behind with our pipe.
/// The output is None when it outgrew the cap and was printed on the way.
fn collect(
    mut child: Child,
    mut reader: PipeReader,
) -> (std::io::Result<ExitStatus>, Option<Vec<u8>>) {
    let rest = reader.try_clone();
    let shared = Arc::new(Mutex::new(Captured::default()));
    let (tick, ticks) = mpsc::channel();
    let theirs = shared.clone();
    std::thread::spawn(move || {
        let mut chunk = vec![0; 1 << 16];
        loop {
            let n = match reader.read(&mut chunk) {
                Ok(0) => return,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            let mut s = theirs.lock().unwrap_or_else(|e| e.into_inner());
            if s.streaming {
                print(&chunk[..n]);
            } else {
                s.bytes.extend_from_slice(&chunk[..n]);
                if s.bytes.len() > CAP {
                    print(&s.bytes);
                    s.bytes = Vec::new();
                    s.streaming = true;
                }
            }
            drop(s);
            let _ = tick.send(());
        }
    });
    let status = child.wait();
    signals::watch(0);
    // What the command wrote is already in the pipe: read until it ends or stays quiet.
    let limit = Instant::now() + Duration::from_secs(1);
    let ended = loop {
        match ticks.recv_timeout(Duration::from_millis(100)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => break true,
            Err(mpsc::RecvTimeoutError::Timeout) => break false,
            Ok(()) if Instant::now() > limit => break false,
            Ok(()) => {}
        }
    };
    if !ended {
        // A background process still writes there. Without a reader its next write would kill it.
        if let Ok(rest) = rest {
            drain_elsewhere(rest);
        }
    }
    let mut s = shared.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = (!s.streaming).then(|| std::mem::take(&mut s.bytes));
    s.streaming = true;
    if !ended {
        // Keep the lock: nothing the background process says later may reach our output.
        std::mem::forget(s);
    }
    (status, bytes)
}

fn drain_elsewhere(rest: PipeReader) {
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let mut c = Command::new(me);
    c.arg("__drain")
        .stdin(rest)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0).current_dir("/");
    }
    let _ = c.spawn();
}

pub fn drain() -> i32 {
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
    0
}

#[cfg(unix)]
mod signals {
    use std::sync::atomic::{AtomicI32, Ordering};
    static CHILD: AtomicI32 = AtomicI32::new(0);
    /// Arrived before the command existed.
    static EARLY: AtomicI32 = AtomicI32::new(0);

    /// Passes a signal on to the command. We stay alive to print what it said and to return its status.
    extern "C" fn forward(signal: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
        let child = CHILD.load(Ordering::SeqCst);
        // SAFETY: the kernel passes a valid siginfo_t (SA_SIGINFO), and kill is async-signal-safe.
        unsafe {
            // Ctrl-C in a terminal reaches the whole group already; only signals sent by a process are forwarded.
            if !info.is_null() && (*info).si_pid() == 0 {
                return;
            }
            if child > 0 {
                libc::kill(child, signal);
            } else {
                EARLY.store(signal, Ordering::SeqCst);
            }
        }
    }

    pub fn install() {
        for signal in [
            libc::SIGINT,
            libc::SIGTERM,
            libc::SIGHUP,
            libc::SIGQUIT,
            libc::SIGUSR1,
            libc::SIGUSR2,
        ] {
            // SAFETY: plain sigaction calls with zeroed, then filled structures.
            unsafe {
                let mut old: libc::sigaction = std::mem::zeroed();
                // Under nohup the signal is ignored, and the command must inherit that.
                if libc::sigaction(signal, std::ptr::null(), &mut old) != 0
                    || old.sa_sigaction == libc::SIG_IGN
                {
                    continue;
                }
                let mut new: libc::sigaction = std::mem::zeroed();
                new.sa_sigaction = forward
                    as extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void)
                    as usize;
                new.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
                libc::sigemptyset(&mut new.sa_mask);
                libc::sigaction(signal, &new, std::ptr::null_mut());
            }
        }
    }
    pub fn watch(pid: u32) {
        CHILD.store(pid as i32, Ordering::SeqCst);
        let early = EARLY.swap(0, Ordering::SeqCst);
        if pid != 0 && early != 0 {
            // SAFETY: pid is our own child, which has not been waited for yet.
            unsafe { libc::kill(pid as i32, early) };
        }
    }
}
#[cfg(not(unix))]
mod signals {
    pub fn install() {}
    pub fn watch(_: u32) {}
}
