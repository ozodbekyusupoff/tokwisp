//! What every engine command shares: argument parsing, project context, and the one place where text is shortened.
use crate::install::on_path;
use std::cell::OnceCell;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokwisp_compress::{compress, Input, Mode, Output};
use tokwisp_store::{Config, Event, Pricing, Reach, Store};
use tokwisp_tokens::estimate;

pub static START: OnceLock<Instant> = OnceLock::new();

/// Microseconds since the process started (or since the MCP call began, see mcp.rs).
pub fn elapsed_us() -> i64 {
    START.get_or_init(Instant::now).elapsed().as_micros() as i64
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// TOKWISP_DISABLE=1 turns every hook and wrapper into a pass-through.
pub fn disabled() -> bool {
    std::env::var("TOKWISP_DISABLE").is_ok_and(|v| !v.is_empty() && v != "0")
}

#[derive(Debug, Default)]
pub struct Args {
    flags: Vec<(String, Option<String>)>,
    pub rest: Vec<String>,
}

impl Args {
    /// `valued` flags take a value, `bare` flags do not, both without the dashes. Everything after `--` is positional.
    pub fn parse(args: &[String], valued: &[&str], bare: &[&str]) -> Result<Self, String> {
        Self::parse_until(args, valued, bare, false)
    }
    /// With `stop`, the first positional ends the flags (for `run`).
    pub fn parse_until(
        args: &[String],
        valued: &[&str],
        bare: &[&str],
        stop: bool,
    ) -> Result<Self, String> {
        let mut out = Args::default();
        let mut i = 0;
        while i < args.len() {
            let a = &args[i];
            i += 1;
            if a == "--" {
                out.rest.extend_from_slice(&args[i..]);
                break;
            }
            let Some(flag) = a.strip_prefix("--") else {
                out.rest.push(a.clone());
                if stop {
                    out.rest.extend_from_slice(&args[i..]);
                    break;
                }
                continue;
            };
            let (name, inline) = match flag.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (flag, None),
            };
            if valued.contains(&name) {
                let value = match inline {
                    Some(v) => v,
                    None => {
                        i += 1;
                        args.get(i - 1)
                            .cloned()
                            .ok_or_else(|| format!("--{name} needs a value"))?
                    }
                };
                out.flags.push((name.into(), Some(value)));
            } else if bare.contains(&name) && inline.is_none() {
                out.flags.push((name.into(), None));
            } else {
                return Err(format!("unknown option --{name}"));
            }
        }
        Ok(out)
    }
    pub fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }
    pub fn get(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }
    pub fn number(&self, name: &str) -> Result<Option<usize>, String> {
        self.get(name)
            .map(|v| {
                v.parse()
                    .map_err(|_| format!("--{name} needs a number, not '{v}'"))
            })
            .transpose()
    }
}

/// Config, project and a store that is only opened when something needs it.
pub struct Ctx {
    pub cfg: Config,
    pub root: PathBuf,
    pub project: String,
    store: OnceCell<Result<Store, String>>,
}

impl Ctx {
    pub fn at(cwd: &Path) -> Result<Self, String> {
        let root = tokwisp_store::project_root(cwd);
        Ok(Ctx {
            cfg: Config::load(Some(&root))?,
            project: tokwisp_store::project_id(cwd),
            root,
            store: OnceCell::new(),
        })
    }
    pub fn here() -> Result<Self, String> {
        Self::at(&std::env::current_dir().map_err(|e| format!("current directory: {e}"))?)
    }
    pub fn store(&self) -> Result<&Store, String> {
        self.store
            .get_or_init(Store::open)
            .as_ref()
            .map_err(Clone::clone)
    }
    /// The configured mode; `extreme` needs its opt-in, otherwise it means aggressive.
    pub fn mode(&self, flag: Option<&str>) -> Result<Mode, String> {
        let mode = flag.unwrap_or(&self.cfg.mode).parse()?;
        Ok(if mode == Mode::Extreme && !self.cfg.extreme_opt_in {
            Mode::Aggressive
        } else {
            mode
        })
    }
    /// Does any word of the command name an excluded program? `cd x && vault read` and `sudo vault` count,
    /// because an excluded program often prints what must not be stored. So does `grep vault f`: that only costs savings.
    pub fn excluded(&self, command: &str) -> bool {
        !self.cfg.exclude.is_empty()
            && shell_words(command).any(|w| self.cfg.exclude.iter().any(|e| e == w || e == base(w)))
    }
}

