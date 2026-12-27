//! git status, log and diff. In safe and balanced no changed line of a diff is ever left out.
use crate::doc::{count, thousands, Doc, Why};
use crate::filters::is_declaration;
use crate::Mode;

// ---- diff ----

pub struct Section<'a> {
    pub start: usize,
    pub end: usize,
    path: &'a str,
    /// Header line and end (exclusive) of each hunk.
    hunks: Vec<(usize, usize)>,
    combined: bool,
}

const HEADERS: [&str; 14] = [
    "index ",
    "old mode",
    "new mode",
    "deleted file",
    "new file",
    "similarity",
    "dissimilarity",
    "rename ",
    "copy ",
    "--- ",
    "+++ ",
    "Binary files ",
    "mode ",
    "Only in ",
];

/// "@@ -10,5 +12,6 @@ fn x" as (10, 5, 12, 6, " fn x")
fn range(line: &str) -> Option<(usize, usize, usize, usize, &str)> {
    let (ranges, rest) = line.strip_prefix("@@ -")?.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let pair = |s: &str| -> Option<(usize, usize)> {
        let (a, n) = s.split_once(',').unwrap_or((s, "1"));
        Some((a.parse().ok()?, n.parse().ok()?))
    };
    let ((a, b), (c, d)) = (pair(old)?, pair(new)?);
    Some((a, b, c, d, rest))
}

pub fn sections<'a>(lines: &[&'a str]) -> Vec<Section<'a>> {
    let n = lines.len();
    let at = |i: usize| lines.get(i).copied().unwrap_or("");
    let mut out = vec![];
    let mut i = 0;
    while i < n {
        let l = lines[i];
        let git = l.starts_with("diff --");
        let plain =
            l.starts_with("--- ") && at(i + 1).starts_with("+++ ") && at(i + 2).starts_with("@@ ");
        if !git && !plain {
            i += 1;
            continue;
        }
        let mut s = Section {
            start: i,
            end: i,
            path: "",
            hunks: vec![],
            combined: false,
        };
        if git {
            s.path = l
                .rsplit(" b/")
                .next()
                .filter(|p| p.len() < l.len())
                .unwrap_or_else(|| l.rsplit(' ').next().unwrap_or(""));
            s.combined = l.starts_with("diff --cc") || l.starts_with("diff --combined");
            i += 1;
        } else {
            s.path = at(i + 1)[4..]
                .trim_start_matches("b/")
                .split('\t')
                .next()
                .unwrap_or("");
        }
        while i < n && HEADERS.iter().any(|h| lines[i].starts_with(h)) {
            i += 1;
        }
        if at(i) == "GIT binary patch" {
            let from = i;
            while i < n && !lines[i].starts_with("diff --") {
                i += 1;
            }
            s.hunks.push((from, i));
        }
        while i < n && lines[i].starts_with("@@") {
            let from = i;
            i += 1;
            if let Some((_, mut old, _, mut new, _)) = range(lines[from]) {
                while i < n && (old > 0 || new > 0) {
                    match lines[i].as_bytes().first() {
                        Some(b'-') => old = old.saturating_sub(1),
                        Some(b'+') => new = new.saturating_sub(1),
                        Some(b' ' | b'\r') | None => {
                            old = old.saturating_sub(1);
                            new = new.saturating_sub(1);
                        }
                        Some(b'\\') => {}
                        _ => break,
                    }
                    i += 1;
                }
            } else {
                while i < n && lines[i].starts_with([' ', '+', '-', '\\']) {
                    i += 1;
                }
            }
            if at(i).starts_with("\\ ") {
                i += 1;
            }
            s.hunks.push((from, i));
        }
        s.end = i;
        out.push(s);
    }
    out
}

/// Why nobody reads this file's diff, if so.
fn generated(path: &str, body: &[&str]) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if body.first() == Some(&"GIT binary patch") {
        return Some("binary");
    }
    if name.ends_with(".lock")
        || name.ends_with(".lockb")
        || name.ends_with("-lock.json")
        || name.ends_with("-lock.yaml")
        || matches!(name, "go.sum" | "npm-shrinkwrap.json" | "Package.resolved")
    {
        return Some("lockfile");
    }
    let parts: Vec<&str> = path.split('/').collect();
    if name.ends_with(".map")
        || name.contains(".min.")
        || name.ends_with(".snap")
        || name.contains(".pb.")
        || name.contains("_pb2")
        || name.contains(".generated.")
        || name.contains(".g.dart")
        || parts.iter().any(|p| {
            matches!(
                *p,
                "dist" | "node_modules" | "generated" | "__generated__" | "vendor"
            )
        })
    {
        return Some("generated");
    }
    body.iter().any(|l| l.len() > 5000).then_some("minified")
}

