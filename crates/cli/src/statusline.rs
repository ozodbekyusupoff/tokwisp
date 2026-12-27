//! `tokwisp statusline`: the agent's status JSON on stdin, one line for this session on stdout.
use crate::cmd::core::*;
use serde_json::Value;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;
use tokwisp_store::{Pricing, StatusLine};

const CHAIN_TIMEOUT: Duration = Duration::from_millis(1500);
/// Set for the chained command: if it leads back here, it stops.
const GUARD: &str = "TOKWISP_STATUSLINE";

pub fn statusline(_: &[String]) -> i32 {
    if std::env::var_os(GUARD).is_some() {
        return 0;
    }
    let mut raw = Vec::new();
    let _ = std::io::stdin().take(4 << 20).read_to_end(&mut raw);
    let v: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
    let cwd = v["workspace"]["current_dir"]
        .as_str()
        .or(v["cwd"].as_str())
        .unwrap_or(".");
    // A broken file in a repository must not cost the user the status line they had before.
    let (ctx, broken) = match Ctx::at(Path::new(cwd)) {
        Ok(c) => (c, false),
        Err(_) => match Ctx::at(&tokwisp_store::home()) {
            Ok(c) => (c, true),
            Err(_) => return 0,
        },
    };
    // Only the user's own config can name a command; Config::load ignores this field in a project file.
    let before = ctx
        .cfg
        .statusline
        .chain
        .as_deref()
        .and_then(|c| chained(c, &raw))
        .unwrap_or_default();
    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|c| c.parse().ok())
        .filter(|c| *c > 0)
        .unwrap_or(120usize);
    let look = Look::from_env(&ctx.cfg.statusline);
    let numbers = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session(&ctx, &v)))
        .ok()
        .flatten();
    let state = if broken || disabled() || !ctx.cfg.enabled {
        State::Off
    } else {
        numbers.map_or(State::Ready, State::Saved)
    };
    let last_line = before
        .rsplit('\n')
        .next()
        .map_or(0, |l| clean(l).chars().count());
    let gap = if last_line == 0 { 0 } else { last_line + 3 };
    let ours = render(
        &ctx.cfg.statusline.style,
        &ctx.cfg.mode,
        &state,
        &look,
        width.saturating_sub(gap),
    );
    // Next to the previous line when both fit, below it otherwise.
    let line = match (before.is_empty(), ours) {
        (true, ours) => ours.unwrap_or_default(),
        (false, Some(o)) => format!("{before} {} {o}", look.paint("2", look.bar())),
        (false, None) => match render(
            &ctx.cfg.statusline.style,
            &ctx.cfg.mode,
            &state,
            &look,
            width,
        ) {
            Some(o) => format!("{before}\n{o}"),
            None => before,
        },
    };
    let _ = std::io::stdout().write_all(format!("{line}\n").as_bytes());
    0
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Numbers {
    percent: f64,
    net: i64,
    usd: Option<f64>,
    events: i64,
}

enum State {
    Off,
    Ready,
    Saved(Numbers),
}

fn session(ctx: &Ctx, v: &Value) -> Option<Numbers> {
    let id = v["session_id"].as_str()?;
    let s = ctx
        .store()
        .ok()?
        .session(id, &Pricing::load_or_bundled(&ctx.cfg).ok()?.0)
        .ok()?;
    let original = s["original"].as_i64()?;
    (original > 0).then(|| Numbers {
        percent: s["percent"].as_f64().unwrap_or(0.0),
        net: s["net"].as_i64().unwrap_or(0),
        usd: s["saved_usd"].as_f64(),
        events: s["events"]
            .as_array()
            .map_or_else(|| s["events"].as_i64().unwrap_or(0), |e| e.len() as i64),
    })
}

struct Look {
    ascii: bool,
    theme: String,
}

impl Look {
    fn from_env(c: &StatusLine) -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let locale = var("LC_ALL")
            .or_else(|| var("LC_CTYPE"))
            .or_else(|| var("LANG"));
        let plain_locale = locale.is_some_and(|l| l == "C" || l == "POSIX");
        let dumb = var("TERM").is_some_and(|t| t == "dumb");
        Look {
            ascii: c.ascii || plain_locale || dumb,
            theme: if var("NO_COLOR").is_some() || dumb {
                "none".into()
            } else {
                c.theme.clone()
            },
        }
    }
    fn bar(&self) -> &'static str {
        if self.ascii {
            "|"
        } else {
            "│"
        }
    }
    /// `sgr` is used as it is by the mono theme; the wisp theme has its own colours for good and bad numbers.
    fn paint(&self, sgr: &str, text: &str) -> String {
        match self.theme.as_str() {
            "none" => text.into(),
            _ => format!("\x1b[{sgr}m{text}\x1b[0m"),
        }
    }
    fn tone(&self, wisp: &str, mono: &str, text: &str) -> String {
        self.paint(if self.theme == "mono" { mono } else { wisp }, text)
    }
}

