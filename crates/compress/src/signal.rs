//! Which lines must survive: diagnostics and lines the agent asked for.
use crate::detect::Kind;
use crate::doc::Doc;
use crate::{git, list};

pub fn is_quiet(kinds: &[Kind]) -> bool {
    kinds.iter().all(|k| {
        matches!(
            k,
            Kind::GitDiff
                | Kind::GitLog
                | Kind::GitStatus
                | Kind::Listing
                | Kind::Grep
                | Kind::Source
        )
    })
}

pub fn is_note(line: &str) -> bool {
    line.starts_with("… ") || line.starts_with("[TokWisp:")
}

pub fn mark(doc: &mut Doc, kinds: &[Kind], query: Option<&str>) {
    let quiet = is_quiet(kinds);
    let diag = kinds
        .iter()
        .any(|k| matches!(k, Kind::Build | Kind::Lint | Kind::Test));
    let log = kinds.contains(&Kind::Log);
    let plain = kinds.iter().all(|k| matches!(k, Kind::Text | Kind::Trace));
    let source = kinds == [Kind::Source];
    let listing = kinds.contains(&Kind::Listing);
    let commits = kinds.contains(&Kind::GitLog);
    let mut heading = None;
    for i in 0..doc.len() {
        if doc.quiet[i] || source {
            continue;
        }
        let line = doc.lines[i];
        let t = line.trim_start();
        let row = diag && t.len() < line.len() && starts_row(t);
        doc.loud[i] = if t.is_empty() {
            false
        } else if is_note(line) {
            true
        } else if quiet {
            tool_error(line)
                || (listing && !list::is_entry(line) && scan(t).0)
                || (commits && !git::is_commit_text(line) && scan(t).0)
        } else {
            let (err, warn) = scan(t);
            err || row
                || detail(line, t)
                || (warn
                    && ((diag || plain) && starts_word(t, "warn")
                        || diag && has_place(t)
                        || t.split_whitespace().any(starts_place)))
                || (diag && starts_place(t))
                || (log && status(t) >= 500)
        };
        // eslint and stylelint name the file once, above its findings: "  12:5  error  ..."
        if row {
            if let Some(h) = heading.take() {
                doc.loud[h] = true;
            }
        } else if !t.is_empty() && t.len() == line.len() {
            heading = Some(i);
        }
    }
    if let Some(q) = query {
        pin(doc, q);
    }
}

fn starts_word(t: &str, w: &str) -> bool {
    t.as_bytes()
        .get(..w.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(w.as_bytes()))
}

/// The tool itself complaining: "fatal: not a git repository", "find: x: Permission denied".
fn tool_error(line: &str) -> bool {
    [
        "fatal:", "error:", "warning:", "CONFLICT", "find: ", "ls: ", "grep: ", "rg: ", "tree: ",
        "du: ", "fd: ",
    ]
    .iter()
    .any(|p| line.starts_with(p))
        || line.trim_start().starts_with("both ")
        || line.ends_with(": Permission denied")
        || line.ends_with(": No such file or directory")
}

/// Lines that carry the facts of a failure without using a word like "error".
fn detail(line: &str, t: &str) -> bool {
    const STARTS: [&str; 26] = [
        "--> ",
        "::: ",
        "not ok",
        "Caused by",
        "left: ",
        "right: ",
        "expected",
        "Expected",
        "received",
        "Received",
        "actual",
        "Actual",
        "got: ",
        "want: ",
        "● ",
        "✕",
        "✖",
        "✗",
        "❌",
        "⨯",
        "× ",
        "FAIL",
        "!!!",
        "undefined ",
        "ld: ",
        "> assert",
    ];
    line.starts_with("E  ")
        || (line.starts_with('>') && t.contains("assert"))
        || STARTS.iter().any(|p| t.starts_with(p))
}

/// "src/a.rs:12", "src/a.ts(3,7)" at the start of the line.
pub fn starts_place(t: &str) -> bool {
    let tok = t.split([' ', '\t']).next().unwrap_or("");
    let b = tok.as_bytes();
    (1..b.len().saturating_sub(1)).any(|i| {
        matches!(b[i], b':' | b'(')
            && b[i + 1].is_ascii_digit()
            && b[i - 1].is_ascii_alphanumeric()
            && b[..i].contains(&b'.')
            && b[..i].iter().any(|c| c.is_ascii_alphabetic())
    })
}