/// Rough words of a shell line, also inside quotes, groups and substitutions.
pub fn shell_words(command: &str) -> impl Iterator<Item = &str> {
    command
        .split(|c: char| c.is_whitespace() || "|&;()<>{}'\"`$".contains(c))
        .filter(|w| !w.is_empty())
}

/// File name of a program path: "/usr/bin/git" is "git".
pub fn base(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

pub struct Shrunk {
    /// Shorter text, with the marker line when something was left out.
    pub text: String,
    pub output: Output,
    pub reference: Option<String>,
    pub original: usize,
    pub optimized: usize,
    pub overhead: usize,
}

pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What to type to start this very program: `tw` or `tokwisp` if that is what PATH finds, else its full path.
pub fn me() -> &'static str {
    static ME: OnceLock<String> = OnceLock::new();
    ME.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else {
            return "tokwisp".into();
        };
        let real = exe.canonicalize().unwrap_or_else(|_| exe.clone());
        let size = |p: &Path| p.metadata().ok().map(|m| m.len());
        let same = |p: &PathBuf| {
            p.canonicalize().is_ok_and(|p| {
                // Where links are not possible, `tw` is a copy next to the program.
                p == real || (p.parent() == real.parent() && size(&p) == size(&real))
            })
        };
        let named = ["tw", "tokwisp"]
            .into_iter()
            .find(|n| on_path(n).first().is_some_and(same));
        named.map_or_else(|| super::wrap::quote(&shell_path(&exe)), Into::into)
    })
}

/// With `/` on Windows too, so that neither Git Bash nor PowerShell needs quotes for a plain path.
pub fn shell_path(p: &Path) -> String {
    let p = p.to_string_lossy();
    if cfg!(windows) {
        p.replace('\\', "/")
    } else {
        p.into_owned()
    }
}

pub fn marker(omitted: usize, total: usize, reference: &str) -> String {
    marker_for(me(), omitted, total, reference)
}

pub fn marker_for(program: &str, omitted: usize, total: usize, reference: &str) -> String {
    let what = match omitted {
        0 => "parts of long lines".to_string(),
        n => format!("{} of {} lines", thousands(n), thousands(total.max(n))),
    };
    format!("[TokWisp: {what} left out · full text: {program} expand {reference}]")
}

/// True for text TokWisp already shortened.
pub fn marked(text: &str) -> bool {
    text.lines().any(|l| l.starts_with("[TokWisp: "))
}

/// Shortens `input.text`. None means "send the original": too small, already done, nothing gained after the marker line,
/// the command is excluded, or the original could not be stored.
pub fn shrink(ctx: &Ctx, input: &Input, min_tokens: usize) -> Option<Shrunk> {
    let original = estimate(input.text);
    if original < min_tokens || marked(input.text) || input.command.is_some_and(|c| ctx.excluded(c))
    {
        return None;
    }
    let output = compress(input);
    if output.text.len() >= input.text.len() {
        return None;
    }
    let optimized = estimate(&output.text);
    let mut text = output.text.clone();
    let (mut reference, mut overhead) = (None, 0);
    if output.lossy {
        // Do not write to the store when the marker line would eat the gain anyway.
        if optimized + estimate(&marker(1000, 1000, "tw_0000000000")) >= original {
            return None;
        }
        let r = ctx
            .store()
            .ok()?
            .put(&ctx.project, input.text, &ctx.cfg)
            .ok()?;
        let line = marker(output.omitted_lines, input.text.lines().count(), &r);
        overhead = estimate(&line);
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&line);
        reference = Some(r);
    }
    (optimized + overhead < original).then_some(Shrunk {
        text,
        output,
        reference,
        original,
        optimized,
        overhead,
    })
}

/// Prices for a command that prints numbers: an unusable override is named on stderr and costs nothing else.
pub fn pricing(cfg: &Config) -> Result<Pricing, String> {
    let (p, note) = Pricing::load_or_bundled(cfg)?;
    if let Some(note) = note {
        eprintln!("tokwisp: {note}");
    }
    Ok(p)
}

/// Who asked: goes into the event.
#[derive(Clone, Debug, Default)]
pub struct Caller {
    pub agent: String,
    pub session: String,
    pub model: Option<String>,
}

