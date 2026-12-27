//! JSON: the same data without white space, then samples of long arrays. Scalars are copied as written, never re-parsed,
//! so big numbers and escapes keep their exact form. Whatever looks like an error or stands out stays.
use crate::doc::{count, head, thousands};
use crate::signal;
use crate::{Draft, Mode};
use std::collections::{HashMap, HashSet};

#[derive(Debug, PartialEq)]
pub enum Json<'a> {
    /// Number, true, false, null, or a string with its quotes.
    Atom(&'a str),
    List(Vec<Json<'a>>),
    Map(Vec<(&'a str, Json<'a>)>),
}
use Json::*;

const DEPTH: usize = 80;

pub fn parse(text: &str) -> Option<Json<'_>> {
    let mut p = Parser {
        s: text,
        b: text.as_bytes(),
        i: 0,
    };
    let v = p.value(0)?;
    p.space();
    (p.i == p.b.len()).then_some(v)
}

struct Parser<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn space(&mut self) {
        while matches!(self.b.get(self.i), Some(b' ' | b'\n' | b'\t' | b'\r')) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let ok = self.b.get(self.i) == Some(&c);
        self.i += usize::from(ok);
        ok
    }

    fn string(&mut self) -> Option<&'a str> {
        let st = self.i;
        if !self.eat(b'"') {
            return None;
        }
        loop {
            match self.b.get(self.i)? {
                b'"' => break,
                b'\\' => self.i += 2,
                b'\n' => return None,
                _ => self.i += 1,
            }
        }
        self.i += 1;
        self.s.get(st..self.i)
    }

    fn value(&mut self, depth: usize) -> Option<Json<'a>> {
        if depth > DEPTH {
            return None;
        }
        self.space();
        match self.b.get(self.i)? {
            b'"' => self.string().map(Atom),
            b'[' => {
                self.i += 1;
                let mut v = vec![];
                if self.eat(b']') {
                    return Some(List(v));
                }
                loop {
                    v.push(self.value(depth + 1)?);
                    if !self.eat(b',') {
                        return self.eat(b']').then_some(List(v));
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut v = vec![];
                if self.eat(b'}') {
                    return Some(Map(v));
                }
                loop {
                    self.space();
                    let k = self.string()?;
                    if !self.eat(b':') {
                        return None;
                    }
                    v.push((k, self.value(depth + 1)?));
                    if !self.eat(b',') {
                        return self.eat(b'}').then_some(Map(v));
                    }
                }
            }
            _ => {
                let st = self.i;
                while self
                    .b
                    .get(self.i)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'))
                {
                    self.i += 1;
                }
                let w = &self.s[st..self.i];
                (matches!(w, "true" | "false" | "null")
                    || w.starts_with(|c: char| c == '-' || c.is_ascii_digit()))
                .then_some(Atom(w))
            }
        }
    }
}

struct Limits {
    items: usize,
    odd: usize,
    text: usize,
    keys: usize,
}

struct Writer {
    out: String,
    limits: Option<Limits>,
    terms: Vec<Vec<u8>>,
    cut: bool,
    items_cut: usize,
    text_cut: usize,
}

