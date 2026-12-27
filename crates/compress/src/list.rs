//! File listings and search results: every name stays, the repeated part of the path is written once.
use crate::doc::{count, thousands, Doc, Why};
use crate::signal::is_note;
use crate::Mode;
use std::collections::{HashMap, HashSet};

const JUNK: [&str; 16] = [
    "node_modules",
    ".git",
    "__pycache__",
    ".venv",
    "venv",
    "target",
    ".next",
    ".cache",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    "site-packages",
    ".tox",
    ".gradle",
    ".turbo",
    ".nuxt",
];

pub fn is_path(line: &str) -> bool {
    line.contains('/')
        && !line.contains([':', '\t', '(', '='])
        && !line.contains("  ")
        && !line.starts_with(' ')
        && line.split(' ').count() < 4
}

/// `ls -l`: (name with "->" target, size, type character, is executable)
fn long_row(line: &str) -> Option<(&str, &str, char, bool)> {
    let b = line.as_bytes();
    if b.len() < 20
        || !matches!(b[0], b'-' | b'd' | b'l' | b'p' | b's' | b'c' | b'b')
        || !b[1..10].iter().all(|c| b"rwxsStT-".contains(c))
    {
        return None;
    }
    let mut rest = line;
    let mut field = || {
        let t = rest.trim_start();
        let (f, r) = t.split_at(t.find(' ')?);
        rest = r;
        Some(f)
    };
    let (_, _, _, _, size, date) = (field()?, field()?, field()?, field()?, field()?, field()?);
    // "2026-12-27 10:00" or "Dec 27 10:00"
    field()?;
    if !date.contains('-') {
        field()?;
    }
    let name = rest.strip_prefix(' ')?;
    (!name.is_empty() && size.starts_with(|c: char| c.is_ascii_digit())).then_some((
        name,
        size,
        b[0] as char,
        b[3] == b'x',
    ))
}

pub fn is_long(line: &str) -> bool {
    long_row(line).is_some()
}

/// A name in a listing, which may well be called "error handling.md".
pub fn is_entry(line: &str) -> bool {
    !line.contains(' ') || is_path(line) || is_long(line) || line.contains("── ")
}

fn junk_end(path: &str, command: &str) -> Option<usize> {
    let mut at = 0;
    for part in path.split('/') {
        if JUNK.contains(&part) && !command.contains(part) {
            return Some(at + part.len());
        }
        at += part.len() + 1;
    }
    None
}

pub fn listing(doc: &mut Doc, mode: Mode, command: &str) {
    let max = match mode {
        Mode::Balanced => usize::MAX,
        Mode::Aggressive => 40,
        _ => 10,
    };
    let rows = (0..doc.len()).filter(|&i| is_long(doc.lines[i])).count();
    let tree = doc.lines.iter().filter(|l| l.contains("── ")).count();
    // Paths inside a diff are not entries.
    if doc.quiet.contains(&true) || doc.lines.iter().any(|l| is_note(l)) {
        return;
    }
    if tree > 5 {
        return trees(doc, mode, command);
    }
    if doc.lines.iter().any(|l| is_section(l)) {
        ls_recursive(doc, max, command);
    } else if rows == 0 {
        paths(doc, max, command);
    }
    if rows > if mode == Mode::Balanced { 30 } else { 8 } {
        let mut first = None;
        for i in 0..doc.len() {
            if doc.lines[i].starts_with("total ") {
                doc.sure(i, Why::Merged);
            } else if let (true, Some((name, size, kind, exec))) = (
                doc.kept(i) && !doc.edit.contains_key(&i),
                long_row(doc.lines[i]),
            ) {
                if matches!(name, "." | "..") {
                    doc.sure(i, Why::Merged);
                    continue;
                }
                let new = match kind {
                    'd' => format!("{name}/"),
                    '-' => format!("{name}{} {size}", if exec { "*" } else { "" }),
                    _ => name.to_string(),
                };
                first.get_or_insert(i);
                doc.edit.insert(i, (new, "listing"));
            }
        }
        if let Some(i) = first {
            doc.before.insert(
                i,
                "… name and size only (permissions, owner, date left out)".into(),
            );
            doc.cut = true;
        }
    }
    // Plain `ls` in one huge folder.
    if mode != Mode::Balanced {
        let idx: Vec<usize> = (0..doc.len())
            .filter(|&i| doc.kept(i) && !doc.edit.contains_key(&i))
            .collect();
        if idx.len() > max * 5 {
            doc.limit(&idx, max * 4, Why::File);
        }
        let long: Vec<usize> = (0..doc.len())
            .filter(|&i| doc.kept(i) && is_long(doc.lines[i]))
            .collect();
        if long.len() > max * 5 {
            doc.limit(&long, max * 4, Why::File);
        }
    }
}