pub fn event(ctx: &Ctx, who: &Caller, source: &str, tool: String, reach: Option<Reach>) -> Event {
    Event {
        ts: now_ms(),
        session: who.session.clone(),
        project: ctx.project.clone(),
        agent: who.agent.clone(),
        model: who.model.clone(),
        source: source.into(),
        tool,
        mode: ctx.cfg.mode.clone(),
        reach,
        method: "estimate".into(),
        latency_us: elapsed_us(),
        ..Event::default()
    }
}

/// Fills an event from a result; `original` may be lower than the full text when the agent would have cut it itself.
pub fn filled(mut e: Event, s: &Shrunk, original: usize) -> Event {
    e.kind = s.output.kind.clone();
    e.mode = mode_name(s.output.mode).into();
    e.original_tokens = original as i64;
    e.optimized_tokens = s.optimized as i64;
    e.overhead_tokens = s.overhead as i64;
    e.reference = s.reference.clone();
    for step in &s.output.steps {
        *e.techniques.entry(step.technique.clone()).or_default() += step.tokens_saved as i64;
    }
    e
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Safe => "safe",
        Mode::Balanced => "balanced",
        Mode::Aggressive => "aggressive",
        Mode::Extreme => "extreme",
        Mode::Auto => "auto",
    }
}

/// "Bash:npm test". Only the program and a plain subcommand: arguments can hold secrets.
pub fn label(words: &[String]) -> String {
    const WITH_SUBCOMMAND: &[&str] = &[
        "git",
        "npm",
        "pnpm",
        "yarn",
        "bun",
        "npx",
        "bunx",
        "cargo",
        "go",
        "docker",
        "kubectl",
        "gh",
        "pip",
        "pip3",
        "uv",
        "poetry",
        "dotnet",
        "swift",
        "make",
        "mvn",
        "gradle",
        "gradlew",
        "composer",
        "bundle",
        "brew",
        "apt",
        "terraform",
    ];
    let words: Vec<&String> = words.iter().skip_while(|w| is_assignment(w)).collect();
    let Some(first) = words.first() else {
        return "Bash".into();
    };
    let name: String = base(first)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_.+".contains(*c))
        .take(24)
        .collect();
    let plain = |w: &&&String| {
        !w.is_empty()
            && w.len() <= 20
            && w.chars()
                .all(|c| c.is_ascii_lowercase() || c == '-' || c == ':')
            && !w.starts_with('-')
    };
    let mut out = format!("Bash:{name}");
    if WITH_SUBCOMMAND.contains(&name.as_str()) {
        if let Some(sub) = words.get(1).filter(plain) {
            out.push(' ');
            out.push_str(sub);
            if sub.as_str() == "run" || sub.as_str() == "exec" {
                if let Some(script) = words.get(2).filter(plain) {
                    out.push(' ');
                    out.push_str(script);
                }
            }
        }
    }
    out
}