fn has_place(t: &str) -> bool {
    let b = t.as_bytes();
    (1..b.len().saturating_sub(1)).any(|i| {
        matches!(b[i], b':' | b'(') && b[i + 1].is_ascii_digit() && b[i - 1].is_ascii_alphanumeric()
    })
}

/// "12:5  error  ..."
fn starts_row(t: &str) -> bool {
    let number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    t.split_once([' ', '\t'])
        .and_then(|p| p.0.split_once(':'))
        .is_some_and(|(a, b)| number(a) && number(b))
}

fn is_method(w: &[u8]) -> bool {
    matches!(
        w,
        b"GET" | b"POST" | b"PUT" | b"PATCH" | b"DELETE" | b"HEAD" | b"OPTIONS"
    )
}

/// HTTP status of an access log line, 0 if it is not one.
pub fn status(t: &str) -> u16 {
    let mut words = t.as_bytes().split(|b| *b == b' ');
    if !words.any(|w| is_method(w.trim_ascii_start().strip_prefix(b"\"").unwrap_or(w))) {
        return 0;
    }
    words
        .find(|w| is_status(w))
        .map_or(0, |w| w.iter().fold(0, |n, d| n * 10 + (d - b'0') as u16))
}

fn is_status(w: &[u8]) -> bool {
    w.len() == 3 && matches!(w[0], b'1'..=b'5') && w.iter().all(u8::is_ascii_digit)
}

/// (names a problem, names a warning), judged word by word so that "0 errors" and "src/error.rs" do not count.
pub fn scan(s: &str) -> (bool, bool) {
    let b = s.as_bytes();
    let (mut i, mut warn, mut prev) = (0, false, &b""[..]);
    while i < b.len() {
        if !b[i].is_ascii_alphanumeric() {
            i += 1;
            continue;
        }
        let st = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
            i += 1;
        }
        let w = &b[st..i];
        if (3..=64).contains(&w.len()) && !b[st].is_ascii_digit() {
            match word(w, &b[i..]) {
                Some(true)
                    if (!is_name(b, st, i) || w == b"GHSA")
                        && !is_zero(w, prev, &b[i..])
                        && !is_unset(&b[i..]) =>
                {
                    return (true, warn)
                }
                Some(false) if !is_zero(w, prev, &b[i..]) => warn = true,
                _ => {}
            }
        }
        prev = w;
    }
    (false, warn)
}

fn word(w: &[u8], rest: &[u8]) -> Option<bool> {
    if w.ends_with(b"Error")
        || w.ends_with(b"Exception")
        || w.ends_with(b"Errors")
        || w.ends_with(b"_ERROR")
    {
        return Some(true);
    }
    if w.ends_with(b"Warning") {
        return Some(false);
    }
    if w.len() > 16 {
        return None;
    }
    let mut buf = [0u8; 16];
    let low = &mut buf[..w.len()];
    low.copy_from_slice(w);
    low.make_ascii_lowercase();
    Some(match &*low {
        b"error" | b"errors" | b"errored" | b"fatal" | b"panic" | b"panicked" | b"panics"
        | b"fail" | b"fails" | b"failed" | b"failing" | b"failure" | b"failures" | b"exception"
        | b"exceptions" | b"traceback" | b"segfault" | b"segmentation" | b"abort" | b"aborted"
        | b"aborting" | b"assertion" | b"denied" | b"refused" | b"killed" | b"oom"
        | b"oomkilled" | b"vulnerability" | b"vulnerabilities" | b"vulnerable" | b"cve"
        | b"security" | b"malware" | b"critical" | b"crash" | b"crashed" | b"crashloopbackoff"
        | b"imagepullbackoff" | b"errimagepull" | b"evicted" | b"unhealthy" | b"unresolved"
        | b"corrupt" | b"corrupted" | b"conflict" | b"conflicts" | b"cannot" | b"unable"
        | b"enoent" | b"eacces" | b"eperm" | b"eresolve" | b"elifecycle" | b"econnrefused"
        | b"econnreset" | b"etimedout" | b"eaddrinuse" | b"enospc" | b"emerg" | b"unauthorized"
        | b"unhandled" | b"uncaught" | b"invalid" | b"missing" | b"unexpected" | b"illegal"
        | b"unrecognized" | b"mismatch" | b"mismatched" | b"rejected" | b"exceeded"
        | b"deadlock" | b"severe" | b"severity" | b"crit" | b"dumped" | b"sigsegv" | b"sigabrt"
        | b"sigbus" | b"sigill" | b"sigkill" | b"ghsa" | b"pysec" | b"rustsec" => true,
        b"err" => rest.starts_with(b"!") || rest.starts_with(b":") || w == b"ERR",
        b"not" if rest.starts_with(b" found") => true,
        b"such" if rest.starts_with(b" file") => true,
        b"left" if rest.starts_with(b" on device") => true,
        b"module" if rest.starts_with(b" named") => true,
        b"exit" | b"exited" | b"exitcode" | b"exit_code" if bad_exit(rest) => true,
        b"timed" if rest.starts_with(b" out") => true,
        b"undefined" if rest.starts_with(b" reference") || rest.starts_with(b" symbol") => true,
        b"warn" | b"warning" | b"warnings" => false,
        _ => return None,
    })
}