pub fn diff(doc: &mut Doc, sections: &[Section], mode: Mode) {
    for s in sections {
        for i in s.start..s.end {
            if doc.lines[i].starts_with("index ") {
                doc.drop(i, Why::IndexLine);
            }
            if doc.lines[i].starts_with("@@") || i >= s.hunks.first().map_or(s.end, |h| h.0) {
                break;
            }
        }
        if mode == Mode::Balanced {
            continue;
        }
        let (Some(first), Some(last)) = (s.hunks.first(), s.hunks.last()) else {
            continue;
        };
        let body = first.0..last.1;
        if let Some(what) = generated(s.path, &doc.lines[body.clone()]) {
            if body.len() > 6 && !doc.pin[s.start..s.end].contains(&true) {
                let of = |c: char| {
                    doc.lines[body.clone()]
                        .iter()
                        .filter(|l| l.starts_with(c))
                        .count()
                };
                let note = if what == "binary" {
                    format!("… {}: binary patch left out", s.path)
                } else {
                    format!(
                        "… {}: +{} -{} lines left out ({what} file)",
                        s.path,
                        thousands(of('+')),
                        thousands(of('-'))
                    )
                };
                doc.note.insert(body.start, note);
                doc.why[body].fill(Why::Generated);
                continue;
            }
        }
        if s.combined {
            continue;
        }
        for &(h, end) in s.hunks.iter().filter(|h| !doc.pin[h.0]).collect::<Vec<_>>() {
            trim_hunk(doc, h, end, usize::from(mode == Mode::Aggressive));
            if mode == Mode::Extreme {
                long_runs(doc, h, end);
            }
        }
    }
}

/// Less context, still a valid diff: a hunk is split where context falls out, and every part gets correct line numbers.
fn trim_hunk(doc: &mut Doc, h: usize, end: usize, around: usize) {
    let Some((old0, _, new0, _, tail)) = range(doc.lines[h]) else {
        return;
    };
    let changed = |l: &str| l.starts_with(['+', '-']);
    let n = end - h - 1;
    let mut stay = vec![false; n];
    for k in 0..n {
        let i = h + 1 + k;
        if changed(doc.lines[i]) || doc.pin[i] {
            stay[k.saturating_sub(around)..(k + around + 1).min(n)].fill(true);
        }
    }
    // "\ No newline at end of file" belongs to the line before it.
    for k in 1..n {
        if doc.lines[h + 1 + k].starts_with('\\') {
            stay[k] = stay[k - 1];
        }
    }
    // A short gap costs less than a new hunk header.
    let mut k = 0;
    while k < n {
        let from = k;
        while k < n && !stay[k] {
            k += 1;
        }
        if k - from < if from == 0 || k == n { 1 } else { 5 } {
            stay[from..k].fill(true);
        }
        k += 1;
    }
    if stay.iter().all(|s| *s) || !stay.contains(&true) {
        return;
    }
    let (mut old, mut new) = (old0, new0);
    let mut k = 0;
    let mut head = Some(h);
    while k < n {
        let from = k;
        let (o0, n0) = (old, new);
        while k < n && stay[k] == stay[from] {
            let l = doc.lines[h + 1 + k];
            if !l.starts_with('\\') {
                old += usize::from(!l.starts_with('+'));
                new += usize::from(!l.starts_with('-'));
            }
            k += 1;
        }
        if !stay[from] {
            (from..k).for_each(|x| doc.why[h + 1 + x] = Why::Context);
            continue;
        }
        let line = format!("@@ -{o0},{} +{n0},{} @@{tail}", old - o0, new - n0);
        match head.take() {
            Some(h) => {
                doc.edit.insert(h, (line, "diff-context"));
            }
            None => {
                doc.before.insert(h + 1 + from, line);
            }
        }
    }
}

/// Extreme: of a long run of added or removed lines keep the start, declarations and the end.
fn long_runs(doc: &mut Doc, h: usize, end: usize) {
    let mut i = h + 1;
    while i < end {
        let sign = doc.lines[i].as_bytes().first().copied();
        let from = i;
        while i < end && doc.lines[i].as_bytes().first().copied() == sign {
            i += 1;
        }
        if matches!(sign, Some(b'+' | b'-')) && i - from > 30 {
            for k in from + 8..i - 3 {
                if !is_declaration(doc.lines[k]) {
                    doc.drop(k, Why::Changed);
                }
            }
        }
    }
}

// ---- log ----

pub fn commit_hash(line: &str) -> Option<&str> {
    let hash = line.strip_prefix("commit ")?.split(' ').next()?;
    (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hash)
}