pub fn run(text: &str, mode: Mode, query: Option<&str>) -> Option<Draft> {
    let v = parse(text)?;
    let limits = match mode {
        Mode::Safe | Mode::Auto => None,
        Mode::Balanced => Some(Limits {
            items: 5,
            odd: 15,
            text: 500,
            keys: 60,
        }),
        Mode::Aggressive => Some(Limits {
            items: 3,
            odd: 8,
            text: 200,
            keys: 25,
        }),
        Mode::Extreme => Some(Limits {
            items: 1,
            odd: 4,
            text: 80,
            keys: 12,
        }),
    };
    let mut terms = query.map(signal::terms).unwrap_or_default();
    // A single word of a longer question that is everywhere says nothing.
    let mut n = 0;
    terms.retain(|t| {
        n += 1;
        n == 1
            || text
                .lines()
                .flat_map(|l| l.split(','))
                .filter(|p| signal::contains_ci(p, t).is_some())
                .count()
                <= 20
    });
    let mut w = Writer {
        out: String::with_capacity(text.len() / 2),
        limits,
        terms,
        cut: false,
        items_cut: 0,
        text_cut: 0,
    };
    w.value(&v, true, false);
    if text.ends_with('\n') {
        w.out.push('\n');
    }
    let gone = text.len().saturating_sub(w.out.len());
    let cut = (w.items_cut + w.text_cut).min(gone);
    let shape = w.items_cut.min(cut);
    let omitted = if w.cut {
        text.lines().count().saturating_sub(w.out.lines().count())
    } else {
        0
    };
    Some(Draft {
        lossy: w.cut,
        omitted,
        removed: vec![
            ("json-compact", gone - cut),
            ("json-shape", shape),
            ("json-text", cut - shape),
        ]
        .into_iter()
        .filter(|r| r.1 > 0)
        .collect(),
        text: w.out,
    })
}

fn name(key: &str) -> &str {
    key.trim_matches('"')
}

fn is_error_key(key: &str) -> bool {
    const PARTS: [&str; 13] = [
        "error",
        "exception",
        "fail",
        "stack",
        "trace",
        "warning",
        "vulnerab",
        "severity",
        "reason",
        "fatal",
        "cve",
        "advisor",
        "conflict",
    ];
    let k = name(key);
    PARTS
        .iter()
        .any(|p| signal::contains_ci(k, p.as_bytes()).is_some())
}

/// Null, false, 0, "", [], {} and "none" say that nothing happened.
fn is_empty(v: &Json) -> bool {
    match v {
        Atom(a) => matches!(
            *a,
            "null"
                | "false"
                | "0"
                | "\"\""
                | "\"0\""
                | "\"none\""
                | "\"None\""
                | "\"ok\""
                | "\"info\""
        ),
        List(l) => l.is_empty(),
        Map(m) => m.iter().all(|(_, v)| is_empty(v)),
    }
}

/// Something in here reports a problem.
fn is_bad(v: &Json) -> bool {
    match v {
        // A long text that mentions an error is an article, not a report.
        Atom(a) => (5..400).contains(&a.len()) && a.starts_with('"') && signal::scan(a).0,
        List(l) => l.iter().any(is_bad),
        Map(m) => m
            .iter()
            .any(|(k, v)| (is_error_key(k) && !is_empty(v)) || is_bad(v)),
    }
}

fn size(v: &Json) -> usize {
    match v {
        Atom(a) => a.len() + 1,
        List(l) => l.iter().map(size).sum::<usize>() + 2,
        Map(m) => m.iter().map(|(k, v)| k.len() + 1 + size(v)).sum::<usize>() + 2,
    }
}

impl Writer {
    fn wanted(&self, v: &Json) -> bool {
        let has = |s: &str| {
            self.terms
                .iter()
                .any(|t| signal::contains_ci(s, t).is_some())
        };
        !self.terms.is_empty()
            && match v {
                Atom(a) => has(a),
                List(l) => l.iter().any(|x| self.wanted(x)),
                Map(m) => m.iter().any(|(k, x)| has(k) || self.wanted(x)),
            }
    }