/// "exit status 2", "exited with code 137", but not "exit code 0" or "exit the loop".
fn bad_exit(rest: &[u8]) -> bool {
    rest.split(|b| !b.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(4)
        .find(|w| !matches!(*w, b"with" | b"code" | b"status"))
        .is_some_and(|w| w[0] != b'0' && w.iter().all(u8::is_ascii_digit))
}

/// `"error": null` in a line of JSON.
fn is_unset(rest: &[u8]) -> bool {
    const UNSET: [&[u8]; 7] = [b"0,", b"0}", b"null", b"false", b"\"\"", b"[]", b"{}"];
    rest.strip_prefix(b"\":")
        .map(<[u8]>::trim_ascii_start)
        .is_some_and(|r| UNSET.iter().any(|u| r.starts_with(u)))
}

/// Part of a path or file name: "src/error.rs", "errors/".
fn is_name(b: &[u8], st: usize, end: usize) -> bool {
    (st > 0 && b[st - 1] == b'/')
        || b.get(end) == Some(&b'/')
        || (b.get(end) == Some(&b'.') && b.get(end + 1).is_some_and(u8::is_ascii_alphanumeric))
}

/// "0 errors", "no failures", "failed: 0".
fn is_zero(w: &[u8], prev: &[u8], rest: &[u8]) -> bool {
    let counted = matches!(w.last(), Some(b's' | b'S' | b'd' | b'D' | b'l' | b'L'));
    if !counted {
        return false;
    }
    if matches!(prev, b"0" | b"no" | b"No" | b"zero" | b"without") {
        return true;
    }
    let mut after = rest
        .iter()
        .skip_while(|c| matches!(c, b':' | b'=' | b' ' | b'\t'));
    let gap = rest
        .first()
        .is_some_and(|c| matches!(c, b':' | b'=' | b' ' | b'\t'));
    gap && after.next() == Some(&b'0')
        && !after
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'.')
}

fn mix(h: u64, b: u8) -> u64 {
    (h.rotate_left(5) ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95)
}

pub fn hash(s: &str) -> u64 {
    s.bytes().fold(s.len() as u64, mix)
}

/// Hash of the line with every word that contains a digit replaced by one mark: numbers, times, ids, hashes.
/// The status code of an access log line stays, so a 404 never hides among the 200s.
pub fn template(s: &str) -> u64 {
    let b = s.as_bytes();
    let (mut h, mut i, mut method, mut masked) = (7u64, 0, false, false);
    while i < b.len() {
        if !b[i].is_ascii_alphanumeric() {
            h = mix(h, b[i]);
            masked &= b[i] == b'-';
            i += 1;
            continue;
        }
        let st = i;
        let mut digit = false;
        while i < b.len() && b[i].is_ascii_alphanumeric() {
            digit |= b[i].is_ascii_digit();
            i += 1;
        }
        let w = &b[st..i];
        // "completed 404 in", not "/products/404"
        if method && b[st - 1] == b' ' && b.get(i).is_none_or(|c| *c == b' ') && is_status(w) {
            method = false;
            digit = false;
        }
        method |= is_method(w);
        // "a1b2-cafe-…": a group of a uuid that happens to have no digit
        masked =
            digit || (masked && matches!(w.len(), 4 | 12) && w.iter().all(u8::is_ascii_hexdigit));
        h = if masked {
            mix(h, 1)
        } else {
            w.iter().fold(h, |h, c| mix(h, *c))
        };
    }
    h
}