/// `git log --oneline`: "a1b2c3d subject"
pub fn is_short_commit(line: &str) -> bool {
    line.split_once(' ').is_some_and(|(h, s)| {
        (7..=12).contains(&h.len())
            && !s.is_empty()
            && !s.starts_with(' ')
            && h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

/// A line of `git log` that may talk about errors without being one.
pub fn is_commit_text(line: &str) -> bool {
    line.starts_with("    ")
        || line.starts_with("Author: ")
        || is_short_commit(line.trim_start_matches(['*', '|', '/', '\\', ' ']))
}

pub fn log(doc: &mut Doc, mode: Mode) {
    let (commits, body_lines) = match mode {
        Mode::Balanced => (usize::MAX, usize::MAX),
        Mode::Aggressive => (60, 3),
        _ => (20, 0),
    };
    let mut author = "";
    let (mut n, mut body, mut header) = (0, 0, false);
    let mut gone: Option<(usize, usize)> = None;
    for i in 0..doc.len() {
        if doc.quiet[i] {
            continue;
        }
        let line = doc.lines[i];
        if let Some(hash) = commit_hash(line) {
            n += 1;
            (body, header) = (0, true);
            if n <= commits && !doc.pin[i] {
                doc.edit.insert(
                    i,
                    (format!("commit {}{}", &hash[..10], &line[47..]), "git-log"),
                );
                doc.cut = true;
            } else if n > commits {
                gone = Some((gone.map_or(i, |g| g.0), n - commits));
            }
            if i > 0 && doc.lines[i - 1].is_empty() && doc.kept(i - 1) {
                doc.why[i - 1] = Why::Blank;
            }
        }
        if n == 0 {
            continue;
        }
        if n > commits {
            doc.drop(i, Why::Commit);
        } else if header && line.starts_with("Author: ") {
            if line == author {
                doc.drop(i, Why::SameAuthor);
            }
            author = line;
        } else if line.is_empty() {
            if header {
                doc.why[i] = Why::Blank;
            }
            header = false;
        } else if !header && line.starts_with("    ") {
            let t = line.trim_start();
            if [
                "Signed-off-by: ",
                "Co-authored-by: ",
                "Co-Authored-By: ",
                "Change-Id: ",
                "Reviewed-by: ",
                "Reviewed-on: ",
                "Acked-by: ",
                "Tested-by: ",
            ]
            .iter()
            .any(|p| t.starts_with(p))
            {
                doc.drop(i, Why::Trailer);
                continue;
            }
            body += 1;
            if body > 1 && body - 1 > body_lines {
                doc.drop(i, Why::CommitBody);
            }
        }
    }
    if let Some((at, n)) = gone {
        doc.note
            .insert(at, format!("… {}", count(n, "older commit")));
    }
}

// ---- status ----

/// Porcelain: " M src/a.rs", "?? b"
pub fn is_status(line: &str) -> bool {
    let b = line.as_bytes();
    let long = [
        "\tmodified:",
        "\tnew file:",
        "\tdeleted:",
        "\trenamed:",
        "\tboth ",
    ]
    .iter()
    .any(|p| line.starts_with(p));
    long || (b.len() > 3
        && b[2] == b' '
        && b[3] != b' '
        && b[..2] != *b"  "
        && b[..2].iter().all(|c| b" MADRCUT?!".contains(c)))
}

pub fn status(doc: &mut Doc, mode: Mode) {
    let max = match mode {
        Mode::Balanced => 60,
        Mode::Aggressive => 10,
        _ => 4,
    };
    // Files in a row with the same state and folder.
    let mut n = 0;
    let mut group = "";
    for i in 0..doc.len() {
        let line = doc.lines[i];
        if doc.quiet[i] {
            continue;
        }
        if line.starts_with("  (use \"git") || line.starts_with("  (commit or discard") {
            doc.drop(i, Why::Hint);
        } else if line.starts_with('\t') || is_status(line) {
            let g = line.rsplit_once('/').map_or("", |g| g.0);
            n = if g == group { n + 1 } else { 1 };
            group = g;
            if n > max {
                doc.drop(i, Why::File);
            }
        } else {
            n = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimmed_hunks_stay_valid() {
        let ctx = |a: usize, b: usize| {
            (a..b)
                .map(|i| format!(" line {i}"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let text = format!("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,20 +1,21 @@ fn f\n{}\n+new\n{}\n-old\n+other\n{}\n\\ No newline at end of file\ntail", ctx(1, 6), ctx(6, 16), ctx(17, 21));
        let mut doc = Doc::new(&text);
        let s = sections(&doc.lines);
        assert_eq!((s.len(), s[0].path, doc.lines[s[0].end]), (1, "x", "tail"));
        diff(&mut doc, &s, Mode::Aggressive);
        let out = doc.render(false).text;
        assert!(
            out.contains("@@ -5,2 +5,3 @@ fn f\n… 16 context lines\n line 5\n+new\n line 6\n"),
            "{out}"
        );
        assert!(
            out.contains("@@ -15,3 +16,3 @@ fn f\n line 15\n-old\n+other\n line 17\n"),
            "{out}"
        );
        assert!(range("@@ -99999999999999999999999 +1 @@").is_none());
    }
}