/// The widest version of the style that fits. None when not even the smallest does.
fn render(style: &str, mode: &str, state: &State, look: &Look, width: usize) -> Option<String> {
    let mark = if look.ascii { "*" } else { "◈" };
    let name = |short: bool| {
        look.tone(
            "38;5;79",
            "1",
            &if short {
                mark.to_string()
            } else {
                format!("{mark} TokWisp")
            },
        )
    };
    let versions: Vec<Vec<String>> = match state {
        State::Off => vec![
            vec![name(false), look.paint("2", "off")],
            vec![name(true), look.paint("2", "off")],
        ],
        State::Ready => vec![
            vec![name(false), look.paint("2", mode), look.paint("2", "ready")],
            vec![name(true), look.paint("2", "ready")],
        ],
        State::Saved(n) => {
            let good = n.net > 0;
            let arrow = match (look.ascii, good) {
                (false, true) => "↓ ",
                (false, false) => "↑ ",
                (true, true) => "-",
                (true, false) => "+",
            };
            let percent = look.tone(
                if good { "38;5;114" } else { "38;5;209" },
                "1",
                &format!("{arrow}{:.0}%", n.percent.abs()),
            );
            let tokens = format!(
                "{} {}",
                human(n.net.abs()),
                if good { "saved" } else { "added" }
            );
            let usd = n
                .usd
                .filter(|u| u.abs() >= 0.005)
                .map(|u| format!("~{}${:.2}", if u < 0.0 { "-" } else { "" }, u.abs()));
            let minimal = vec![name(true), percent.clone()];
            let short = vec![name(false), percent.clone(), tokens.clone()];
            let mut compact = vec![name(false), look.paint("2", mode), percent, tokens];
            compact.extend(usd);
            let mut detailed = compact.clone();
            detailed.push(look.paint("2", &format!("{} results", n.events)));
            match style {
                "minimal" => vec![minimal],
                "detailed" => vec![detailed, compact, short, minimal],
                _ => vec![compact, short, minimal],
            }
        }
    };
    let bar = format!(" {} ", look.paint("2", look.bar()));
    versions
        .iter()
        .map(|v| v.join(&bar))
        .find(|l| clean(l).chars().count() <= width)
}

pub fn human(n: i64) -> String {
    let a = n.unsigned_abs() as f64;
    let sign = if n < 0 { "-" } else { "" };
    match a {
        a if a >= 999_950.0 => format!("{sign}{:.1}M", a / 1e6),
        a if a >= 1000.0 => format!("{sign}{:.1}K", a / 1e3),
        _ => n.to_string(),
    }
}

/// Runs the status line the user had before, with the same input. Too slow or failing: nothing.
fn chained(command: &str, stdin: &[u8]) -> Option<String> {
    let mut c = Command::new(if cfg!(windows) { "cmd" } else { "sh" });
    c.args([if cfg!(windows) { "/C" } else { "-c" }, command])
        .env(GUARD, "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut child = c.spawn().ok()?;
    let (mut input, mut output) = (child.stdin.take()?, child.stdout.take()?);
    let bytes = stdin.to_vec();
    std::thread::spawn(move || {
        let _ = input.write_all(&bytes);
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = (&mut output).take(1 << 16).read_to_end(&mut out);
        let _ = tx.send(out);
    });
    let out = rx.recv_timeout(CHAIN_TIMEOUT);
    #[cfg(unix)]
    if out.is_err() {
        // SAFETY: the child leads its own process group (see above) and has not been waited for.
        unsafe { libc::killpg(child.id() as i32, libc::SIGKILL) };
    }
    if out.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let text = String::from_utf8_lossy(&out.ok()?).trim_end().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(ascii: bool, theme: &str) -> Look {
        Look {
            ascii,
            theme: theme.into(),
        }
    }
    fn saved(net: i64, percent: f64) -> State {
        State::Saved(Numbers {
            percent,
            net,
            usd: Some(0.271),
            events: 12,
        })
    }

    #[test]
    fn styles_and_widths() {
        let l = look(false, "none");
        let r = |style: &str, s: &State, w| render(style, "auto", s, &l, w);
        assert_eq!(
            r("compact", &saved(42_800, 41.2), 120).unwrap(),
            "◈ TokWisp │ auto │ ↓ 41% │ 42.8K saved │ ~$0.27"
        );
        assert_eq!(
            r("detailed", &saved(42_800, 41.2), 120).unwrap(),
            "◈ TokWisp │ auto │ ↓ 41% │ 42.8K saved │ ~$0.27 │ 12 results"
        );
        assert_eq!(
            r("minimal", &saved(42_800, 41.2), 120).unwrap(),
            "◈ │ ↓ 41%"
        );
        assert_eq!(
            r("compact", &saved(42_800, 41.2), 40).unwrap(),
            "◈ TokWisp │ ↓ 41% │ 42.8K saved"
        );
        assert_eq!(r("compact", &saved(42_800, 41.2), 12).unwrap(), "◈ │ ↓ 41%");
        assert_eq!(r("compact", &saved(42_800, 41.2), 5), None);
        assert_eq!(
            r("compact", &State::Ready, 120).unwrap(),
            "◈ TokWisp │ auto │ ready"
        );
        assert_eq!(r("compact", &State::Off, 120).unwrap(), "◈ TokWisp │ off");
        assert_eq!(
            r("compact", &saved(-1200, -3.0), 40).unwrap(),
            "◈ TokWisp │ ↑ 3% │ 1.2K added"
        );
        assert_eq!(
            render(
                "compact",
                "auto",
                &saved(950, 41.0),
                &look(true, "none"),
                120
            )
            .unwrap(),
            "* TokWisp | auto | -41% | 950 saved | ~$0.27"
        );
        assert!(
            render("compact", "auto", &State::Ready, &look(false, "wisp"), 120)
                .unwrap()
                .contains("\x1b[38;5;79m")
        );
    }

    #[test]
    fn numbers() {
        assert_eq!(
            (
                human(999).as_str(),
                human(-1500).as_str(),
                human(2_340_000).as_str()
            ),
            ("999", "-1.5K", "2.3M")
        );
        assert_eq!(human(999_960), "1.0M");
    }
}