fn quoted(name: &str) -> String {
    if name.contains(' ') {
        format!("\"{name}\"")
    } else {
        name.to_string()
    }
}

/// "a.rs b.rs (+12 more: 10 .rs, 2 .md)"
fn names(all: &[&str], keep: usize, pinned: &HashSet<&str>) -> (String, usize) {
    let mut out: Vec<String> = vec![];
    let mut rest: Vec<&str> = vec![];
    for (n, name) in all.iter().enumerate() {
        if n < keep || pinned.contains(name) {
            out.push(quoted(name));
        } else {
            rest.push(name);
        }
    }
    let wrap = |words: Vec<String>| {
        // Lines of a readable length, which a second pass will not cut either.
        let (mut text, mut width) = (String::new(), 0);
        for w in words {
            if width > 0 {
                text.push_str(if width > 200 { "\n  " } else { " " });
                width = if width > 200 { 0 } else { width };
            }
            width += w.len() + 1;
            text += &w;
        }
        text
    };
    if rest.is_empty() {
        return (wrap(out), 0);
    }
    let mut kinds: Vec<(&str, usize)> = vec![];
    for name in &rest {
        let ext = name
            .rfind('.')
            .filter(|p| *p > 0)
            .map_or("without extension", |p| &name[p..]);
        match kinds.iter().position(|k| k.0 == ext) {
            Some(k) => kinds[k].1 += 1,
            None if kinds.len() < 20 => kinds.push((ext, 1)),
            None => {}
        }
    }
    kinds.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let kinds: Vec<String> = kinds
        .iter()
        .take(3)
        .map(|(e, n)| format!("{n} {e}"))
        .collect();
    out.push(format!(
        "(… {} more: {})",
        thousands(rest.len()),
        kinds.join(", ")
    ));
    (wrap(out), rest.len())
}

/// `find`, `git ls-files`, `rg -l`: one path per line.
fn paths(doc: &mut Doc, max: usize, command: &str) {
    let idx: Vec<usize> = (0..doc.len())
        .filter(|&i| doc.kept(i) && !doc.loud[i] && is_path(doc.lines[i]))
        .collect();
    if idx.len() < 8 {
        return;
    }
    let mut junk: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut dirs: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut order = vec![];
    for &i in &idx {
        let path = doc.lines[i];
        if let Some(e) = junk_end(path, command) {
            junk.entry(&path[..e]).or_default().push(i);
            continue;
        }
        let dir = path
            .trim_end_matches('/')
            .rsplit_once('/')
            .map_or("", |p| p.0);
        let group = dirs.entry(dir).or_default();
        if group.is_empty() {
            order.push(dir);
        }
        group.push(i);
    }
    for (dir, mut all) in junk {
        all.retain(|&i| !doc.pin[i]);
        if all.len() > 2 {
            all.iter().skip(1).for_each(|&i| doc.why[i] = Why::Entry);
            doc.edit.insert(
                all[0],
                (
                    format!("{dir}/ (… {} left out)", count(all.len() - 1, "path")),
                    "listing",
                ),
            );
        }
    }
    let mut shown = 0;
    let limit = if max == usize::MAX { max } else { max * 5 };
    let mut deep = (0, 0, 0);
    for dir in order {
        let group = &dirs[dir];
        shown += 1;
        if shown > limit && !group.iter().any(|&i| doc.pin[i]) {
            if deep.0 == 0 {
                deep.2 = group[0];
            }
            deep = (deep.0 + 1, deep.1 + group.len(), deep.2);
            group.iter().for_each(|&i| doc.why[i] = Why::Entry);
            continue;
        }
        if group.len() < 2 {
            continue;
        }
        let cut = if dir.is_empty() { 0 } else { dir.len() + 1 };
        // A folder that has its own group is implied by it.
        let all: Vec<&str> = group
            .iter()
            .map(|&i| doc.lines[i])
            .filter(|p| !dirs.contains_key(p.trim_end_matches('/')))
            .map(|p| &p[cut..])
            .collect();
        let pinned: HashSet<&str> = group
            .iter()
            .filter(|&&i| doc.pin[i])
            .map(|&i| &doc.lines[i][cut..])
            .collect();
        let (text, gone) = names(&all, max, &pinned);
        let head = if dir.is_empty() {
            ".".into()
        } else {
            quoted(dir)
        };
        doc.edit
            .insert(group[0], (format!("{head}/: {text}"), "listing"));
        group.iter().skip(1).for_each(|&i| doc.why[i] = Why::Merged);
        doc.cut |= gone > 0;
    }
    if deep.0 > 0 {
        doc.note.insert(
            deep.2,
            format!(
                "… {} in {} left out",
                count(deep.1, "path"),
                count(deep.0, "more folder")
            ),
        );
    }
}

