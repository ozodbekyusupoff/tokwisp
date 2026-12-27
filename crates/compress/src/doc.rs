//! The text as lines plus a verdict per line. Filters only mark; `render` writes, and says what was left out.
use crate::Draft;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    Keep,
    Blank,
    /// Still in the output, inside another line.
    Merged,
    Passed,
    PassedSuite,
    TestNoise,
    Covered,
    Progress,
    Noise,
    Deprecated,
    Package,
    Command,
    CodeFrame,
    LibFrame,
    OwnFrame,
    Similar,
    RepeatLine,
    RepeatBlock,
    Debug,
    Body,
    Row,
    Hint,
    File,
    Entry,
    Match,
    IndexLine,
    Context,
    Changed,
    Generated,
    SameAuthor,
    Trailer,
    CommitBody,
    Commit,
}

impl Why {
    /// (technique id, singular noun for the note or "" when something else already says it, one note for the whole text)
    fn info(self) -> (&'static str, &'static str, bool) {
        use Why::*;
        match self {
            Keep | Blank => ("blank-lines", "", true),
            Merged => ("group", "", true),
            Passed => ("passed-tests", "passed test", true),
            PassedSuite => ("passed-tests", "passed test file", true),
            TestNoise => ("passed-tests", "test runner line", true),
            Covered => ("passed-tests", "fully covered file", true),
            Progress => ("progress", "progress line", true),
            Noise => ("noise", "notice", true),
            Deprecated => ("noise", "deprecation warning", true),
            Package => ("packages", "more package", false),
            Command => ("progress", "compiler command", true),
            CodeFrame => ("code-frames", "source excerpt line", true),
            LibFrame => ("stack-trace", "library frame line", false),
            OwnFrame => ("stack-trace", "more frame line", false),
            Similar => ("log-template", "", true),
            RepeatLine => ("dedupe-lines", "", true),
            RepeatBlock => ("dedupe-blocks", "", true),
            Debug => ("log-level", "debug line", true),
            Body => ("window", "line", false),
            Row => ("table-rows", "", false),
            Hint => ("noise", "git hint", true),
            File => ("listing", "more file", false),
            Entry => ("listing", "", true),
            Match => ("search-limit", "more match", false),
            IndexLine => ("diff-context", "index line", true),
            Context => ("diff-context", "context line", true),
            Changed => ("diff-body", "changed line", false),
            Generated => ("generated-files", "", true),
            SameAuthor => ("git-log", "repeated author line", true),
            Trailer => ("git-log", "trailer", true),
            CommitBody => ("git-log", "commit message line", true),
            Commit => ("git-log", "", true),
        }
    }
}