    /// `top`: one item per line, so that the text can be read and searched. `whole`: inside an error, nothing is sampled.
    fn value(&mut self, v: &Json, top: bool, whole: bool) {
        let sep = if top { ",\n" } else { "," };
        match v {
            Atom(a) => self.atom(a, whole),
            List(l) => {
                let stay = if whole {
                    vec![true; l.len()]
                } else {
                    self.sample(l)
                };
                self.out.push('[');
                let mut i = 0;
                while i < l.len() {
                    if i > 0 {
                        self.out.push_str(sep);
                    }
                    if stay[i] {
                        self.value(&l[i], false, whole);
                        i += 1;
                        continue;
                    }
                    let from = i;
                    while i < l.len() && !stay[i] {
                        i += 1;
                    }
                    self.out.push_str(&note(&l[from..i]));
                    self.cut = true;
                    self.items_cut += l[from..i].iter().map(size).sum::<usize>();
                }
                self.out.push(']');
            }
            Map(m) => {
                let stay = if whole {
                    vec![true; m.len()]
                } else {
                    self.sample_keys(m)
                };
                self.out.push('{');
                let mut gone = 0;
                let mut first = true;
                for (i, (k, v)) in m.iter().enumerate() {
                    if !stay[i] {
                        gone += 1;
                        self.items_cut += k.len() + 1 + size(v);
                        continue;
                    }
                    if !std::mem::take(&mut first) {
                        self.out.push_str(sep);
                    }
                    self.out.push_str(k);
                    self.out.push(':');
                    self.value(
                        v,
                        false,
                        whole || (is_error_key(k) && !is_empty(v)) || name(k) == "message",
                    );
                }
                if gone > 0 {
                    self.cut = true;
                    self.out
                        .push_str(&format!("{sep}\"…\":\"{}\"", count(gone, "more key")));
                }
                self.out.push('}');
            }
        }
    }

    fn atom(&mut self, a: &str, whole: bool) {
        let max = match &self.limits {
            None => usize::MAX,
            Some(_) if whole => 4000,
            Some(l) => l.text,
        };
        if !a.starts_with('"')
            || a.len() <= max.saturating_add(60)
            || (a.len() < 4000 && self.wanted(&Atom(a)))
        {
            self.out.push_str(a);
            return;
        }
        // Not inside an escape sequence: step back to before the run of backslashes, or the \uXXXX.
        let safe = |mut p: usize| {
            p = a.floor_char_boundary(p);
            let from = a.floor_char_boundary(p.saturating_sub(12));
            a[from..p].find('\\').map_or(p, |b| from + b)
        };
        let (h, t) = (safe(max * 2 / 3), safe(a.len() - max / 3));
        if t <= h {
            self.out.push_str(a);
            return;
        }
        self.out.push_str(&a[..h]);
        self.out
            .push_str(&format!("…[{} chars]…", thousands(t - h)));
        self.out.push_str(&a[t..]);
        self.cut = true;
        self.text_cut += t - h;
    }

    fn sample(&self, l: &[Json]) -> Vec<bool> {
        let Some(lim) = &self.limits else {
            return vec![true; l.len()];
        };
        // Short lists of plain values (coordinates, tags) are cheaper than a note about them.
        let plain = l.iter().all(|v| matches!(v, Atom(_)));
        let items = if plain { lim.items * 4 } else { lim.items };
        if l.len() <= items + 3 {
            return vec![true; l.len()];
        }
        let mut stay: Vec<bool> = l
            .iter()
            .enumerate()
            .map(|(i, v)| i < items || i + 1 == l.len() || is_bad(v) || self.wanted(v))
            .collect();
        let odd = odd(l);
        for i in (0..l.len()).filter(|&i| odd[i]).take(lim.odd) {
            stay[i] = true;
        }
        stay
    }

    fn sample_keys(&self, m: &[(&str, Json)]) -> Vec<bool> {
        let Some(lim) = &self.limits else {
            return vec![true; m.len()];
        };
        if m.len() <= lim.keys + 5 {
            return vec![true; m.len()];
        }
        m.iter()
            .enumerate()
            .map(|(i, (k, v))| {
                i < lim.keys
                    || is_bad(v)
                    || (is_error_key(k) && !is_empty(v))
                    || self.wanted(&Atom(k))
                    || self.wanted(v)
            })
            .collect()
    }
}