pub fn is_section(line: &str) -> bool {
    line.len() > 1 && line.ends_with(':') && !line.contains(' ') && line.contains(['/', '.'])
}

/// `ls -R`: "dir:" and its names on one line.
fn ls_recursive(doc: &mut Doc, max: usize, command: &str) {
    let mut i = 0;
    while i < doc.len() {
        if !is_section(doc.lines[i]) {
            i += 1;
            continue;
        }
        let head = i;
        let dir = doc.lines[i].trim_end_matches(':');
        i += 1;
        while i < doc.len() && !doc.lines[i].is_empty() {
            i += 1;
        }
        let body = head + 1..i;
        if junk_end(dir, command).is_some() && !doc.pin[head..i].contains(&true) {
            doc.why[head..i].fill(Why::Entry);
            doc.why.get_mut(i).into_iter().for_each(|w| *w = Why::Blank);
            if junk_end(dir, command) == Some(dir.len()) {
                doc.note.insert(head, format!("… {dir}/ left out"));
            }
            continue;
        }
        if body.is_empty() || body.clone().any(|k| is_long(doc.lines[k]) || doc.loud[k]) {
            continue;
        }
        let all: Vec<&str> = doc.lines[body.clone()].to_vec();
        let pinned = body
            .clone()
            .filter(|&k| doc.pin[k])
            .map(|k| doc.lines[k])
            .collect();
        let (text, gone) = names(&all, max, &pinned);
        doc.edit.insert(head, (format!("{dir}: {text}"), "listing"));
        doc.why[body].fill(Why::Merged);
        doc.cut |= gone > 0;
        if i < doc.len() {
            doc.why[i] = Why::Blank;
        }
    }
}

fn trees(doc: &mut Doc, mode: Mode, command: &str) {
    let depth = |l: &str| l.find("── ").map_or(0, |p| l[..p].chars().count() + 1);
    let mut i = 0;
    while i < doc.len() {
        let line = doc.lines[i];
        let d = depth(line);
        let name = line
            .rsplit("── ")
            .next()
            .unwrap_or("")
            .trim_end_matches('/');
        i += 1;
        if d == 0 || junk_end(name, command).is_none() {
            continue;
        }
        let from = i;
        while i < doc.len() && depth(doc.lines[i]) > d {
            i += 1;
        }
        if i - from > 1 && !doc.pin[from..i].contains(&true) {
            doc.why[from..i].fill(Why::Entry);
            doc.edit.insert(
                from - 1,
                (
                    format!("{line} (… {} left out)", count(i - from, "path")),
                    "listing",
                ),
            );
        }
    }
    let max = match mode {
        Mode::Balanced => 600,
        Mode::Aggressive => 150,
        _ => 50,
    };
    let idx: Vec<usize> = (0..doc.len())
        .filter(|&i| doc.kept(i) && depth(doc.lines[i]) > 0)
        .collect();
    doc.limit(&idx, max, Why::File);
}