pub struct Doc<'a> {
    pub lines: Vec<&'a str>,
    pub why: Vec<Why>,
    /// Diagnostics. Only an exact grammar match (`sure`) or an identical repeat may remove them.
    pub loud: Vec<bool>,
    /// Lines that match the query.
    pub pin: Vec<bool>,
    /// Lines inside a diff: words like "error" are code there.
    pub quiet: Vec<bool>,
    pub edit: HashMap<usize, (String, &'static str)>,
    pub suffix: HashMap<usize, String>,
    pub before: HashMap<usize, String>,
    pub note: HashMap<usize, String>,
    /// An edit left content out.
    pub cut: bool,
    newline: bool,
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn count(n: usize, noun: &str) -> String {
    let tail = match noun {
        _ if n == 1 => "",
        _ if noun.ends_with("ch") => "es",
        _ => "s",
    };
    format!("{} {noun}{tail}", thousands(n))
}

/// First `max` bytes at most, cut on a character boundary.
pub fn head(s: &str, max: usize) -> &str {
    &s[..s.floor_char_boundary(max)]
}

impl<'a> Doc<'a> {
    pub fn new(text: &'a str) -> Self {
        let body = text.strip_suffix('\n');
        let lines: Vec<&str> = body.unwrap_or(text).split('\n').collect();
        let n = lines.len();
        Doc {
            lines,
            why: vec![Why::Keep; n],
            loud: vec![false; n],
            pin: vec![false; n],
            quiet: vec![false; n],
            edit: HashMap::new(),
            suffix: HashMap::new(),
            before: HashMap::new(),
            note: HashMap::new(),
            cut: false,
            newline: body.is_some(),
        }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn kept(&self, i: usize) -> bool {
        self.why[i] == Why::Keep
    }

    /// Candidate for removal: diagnostics and query matches stay.
    pub fn drop(&mut self, i: usize, why: Why) {
        if !self.loud[i] {
            self.sure(i, why);
        }
    }

    /// The line's grammar proves it is not a diagnostic ("✓ throws an error").
    pub fn sure(&mut self, i: usize, why: Why) {
        if !self.pin[i] && self.kept(i) {
            self.why[i] = why;
        }
    }

    pub fn blank_runs(&mut self) {
        for i in 1..self.len() {
            if !self.quiet[i]
                && self.lines[i].trim().is_empty()
                && self.lines[i - 1].trim().is_empty()
            {
                self.why[i] = Why::Blank;
            }
        }
    }

    pub fn trim_ends(&mut self) {
        for i in 0..self.len() {
            if !self.quiet[i] {
                self.lines[i] = self.lines[i].trim_end();
            }
        }
    }

    /// Keeps the first `keep` of `idx`, drops the rest.
    pub fn limit(&mut self, idx: &[usize], keep: usize, why: Why) {
        for &i in idx.iter().skip(keep) {
            self.drop(i, why);
        }
    }

    pub fn render(mut self, squeeze: bool) -> Draft {
        const KINDS: usize = Why::Commit as usize + 1;
        // One note per reason must cost less than what it stands for.
        let mut total = [(0usize, 0usize); KINDS];
        for i in 0..self.len() {
            let t = &mut total[self.why[i] as usize];
            t.0 += 1;
            t.1 += self.lines[i].len() + 1;
        }
        for w in &mut self.why {
            let (_, noun, global) = w.info();
            if global && !noun.is_empty() && total[*w as usize].1 <= noun.len() + 12 {
                *w = Why::Keep;
            }
        }

        let mut out = String::with_capacity(self.lines.iter().map(|l| l.len() + 1).sum());
        let mut removed: Vec<(&'static str, usize)> = vec![];
        let mut add = |id: &'static str, bytes: usize| {
            if bytes > 0 {
                match removed.iter_mut().find(|r| r.0 == id) {
                    Some(r) => r.1 += bytes,
                    None => removed.push((id, bytes)),
                }
            }
        };
        let mut told = [false; KINDS];
        let mut omitted = 0;
        let mut last_blank = squeeze;
        let mut i = 0;
        while i < self.len() {
            if self.kept(i) {
                if let Some(h) = self.before.get(&i) {
                    out.push_str(h);
                    out.push('\n');
                }
                let line = self.lines[i];
                let text = self.edit.get(&i).map_or(line, |e| {
                    add(e.1, line.len().saturating_sub(e.0.len()));
                    &e.0
                });
                let blank = text.is_empty();
                if !(squeeze && blank && last_blank) {
                    out.push_str(text);
                    if let Some(s) = self.suffix.get(&i) {
                        out.push_str(s);
                    }
                    out.push('\n');
                }
                last_blank = blank;
                i += 1;
                continue;
            }
            let start = i;
            let mut here: Vec<(Why, usize, usize)> = vec![];
            while i < self.len() && !self.kept(i) {
                let w = self.why[i];
                if let Some(n) = self.note.get(&i) {
                    out.push_str(n);
                    out.push('\n');
                    last_blank = false;
                }
                let bytes = self.lines[i].len() + 1;
                match here.iter_mut().find(|h| h.0 == w) {
                    Some(h) => {
                        h.1 += 1;
                        h.2 += bytes;
                    }
                    None => here.push((w, 1, bytes)),
                }
                i += 1;
            }
            let mut parts = vec![];
            for &(w, n, _) in &here {
                let (_, noun, global) = w.info();
                if noun.is_empty() || (global && std::mem::replace(&mut told[w as usize], true)) {
                    continue;
                }
                parts.push(count(if global { total[w as usize].0 } else { n }, noun));
            }
            let note = if parts.is_empty() {
                String::new()
            } else {
                format!("… {}\n", parts.join(", "))
            };
            let local = here.iter().all(|h| !h.0.info().2);
            if local && !note.is_empty() && here.iter().map(|h| h.2).sum::<usize>() <= note.len() {
                for l in &self.lines[start..i] {
                    out.push_str(l);
                    out.push('\n');
                }
                last_blank = false;
                continue;
            }
            for (w, n, bytes) in here {
                add(w.info().0, bytes);
                if !matches!(w, Why::Blank | Why::Merged) {
                    omitted += n;
                }
            }
            if !note.is_empty() {
                out.push_str(&note);
                // A note separates as well as a blank line does.
                last_blank = true;
            }
        }
        if !self.newline {
            out.pop();
        }
        Draft {
            text: out,
            lossy: omitted > 0 || self.cut,
            omitted,
            removed,
        }
    }
}