/// NAME=value in front of a command.
pub fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(n, _)| {
        !n.is_empty()
            && !n.starts_with(|c: char| c.is_ascii_digit())
            && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// For text of unknown origin shown on a terminal: no escape sequences, control or direction-override characters.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.peek() {
                Some('[') => {
                    chars.next();
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '_' | '^' | 'X') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' | '\t' => out.push(c),
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Part of a stored text: a line range, lines that contain a string (numbered), the head or the tail.
pub fn slice(
    text: &str,
    lines: Option<&str>,
    grep: Option<&str>,
    head: Option<usize>,
    tail: Option<usize>,
) -> Result<String, String> {
    let all: Vec<&str> = text.lines().collect();
    let (from, to) = match lines {
        Some(r) => range(r)?,
        None => (1, all.len()),
    };
    if from > all.len() && lines.is_some() {
        return Err(format!("only {} lines", all.len()));
    }
    let mut picked: Vec<(usize, &str)> = all
        .iter()
        .enumerate()
        .map(|(i, l)| (i + 1, *l))
        .filter(|(n, _)| (from..=to).contains(n))
        .collect();
    if let Some(g) = grep {
        let g = g.to_lowercase();
        picked.retain(|(_, l)| l.to_lowercase().contains(&g));
    }
    if let Some(n) = head {
        picked.truncate(n);
    }
    if let Some(n) = tail {
        picked.drain(..picked.len().saturating_sub(n));
    }
    Ok(picked
        .iter()
        .map(|(n, l)| match grep {
            Some(_) => format!("{n}:{l}\n"),
            None => format!("{l}\n"),
        })
        .collect())
}

/// "10-20", "10-" or "10".
pub fn range(r: &str) -> Result<(usize, usize), String> {
    let bad = || format!("'{r}' is not a line range such as 10-40");
    let (a, b) = match r.split_once('-') {
        Some((a, "")) => (a, usize::MAX),
        Some((a, b)) => (a, b.trim().parse().map_err(|_| bad())?),
        None => (r, r.trim().parse().map_err(|_| bad())?),
    };
    let a: usize = a.trim().parse().map_err(|_| bad())?;
    if a == 0 || b < a {
        return Err(bad());
    }
    Ok((a, b))
}

/// Records what it costs to hand an original back. It belongs to the session that shortened the text, when that is known.
pub fn record_expansion(ctx: &Ctx, reference: &str, tokens: usize) {
    let Ok(store) = ctx.store() else { return };
    let filter = tokwisp_store::Filter {
        project: Some(ctx.project.clone()),
        ..Default::default()
    };
    let who = store
        .events(&filter, 1000)
        .ok()
        .and_then(|ev| {
            ev.into_iter()
                .find(|e| e.reference.as_deref() == Some(reference))
        })
        .map(|e| Caller {
            agent: e.agent,
            session: e.session,
            model: e.model,
        })
        .unwrap_or_else(cli_caller);
    // What an agent's session shortened and now asks back through a pipe goes to its model.
    let reach = if who.agent == "cli" || std::io::stdout().is_terminal() {
        Reach::Printed
    } else {
        Reach::Model
    };
    let mut e = event(ctx, &who, "expand", "expand".into(), Some(reach));
    e.kind = "expand".into();
    e.overhead_tokens = tokens as i64;
    e.reference = Some(reference.into());
    let _ = store.add_event(&e);
}

/// A person or script at a shell, not a known agent session.
pub fn cli_caller() -> Caller {
    Caller {
        agent: "cli".into(),
        session: "cli".into(),
        model: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn arguments() {
        let a = Args::parse(
            &v(&["x", "--limit=3", "--json", "--", "--y"]),
            &["limit"],
            &["json"],
        )
        .unwrap();
        assert_eq!((a.number("limit").unwrap(), a.has("json")), (Some(3), true));
        assert_eq!(a.rest, v(&["x", "--y"]));
        assert!(Args::parse(&v(&["--nope"]), &[], &[]).is_err());
        assert!(Args::parse(&v(&["--limit"]), &["limit"], &[]).is_err());
        let a = Args::parse_until(
            &v(&["--mode", "safe", "ls", "--json"]),
            &["mode"],
            &[],
            true,
        )
        .unwrap();
        assert_eq!(a.rest, v(&["ls", "--json"]));
    }

    #[test]
    fn labels_hold_no_arguments() {
        assert_eq!(
            label(&v(&["CI=1", "/usr/bin/npm", "run", "test:unit"])),
            "Bash:npm run test:unit"
        );
        assert_eq!(label(&v(&["curl", "https://u:p@h"])), "Bash:curl");
        assert_eq!(label(&v(&["gh", "--token=abc"])), "Bash:gh");
        assert_eq!(label(&[]), "Bash");
    }

    #[test]
    fn escape_sequences_are_dropped() {
        assert_eq!(
            clean("a\x1b[31mb\x1b]0;evil\x07c\x1b]8;;http://x\x1b\\d\r\u{202e}e\n"),
            "abcde\n"
        );
    }

    #[test]
    fn slices() {
        let t = "a\nB1\nc\nb2\n";
        assert_eq!(slice(t, Some("2-3"), None, None, None).unwrap(), "B1\nc\n");
        assert_eq!(
            slice(t, None, Some("b"), None, None).unwrap(),
            "2:B1\n4:b2\n"
        );
        assert_eq!(slice(t, None, None, None, Some(1)).unwrap(), "b2\n");
        assert_eq!(slice(t, Some("3-"), None, Some(1), None).unwrap(), "c\n");
        for bad in ["0-2", "3-2", "x", "-4", "9-10"] {
            assert!(slice(t, Some(bad), None, None, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn marker_line() {
        assert_eq!(
            marker_for("tw", 1204, 1248, "tw_7k2m9qx4ab"),
            "[TokWisp: 1,204 of 1,248 lines left out · full text: tw expand tw_7k2m9qx4ab]"
        );
    }
}