/// Items that differ from the rest: other keys, or a rare value in a field that otherwise repeats.
fn odd(l: &[Json]) -> Vec<bool> {
    let mut values: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    for v in l {
        if let Map(m) = v {
            for (k, v) in m {
                let seen = values.entry(*k).or_default();
                let v = if let Atom(a) = v { *a } else { "" };
                // Past this many the field is not a category.
                if seen.len() <= 12 || seen.contains_key(v) {
                    *seen.entry(v).or_default() += 1;
                }
            }
        }
    }
    let rare = (l.len() / 20).max(1);
    let usual: HashSet<&str> = values
        .iter()
        .filter(|(_, seen)| seen.values().sum::<usize>() >= l.len() - rare)
        .map(|(k, _)| *k)
        .collect();
    l.iter()
        .map(|v| match v {
            Map(m) => {
                let other = m.iter().any(|(k, v)| {
                    let seen = &values[k];
                    let n: usize = seen.values().sum();
                    let v = if let Atom(a) = v { *a } else { "" };
                    n <= rare
                        || (seen.len() <= 12
                            && seen.len() * 3 <= l.len()
                            && seen.get(v).is_some_and(|c| *c <= rare))
                });
                let has: HashSet<&str> = m
                    .iter()
                    .map(|p| p.0)
                    .filter(|k| usual.contains(k))
                    .collect();
                other || has.len() < usual.len()
            }
            _ => false,
        })
        .collect()
}

/// A JSON string that says how many items are missing and which ids they have.
fn note(gone: &[Json]) -> String {
    let id = |v: &Json| -> Option<(String, String)> {
        let Map(m) = v else { return None };
        ["id", "_id", "key", "uuid", "name", "slug", "path", "title"]
            .iter()
            .find_map(|want| {
                m.iter().find(|(k, _)| name(k) == *want).and_then(|(k, v)| {
                    if let Atom(a) = v {
                        Some((name(k).to_string(), a.trim_matches('"').to_string()))
                    } else {
                        None
                    }
                })
            })
    };
    let what = match (gone.first().and_then(id), gone.last().and_then(id)) {
        (Some((k, a)), Some((_, z)))
            if gone.len() > 1 && !a.contains('\\') && !z.contains('\\') =>
        {
            format!(", {k} {} … {}", head(&a, 40), head(&z, 40))
        }
        (Some((k, a)), _) if !a.contains('\\') => format!(", {k} {}", head(&a, 40)),
        _ => String::new(),
    };
    format!("\"… {}{what}\"", count(gone.len(), "more item"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_scalars_and_valid_output() {
        let text = "{ \"big\": 12345678901234567890123,\n \"e\": \"a\\u00e9\\\"\", \"l\": [ 1.0, -2e5 , null ] }";
        assert_eq!(
            run(text, Mode::Balanced, None).unwrap().text,
            "{\"big\":12345678901234567890123,\n\"e\":\"a\\u00e9\\\"\",\n\"l\":[1.0,-2e5,null]}"
        );
        for bad in [
            "{",
            "[1,]",
            "{\"a\" 1}",
            "[1] x",
            "{\"a\":\"x",
            "\"\\",
            "[tru]",
            "",
        ] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        assert!(parse(&"[".repeat(100_000)).is_none());
    }

    #[test]
    fn samples_keep_what_stands_out() {
        let rows: Vec<String> = (0..200)
            .map(|i| {
                format!(
                    "{{\"id\": {i}, \"status\": \"{}\", \"error\": {}}}",
                    if i == 77 { "paused" } else { "active" },
                    if i == 123 { "\"disk quota\"" } else { "null" }
                )
            })
            .collect();
        let text = format!("[{}]", rows.join(",\n"));
        for mode in [Mode::Balanced, Mode::Aggressive, Mode::Extreme] {
            let out = run(&text, mode, Some("id 150 \"id\":150")).unwrap();
            assert!(
                out.lossy && out.text.contains("disk quota") && out.text.contains("paused"),
                "{}",
                out.text
            );
            assert!(serde_json::from_str::<serde_json::Value>(&out.text).is_ok());
            assert!(
                out.text.len() * 8 < text.len(),
                "{mode:?} {}",
                out.text.len()
            );
        }
    }
}