/// Length of the timestamp a log line starts with, 0 if there is none.
pub fn stamp(line: &str) -> usize {
    let b = line.as_bytes();
    let mut i = usize::from(b.first() == Some(&b'['));
    let begin = i;
    let month = b.get(i..i + 4).is_some_and(|m| {
        matches!(
            &m[..3],
            b"Jan"
                | b"Feb"
                | b"Mar"
                | b"Apr"
                | b"May"
                | b"Jun"
                | b"Jul"
                | b"Aug"
                | b"Sep"
                | b"Oct"
                | b"Nov"
                | b"Dec"
        ) && m[3] == b' '
    });
    if month {
        i += 4;
        while b.get(i) == Some(&b' ') {
            i += 1;
        }
    }
    let (mut digits, mut colon, mut end) = (0, false, 0);
    for _ in 0..2 {
        let st = i;
        while i < b.len()
            && (b[i].is_ascii_digit()
                || matches!(b[i], b':' | b'-' | b'/' | b'.' | b',' | b'T' | b'Z' | b'+'))
        {
            digits += usize::from(b[i].is_ascii_digit());
            colon |= b[i] == b':';
            i += 1;
        }
        if i == st {
            break;
        }
        end = i;
        if colon || b.get(i) != Some(&b' ') {
            break;
        }
        i += 1;
    }
    if !colon || digits < 6 {
        return 0;
    }
    if begin == 1 && b.get(end) == Some(&b']') {
        end += 1;
    }
    end
}

pub fn contains_ci(hay: &str, low: &[u8]) -> Option<usize> {
    let first = *low.first()?;
    let h = hay.as_bytes();
    (0..(h.len() + 1).saturating_sub(low.len())).find(|&i| {
        h[i].to_ascii_lowercase() == first && h[i..i + low.len()].eq_ignore_ascii_case(low)
    })
}

/// The query as search terms: the whole phrase, then its words without filler.
pub fn terms(query: &str) -> Vec<Vec<u8>> {
    const FILLER: [&str; 26] = [
        "the", "and", "for", "why", "how", "does", "what", "with", "that", "this", "from", "into",
        "are", "was", "find", "show", "where", "when", "which", "fix", "bug", "all", "not", "can",
        "has", "get",
    ];
    let q = query.trim().to_ascii_lowercase();
    let mut out = vec![q.clone().into_bytes()];
    for w in q.split(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | ';' | '?' | '(' | ')')
    }) {
        let w = w.trim_matches(['.', ':', '!']);
        if w.len() >= 3 && w != q && !FILLER.contains(&w) && out.len() < 13 {
            out.push(w.as_bytes().to_vec());
        }
    }
    out.retain(|t| !t.is_empty());
    out
}

fn pin(doc: &mut Doc, query: &str) {
    for (n, term) in terms(query).iter().enumerate() {
        let hits: Vec<usize> = (0..doc.len())
            .filter(|&i| contains_ci(doc.lines[i], term).is_some())
            .collect();
        // A single word of a longer question that is everywhere says nothing.
        if n == 0 || hits.len() <= 20.max(doc.len() / 10) {
            hits.iter().for_each(|&i| doc.pin[i] = true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        for s in [
            "error[E0308]: mismatched",
            "TypeError: x is not a function",
            "npm ERR! code",
            "3 failed",
            "command not found",
            "FAILED tests/a.py::t",
            "1 high severity vulnerability",
            "java.lang.IllegalStateException: no",
            "exited with code 137",
            "{\"error\": \"x\"}",
            "see https://github.com/advisories/GHSA-1",
        ] {
            assert!(scan(s).0, "{s}");
        }
        for s in [
            "0 errors",
            "errors: 0",
            "found 0 vulnerabilities",
            "compiled src/error.rs",
            "Compiling thiserror v1.0.0",
            "test result: ok. 3 passed; 0 failed",
            "# fail 0",
            "exited with code 0",
            "exit the loop",
            "{\"error\": null, \"failed\":false}",
        ] {
            assert!(!scan(s).0, "{s}");
        }
    }

    #[test]
    fn templates_and_stamps() {
        assert_eq!(template("req 12 took 5ms"), template("req 99 took 7ms"));
        assert_ne!(template("GET /a 200 5"), template("GET /a 404 5"));
        assert_eq!(
            template("id 1b2c3d4e-aaaa-4bbb-8ccc-1234567890ab"),
            template("id 1b2c3d4e-1aaa-4bbb-8ccc-1234567890ab")
        );
        assert_eq!(
            &"2026-12-27 10:00:01.123 INFO x"[..23],
            "2026-12-27 10:00:01.123"
        );
        assert_eq!(stamp("2026-12-27 10:00:01.123 INFO x"), 23);
        assert_eq!(stamp("Dec 27 10:00:01 host x"), 15);
        assert_eq!(stamp("12 files"), 0);
    }
}
