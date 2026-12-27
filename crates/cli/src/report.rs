//! `stats` and `report`: what was saved, what it cost, and how sure each number is.
use crate::cmd::core::*;
use crate::statusline::human;
use serde_json::Value;
use std::fmt::Write;
use tokwisp_store::Filter;

pub fn stats(args: &[String]) -> Result<i32, String> {
    // `--project` alone means this one.
    let mut args = args.to_vec();
    if let Some(i) = args.iter().position(|a| a == "--project") {
        if args.get(i + 1).is_none_or(|n| n.starts_with("--")) {
            args[i] = format!("--project={}", Ctx::here()?.project);
        }
    }
    let a = Args::parse(
        &args,
        &["project", "session"],
        &["today", "week", "month", "all", "cost", "json"],
    )?;
    if let Some(extra) = a.rest.first() {
        return Err(format!("unexpected argument {extra}"));
    }
    const DAY: i64 = 86_400_000;
    let (from, period) = if a.has("today") {
        (Some(midnight()), "today")
    } else if a.has("week") {
        (Some(now_ms() - 7 * DAY), "last 7 days")
    } else if a.has("month") {
        (Some(now_ms() - 30 * DAY), "last 30 days")
    } else {
        (None, "all time")
    };
    let f = Filter {
        from,
        project: a.get("project").map(Into::into),
        session: a.get("session").map(Into::into),
        ..Filter::default()
    };
    let ctx = Ctx::here()?;
    let o = ctx.store()?.overview(&f, &pricing(&ctx.cfg)?)?;
    if a.has("json") {
        println!("{o}");
    } else {
        let scope = match (&f.session, &f.project) {
            (Some(s), _) => format!("session {}", clean(s)),
            (_, Some(p)) => format!("project {}", clean(p)),
            _ => "all projects".into(),
        };
        print!(
            "{}",
            overview(&o, &format!("{period}, {scope}"), a.has("cost"))
        );
    }
    Ok(0)
}

pub fn report(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["session"], &["json"])?;
    let ctx = Ctx::here()?;
    let (store, pricing) = (ctx.store()?, pricing(&ctx.cfg)?);
    let id = match a.get("session") {
        Some(s) => s.to_string(),
        None => {
            // The session of an agent in this project, not a command typed at a shell.
            let f = Filter {
                project: Some(ctx.project.clone()),
                ..Filter::default()
            };
            let all = store.sessions(&f, &pricing)?;
            let latest = all
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["agent"] != "cli")
                .max_by_key(|s| s["ended"].as_i64());
            match latest.and_then(|s| s["id"].as_str()) {
                Some(s) => s.to_string(),
                None => {
                    println!("No agent session recorded in this project yet.");
                    return Ok(0);
                }
            }
        }
    };
    let s = store.session(&id, &pricing)?;
    if s.is_null() || s["id"].is_null() {
        return Err(format!("no session {}", clean(&id)));
    }
    if a.has("json") {
        println!("{s}");
        return Ok(0);
    }
    let o = store.overview(
        &Filter {
            session: Some(id.clone()),
            ..Filter::default()
        },
        &pricing,
    )?;
    let name = |k: &str| clean(s[k].as_str().unwrap_or("unknown"));
    print!(
        "{}",
        overview(
            &o,
            &format!(
                "session {} ({}, {})",
                clean(&id),
                name("agent"),
                name("model")
            ),
            true
        )
    );
    Ok(0)
}

fn int(v: &Value) -> String {
    let n = v.as_i64().unwrap_or(0);
    format!(
        "{}{}",
        if n < 0 { "-" } else { "" },
        thousands(n.unsigned_abs() as usize)
    )
}

fn usd(v: &Value) -> String {
    match v.as_f64() {
        Some(d) => format!("{}${:.2}", if d < 0.0 { "-" } else { "" }, d.abs()),
        None => "unknown".into(),
    }
}

/// Aligned columns: the first to the left, the rest to the right.
fn table(out: &mut String, title: &str, head: &[&str], rows: &[Vec<String>]) {
    if rows.is_empty() {
        return;
    }
    let width = |c: usize| {
        rows.iter()
            .map(|r| r[c].chars().count())
            .chain([head[c].chars().count()])
            .max()
            .unwrap_or(0)
    };
    let mut line = |cells: &[String]| {
        for (c, cell) in cells.iter().enumerate() {
            let pad = " ".repeat(width(c) - cell.chars().count());
            let _ = if c == 0 {
                write!(out, "  {cell}{pad}")
            } else {
                write!(out, "  {pad}{cell}")
            };
        }
        out.push('\n');
    };
    line(&[]);
    let mut first: Vec<String> = head.iter().map(|h| h.to_string()).collect();
    first[0] = title.into();
    line(&first);
    for r in rows {
        line(r);
    }
}

fn rows(v: &Value, name: &str, cells: &[&str]) -> Vec<Vec<String>> {
    v.as_array()
        .into_iter()
        .flatten()
        .take(10)
        .map(|r| {
            let label: String = clean(r[name].as_str().unwrap_or("unknown"))
                .replace(['\n', '\t'], " ")
                .chars()
                .take(44)
                .collect();
            std::iter::once(label)
                .chain(cells.iter().map(|c| int(&r[*c])))
                .collect()
        })
        .collect()
}

