//! Pure text in, shorter text out. No I/O, no clock, no randomness: the same input always gives the same output.
mod clean;
mod detect;
mod doc;
mod filters;
mod git;
mod json;
mod list;
mod signal;

use detect::Kind;
use doc::Doc;
use serde::{Deserialize, Serialize};
use tokwisp_tokens::estimate;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Safe,
    #[default]
    Balanced,
    Aggressive,
    Extreme,
    Auto,
}

impl std::str::FromStr for Mode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Ok(match s {
            "safe" => Mode::Safe,
            "balanced" => Mode::Balanced,
            "aggressive" => Mode::Aggressive,
            "extreme" => Mode::Extreme,
            "auto" => Mode::Auto,
            _ => {
                return Err(format!(
                    "unknown mode '{s}' (safe, balanced, aggressive, extreme, auto)"
                ))
            }
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Input<'a> {
    pub text: &'a str,
    /// Shell command that produced the text, if known ("npm test", "git diff HEAD~1").
    pub command: Option<&'a str>,
    pub exit_code: Option<i32>,
    pub mode: Mode,
    /// What the agent is looking for; lines that match it are kept.
    pub query: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// Stable id, e.g. "ansi", "progress", "dedupe-lines", "passed-tests", "stack-trace", "json-shape".
    pub technique: String,
    /// Estimated tokens removed by this step.
    pub tokens_saved: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub text: String,
    /// Detected shape: "test", "install", "build", "lint", "git-diff", "git-log", "git-status", "json", "log", "listing", "docker", "text", ...
    pub kind: String,
    /// The mode actually applied (never Auto).
    pub mode: Mode,
    /// True when content (not only ANSI codes, carriage-return frames or trailing blanks) was left out: the caller must store the original and add a reference.
    pub lossy: bool,
    pub omitted_lines: usize,
    pub steps: Vec<Step>,
}

/// Never panics, never returns text longer than the input.
pub fn compress(input: &Input) -> Output {
    let cleaned = clean::clean(input.text);
    // Text that already carries a TokWisp reference was compressed once: leave it alone.
    let done = cleaned
        .trim_end()
        .rsplit('\n')
        .next()
        .is_some_and(|l| l.starts_with("[TokWisp:"));
    let found = if done {
        vec![Kind::Text]
    } else {
        detect::detect(input.command, &cleaned)
    };
    let mode = if done {
        Mode::Safe
    } else {
        resolve(input, &found, cleaned.len())
    };

    let mut best = Draft {
        text: String::new(),
        lossy: false,
        omitted: 0,
        removed: vec![],
    };
    if !done {
        best = match found[0] {
            Kind::Json => json::run(&cleaned, mode, input.query),
            _ => None,
        }
        .unwrap_or_else(|| lines(input, &cleaned, &found, mode));
    }
    let before = estimate(input.text);
    let fits = |t: &str| t.len() <= input.text.len() && estimate(t) <= before;
    if done || !fits(&best.text) {
        let text = if fits(&cleaned) {
            cleaned.into_owned()
        } else {
            input.text.to_string()
        };
        best = Draft {
            text,
            lossy: false,
            omitted: 0,
            removed: vec![],
        };
    }

    let seen: usize = best.removed.iter().map(|r| r.1).sum();
    let gone = input.text.len() - best.text.len();
    if gone > seen {
        best.removed.insert(0, ("ansi", gone - seen));
    }
    Output {
        steps: share(before - estimate(&best.text), &best.removed),
        kind: found[0].name().to_string(),
        text: best.text,
        mode,
        lossy: best.lossy,
        omitted_lines: best.omitted,
    }
}

pub(crate) struct Draft {
    text: String,
    lossy: bool,
    omitted: usize,
    /// (technique, bytes removed)
    removed: Vec<(&'static str, usize)>,
}

/// Splits the measured total between the techniques by the bytes each one removed, so the steps always add up.
fn share(total: usize, removed: &[(&'static str, usize)]) -> Vec<Step> {
    let bytes: usize = removed.iter().map(|r| r.1).sum();
    let (mut done_bytes, mut done_tokens) = (0, 0);
    let mut steps = vec![];
    for (id, b) in removed {
        done_bytes += b;
        let upto = (total as u128 * done_bytes as u128 / bytes.max(1) as u128) as usize;
        if upto > done_tokens {
            steps.push(Step {
                technique: id.to_string(),
                tokens_saved: upto - done_tokens,
            });
        }
        done_tokens = upto;
    }
    steps
}

fn resolve(input: &Input, kinds: &[Kind], len: usize) -> Mode {
    if input.mode != Mode::Auto {
        return input.mode;
    }
    let failed = input.exit_code.is_some_and(|c| c != 0);
    match kinds[0] {
        Kind::Source if len < 40_000 => Mode::Safe,
        Kind::Source | Kind::Text if len < 200_000 => Mode::Balanced,
        Kind::GitDiff if len < 40_000 => Mode::Balanced,
        Kind::GitDiff | Kind::Source | Kind::Text => Mode::Aggressive,
        _ if failed && len < 200_000 => Mode::Balanced,
        _ if len < 8_000 => Mode::Balanced,
        _ if failed || len < 400_000 => Mode::Aggressive,
        _ => Mode::Extreme,
    }
}

/// Everything that works line by line: filters mark lines, `Doc::render` writes what is left and names what is not.
fn lines(input: &Input, text: &str, kinds: &[Kind], mode: Mode) -> Draft {
    let has = |k: Kind| kinds.contains(&k);
    let mut doc = Doc::new(text);
    let sections = if has(Kind::GitDiff) {
        git::sections(&doc.lines)
    } else {
        vec![]
    };
    for s in &sections {
        doc.quiet[s.start..s.end].fill(true);
    }
    let exact = has(Kind::Source);
    signal::mark(&mut doc, kinds, input.query);
    let failing = input
        .exit_code
        .map_or_else(|| doc.loud.contains(&true), |c| c != 0);
    if !exact {
        doc.blank_runs();
        doc.trim_ends();
        if mode != Mode::Safe {
            if has(Kind::Test) {
                filters::tests(&mut doc);
            }
            if [
                Kind::Install,
                Kind::Build,
                Kind::Lint,
                Kind::Test,
                Kind::Docker,
            ]
            .iter()
            .any(|k| has(*k))
            {
                filters::build(&mut doc, mode, failing);
            }
            if has(Kind::Table) {
                filters::table(&mut doc, mode);
            }
            if has(Kind::GitStatus) {
                git::status(&mut doc, mode);
            }
            if has(Kind::GitLog) {
                git::log(&mut doc, mode);
            }
            git::diff(&mut doc, &sections, mode);
            if has(Kind::Listing) {
                list::listing(&mut doc, mode, input.command.unwrap_or(""));
            }
            if has(Kind::Grep) {
                list::grep(&mut doc, mode, input.command.unwrap_or(""));
            }
            if !signal::is_quiet(kinds) {
                filters::traces(&mut doc, mode);
                if has(Kind::Log) || mode != Mode::Balanced {
                    filters::templates(&mut doc, mode, has(Kind::Log));
                }
            }
        }
        if !has(Kind::Listing) && !has(Kind::Grep) {
            filters::repeats(&mut doc);
        }
    }
    if mode != Mode::Safe {
        if exact {
            filters::source(&mut doc, mode);
        } else if !signal::is_quiet(kinds) || (has(Kind::GitLog) && sections.is_empty()) {
            filters::window(&mut doc, mode, failing);
        }
        filters::long_lines(&mut doc, mode, input.query, !sections.is_empty());
    }
    doc.render(!exact && sections.is_empty())
}