// ---- search results ----

/// "src/a.rs:12:text" or "src/a.rs:text": the length of the path.
pub fn hit(line: &str) -> Option<usize> {
    let p = line.find(':')?;
    let path = &line[..p];
    let numbered = line[p + 1..]
        .split(':')
        .next()
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let ok = !path.is_empty()
        && !path.contains([' ', '\t', '"', '(', '{'])
        && path.contains(['.', '/'])
        && !line[p..].starts_with("://")
        && (numbered || path.contains('/'))
        && !path.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    ok.then_some(p)
}

pub fn grep(doc: &mut Doc, mode: Mode, command: &str) {
    let (per_file, files) = match mode {
        Mode::Balanced => (60, usize::MAX),
        Mode::Aggressive => (12, 80),
        _ => (4, 25),
    };
    if doc.quiet.contains(&true) {
        return;
    }
    let hits = doc.lines.iter().filter(|l| hit(l).is_some()).count();
    let filled = doc.lines.iter().filter(|l| !l.is_empty()).count();
    if hits * 2 < filled {
        // `rg -l`, `grep -l`
        if doc.lines.iter().filter(|l| is_path(l)).count() * 5 >= filled * 4 {
            paths(doc, per_file, command);
        }
        return;
    }
    let mut n_files = 0;
    let mut i = 0;
    let mut gone: Option<(usize, usize, usize)> = None;
    while i < doc.len() {
        let Some(p) = hit(doc.lines[i]).filter(|_| !doc.loud[i]) else {
            i += 1;
            continue;
        };
        let path = &doc.lines[i][..p];
        let from = i;
        // Context lines are "path-12-text"
        while i < doc.len()
            && doc.lines[i].get(..p) == Some(path)
            && (doc.lines[i].as_bytes().get(p) == Some(&b':') || is_context(doc.lines[i], p))
        {
            i += 1;
        }
        n_files += 1;
        if n_files > files && !doc.pin[from..i].contains(&true) {
            let g = gone.get_or_insert((from, 0, 0));
            g.1 += i - from;
            g.2 += 1;
            doc.why[from..i].fill(Why::Entry);
            continue;
        }
        if i - from < 2 {
            continue;
        }
        let idx: Vec<usize> = (from..i).collect();
        doc.limit(&idx, per_file, Why::Match);
        doc.before.insert(from, path.to_string());
        for k in idx {
            doc.edit
                .insert(k, (doc.lines[k][p + 1..].to_string(), "group"));
        }
    }
    if let Some((at, lines, files)) = gone {
        doc.note.insert(
            at,
            format!(
                "… {} in {} left out",
                count(lines, "match"),
                count(files, "more file")
            ),
        );
    }
}

/// "path-12-text" or "path-text", but not a hit in another file whose name starts with this path.
fn is_context(line: &str, p: usize) -> bool {
    line[p..].strip_prefix('-').is_some_and(|rest| {
        rest.trim_start_matches(|c: char| c.is_ascii_digit())
            .starts_with('-')
            && rest.starts_with(|c: char| c.is_ascii_digit())
            || hit(line).is_none()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes() {
        assert_eq!(
            long_row("-rwxr-xr-x@  1 dev  staff   1234 Dec 27 10:00 my file.sh"),
            Some(("my file.sh", "1234", '-', true))
        );
        assert_eq!(
            long_row("drwxr-xr-x 2 dev dev 4096 2026-12-27 10:00 src"),
            Some(("src", "4096", 'd', true))
        );
        assert_eq!(hit("src/a.rs:12:let x"), Some(8));
        assert_eq!(hit("http://x.y/z"), None);
        assert_eq!(hit("12:30:01 started"), None);
        assert_eq!(
            names(
                &["a.rs", "b.rs", "c d.rs", "e.md"],
                1,
                &HashSet::from(["c d.rs"])
            )
            .0,
            "a.rs \"c d.rs\" (… 2 more: 1 .md, 1 .rs)"
        );
    }
}