pub fn overview(o: &Value, scope: &str, cost: bool) -> String {
    let (t, u, c) = (&o["totals"], &o["usage"], &o["cost"]);
    let mut out = format!("TokWisp, {scope}\n");
    if t["events"].as_i64().unwrap_or(0) == 0 && u["responses"].as_i64().unwrap_or(0) == 0 {
        out.push_str("\n  Nothing recorded yet.\n");
        return out;
    }
    let exact = t["exact_share"].as_f64().unwrap_or(0.0) * 100.0;
    let label = if exact >= 99.95 {
        "exact counts".into()
    } else if exact <= 0.05 {
        "estimated counts".into()
    } else {
        format!("{exact:.0}% exact, the rest estimated")
    };
    let percent = t["percent"].as_f64().unwrap_or(0.0);
    let net = t["net"].as_i64().unwrap_or(0);
    let _ = write!(
        out,
        "\n  Tool output      {} -> {} tokens ({label})\n  Added by TokWisp {} tokens (marker lines, session context, schemas, expansions)\n  Net              {} tokens {}, {percent:.1}%\n",
        int(&t["original"]),
        int(&t["optimized"]),
        int(&t["overhead"]),
        human(net.abs()),
        if net < 0 { "more than without TokWisp" } else { "saved" },
    );
    let _ = writeln!(
        out,
        "  Where            {} net replaced before the model read it, {} net only printed by the command line",
        int(&t["reach"]["model"]["net"]),
        int(&t["reach"]["printed"]["net"]),
    );
    let ms = |k: &str| t[k].as_f64().unwrap_or(0.0);
    let _ = writeln!(
        out,
        "  Results          {} in {} sessions, {} expanded again, {:.1} ms median ({:.1} ms p95)",
        int(&t["events"]),
        int(&t["sessions"]),
        int(&t["expansions"]),
        ms("latency_ms_median"),
        ms("latency_ms_p95")
    );
    table(
        &mut out,
        "By technique",
        &["", "tokens", "events"],
        &rows(&o["techniques"], "id", &["tokens", "events"]),
    );
    table(
        &mut out,
        "By tool",
        &["", "original", "net", "events"],
        &rows(&o["tools"], "tool", &["original", "net", "events"]),
    );
    if u["responses"].as_i64().unwrap_or(0) > 0 {
        let _ = writeln!(
            out,
            "\n  Model usage (reported by the provider, {} responses)\n    input {}, cache read {}, cache write {}, output {}",
            int(&u["responses"]), int(&u["input"]), int(&u["cache_read"]), int(&u["cache_write"]), int(&u["output"])
        );
        if let Some(h) = u["cache_hit_rate"].as_f64() {
            let _ = writeln!(out, "    {:.1}% of input came from the cache", h * 100.0);
        }
    }
    if cost {
        let _ = writeln!(
            out,
            "\n  Cost (API-equivalent estimate, not a bill)\n    used {}, saved {} on first use, {} with cached re-reads",
            usd(&c["actual"]), usd(&c["saved_first_pass"]), usd(&c["saved_with_rereads"])
        );
        let unpriced: Vec<String> = c["unpriced_models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(clean)
            .collect();
        if !unpriced.is_empty() {
            let _ = writeln!(out, "    no price known for {}", unpriced.join(", "));
        }
    }
    out
}

#[cfg(unix)]
fn midnight() -> i64 {
    let now = now_ms() / 1000;
    // SAFETY: localtime_r fills the zeroed struct we own.
    let offset = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let t = now as libc::time_t;
        if libc::localtime_r(&t, &mut tm).is_null() {
            0
        } else {
            tm.tm_gmtoff
        }
    };
    #[allow(clippy::unnecessary_cast)] // c_long is 32 bits on some targets.
    let offset = offset as i64;
    ((now + offset).div_euclid(86_400) * 86_400 - offset) * 1000
}
// shortcut: UTC midnight on Windows, until something here needs the time zone for more than --today.
#[cfg(not(unix))]
fn midnight() -> i64 {
    now_ms().div_euclid(86_400_000) * 86_400_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn negative_results_and_hostile_names_are_shown_plainly() {
        let o = json!({"totals": {"original": 1000, "optimized": 990, "overhead": 60, "net": -50, "percent": -5.0, "events": 2, "sessions": 1, "exact_share": 0.0,
                "reach": {"model": {"net": -50}, "printed": {"net": 0}}},
            "tools": [{"tool": "Bash:\u{1b}]0;x\u{7}evil\u{1b}[2J", "original": 1000, "net": -50, "events": 2}],
            "usage": {"responses": 0}, "cost": {"actual": null, "unpriced_models": ["odd\u{1b}[31m"]}});
        let r = overview(&o, "all time", true);
        assert!(
            r.contains("50 tokens more than without TokWisp, -5.0%"),
            "{r}"
        );
        assert!(r.contains("Bash:evil") && !r.contains('\u{1b}'), "{r}");
        assert!(
            r.contains("used unknown") && r.contains("no price known for odd"),
            "{r}"
        );
        assert!(r.contains("estimated counts"));
    }

    #[test]
    fn midnight_is_today() {
        let m = midnight();
        assert!(m <= now_ms() && now_ms() - m < 25 * 3_600_000);
    }
}
