//! Provider-reported usage from the agents' own session files. Only counts are kept, never content.
//! The formats are internal to each agent, so every line is optional: unknown or broken ones are skipped.
use crate::cmd::core::{Caller, Ctx};
use serde::Deserialize;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokwisp_store::{project_id, Store, Usage};

/// SessionEnd hooks share 1.5 s; whatever is left over is read by the next hook.
const BUDGET: Duration = Duration::from_millis(500);
/// Offsets live next to the "seen" rows under a session name no agent uses, so forgetting a session keeps them.
const OFFSETS: &str = "transcript-offsets";

pub fn import(ctx: &Ctx, who: &Caller, path: &Path) {
    let Ok(store) = ctx.store() else { return };
    let deadline = Instant::now() + BUDGET;
    if path.extension().is_none_or(|e| e != "jsonl") {
        return;
    }
    if who.agent == "codex" {
        let _ = codex(ctx, who, store, path, deadline);
        return;
    }
    let mut files = vec![path.to_path_buf()];
    if let Ok(dir) = std::fs::read_dir(path.with_extension("").join("subagents")) {
        files.extend(
            dir.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "jsonl")),
        );
    }
    for f in files {
        if Instant::now() >= deadline {
            return;
        }
        let _ = claude(ctx, who, store, &f, deadline);
    }
}

#[derive(Deserialize)]
struct ClaudeLine {
    #[serde(default)]
    timestamp: String,
    cwd: Option<PathBuf>,
    #[serde(rename = "sessionId")]
    session: Option<String>,
    message: ClaudeMessage,
}
#[derive(Deserialize)]
struct ClaudeMessage {
    id: String,
    model: String,
    usage: ClaudeUsage,
}
#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct ClaudeUsage {
    input_tokens: i64,
    output_tokens: i64,
    cache_creation_input_tokens: i64,
    cache_read_input_tokens: i64,
    cache_creation: Option<CacheCreation>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct CacheCreation {
    ephemeral_5m_input_tokens: i64,
    ephemeral_1h_input_tokens: i64,
}

fn claude(ctx: &Ctx, who: &Caller, store: &Store, path: &Path, deadline: Instant) -> Option<()> {
    let key = path.to_string_lossy();
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok().filter(|m| m.is_file())?.len();
    let mut offset: u64 = store
        .seen(OFFSETS, &key)
        .ok()?
        .and_then(|(o, _)| o.parse().ok())
        .unwrap_or(0);
    if offset > len {
        offset = 0;
    }
    if offset == len {
        return Some(());
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut project = (PathBuf::new(), ctx.project.clone());
    let mut found: Vec<Usage> = Vec::new();
    each_line(file, deadline, |line, size| {
        offset += size;
        // A cheap test first: most lines hold tool output, not usage.
        if !contains(line, b"\"assistant\"") || !contains(line, b"\"usage\"") {
            return;
        }
        let Ok(l) = serde_json::from_slice::<ClaudeLine>(line) else {
            return;
        };
        if l.message.model.starts_with('<') {
            return;
        }
        if let Some(cwd) = l.cwd.filter(|c| *c != project.0) {
            project = (cwd.clone(), project_id(&cwd));
        }
        let u = l.message.usage;
        let (five, hour) = match u.cache_creation {
            Some(c) if c.ephemeral_5m_input_tokens + c.ephemeral_1h_input_tokens > 0 => {
                (c.ephemeral_5m_input_tokens, c.ephemeral_1h_input_tokens)
            }
            _ => (u.cache_creation_input_tokens, 0),
        };
        let usage = Usage {
            session: l.session.unwrap_or_else(|| who.session.clone()),
            message_id: l.message.id,
            ts: parse_time(&l.timestamp).unwrap_or_else(crate::cmd::core::now_ms),
            project: project.1.clone(),
            agent: who.agent.clone(),
            provider: "anthropic".into(),
            model: l.message.model,
            input: u.input_tokens,
            output: u.output_tokens,
            cache_read: u.cache_read_input_tokens,
            cache_write_5m: five,
            cache_write_1h: hour,
            reasoning: None,
        };
        // One response is written as several lines with the same id and usage.
        match found.last_mut() {
            Some(last) if last.message_id == usage.message_id => *last = usage,
            _ => found.push(usage),
        }
    });
    if !found.is_empty() {
        store.add_usage(&found).ok()?;
    }
    store.mark_seen(OFFSETS, &key, &offset.to_string(), "").ok()
}

/// Complete lines only; the last one may still be being written.
fn each_line(file: File, deadline: Instant, mut f: impl FnMut(&[u8], u64)) {
    let mut reader = BufReader::with_capacity(1 << 18, file);
    let mut line = Vec::new();
    let mut n = 0u32;
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(size) if size > 0 && line.ends_with(b"\n") => f(&line, size as u64),
            _ => return,
        }
        n += 1;
        if n.is_multiple_of(64) && Instant::now() >= deadline {
            return;
        }
    }
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    memchr::memmem::find(hay, needle).is_some()
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct CodexUsage {
    input_tokens: i64,
    cached_input_tokens: i64,
    output_tokens: i64,
    reasoning_output_tokens: i64,
}

/// Rollouts are read from the start each time: totals are cumulative and the model is named in earlier lines.
fn codex(ctx: &Ctx, who: &Caller, store: &Store, path: &Path, deadline: Instant) -> Option<()> {
    let file = File::open(path).ok()?;
    file.metadata().ok().filter(|m| m.is_file())?;
    let (mut model, mut thread, mut forked) = (String::new(), None::<String>, false);
    let mut last = CodexUsage::default();
    let (mut records, mut counts) = (Vec::new(), Vec::new());
    let mut number = 0u64;
    each_line(file, deadline, |line, _| {
        number += 1;
        if ![
            &b"\"token_count\""[..],
            b"\"token_usage_record\"",
            b"\"turn_context\"",
            b"\"session_meta\"",
        ]
        .iter()
        .any(|n| contains(line, n))
        {
            return;
        }
        let Ok(l) = serde_json::from_slice::<serde_json::Value>(line) else {
            return;
        };
        let p = &l["payload"];
        let usage_of = |v: &serde_json::Value| CodexUsage::deserialize(v).ok();
        let ts = l["timestamp"]
            .as_str()
            .and_then(parse_time)
            .unwrap_or_else(crate::cmd::core::now_ms);
        let make = |id: String, model: &str, u: CodexUsage| Usage {
            session: who.session.clone(),
            message_id: id,
            ts,
            project: ctx.project.clone(),
            agent: who.agent.clone(),
            provider: "openai".into(),
            model: model.into(),
            // Codex counts cached tokens inside input_tokens. Whether cache writes are inside too is unconfirmed,
            // so they stay in input and are not counted a second time.
            input: (u.input_tokens - u.cached_input_tokens).max(0),
            output: u.output_tokens,
            cache_read: u.cached_input_tokens,
            cache_write_5m: 0,
            cache_write_1h: 0,
            reasoning: Some(u.reasoning_output_tokens),
        };
        match l["type"].as_str() {
            Some("session_meta") if thread.is_none() => {
                thread = p["id"].as_str().map(Into::into);
                forked = p["forked_from_id"].is_string();
            }
            Some("turn_context") => {
                if let Some(m) = p["model"].as_str() {
                    model = m.into();
                }
            }
            Some("token_usage_record") => {
                // A forked file repeats its parent's history.
                if thread.is_some()
                    && p["thread_id"].is_string()
                    && p["thread_id"].as_str() != thread.as_deref()
                {
                    return;
                }
                if let (Some(id), Some(u)) = (p["response_id"].as_str(), usage_of(&p["usage"])) {
                    records.push(make(id.into(), p["model"].as_str().unwrap_or(&model), u));
                }
            }
            Some("event_msg") if p["type"] == "token_count" => {
                let Some(t) =
                    usage_of(&p["info"]["total_token_usage"]).filter(|_| p["info"].is_object())
                else {
                    return;
                };
                let reset =
                    t.input_tokens < last.input_tokens || t.output_tokens < last.output_tokens;
                let from = if reset { CodexUsage::default() } else { last };
                let d = CodexUsage {
                    input_tokens: t.input_tokens - from.input_tokens,
                    cached_input_tokens: (t.cached_input_tokens - from.cached_input_tokens).max(0),
                    output_tokens: t.output_tokens - from.output_tokens,
                    reasoning_output_tokens: (t.reasoning_output_tokens
                        - from.reasoning_output_tokens)
                        .max(0),
                };
                last = t;
                if d.input_tokens + d.output_tokens > 0 {
                    counts.push(make(format!("line-{number}"), &model, d));
                }
            }
            _ => {}
        }
    });
    // shortcut: a forked rollout without per-response records is skipped, its token_count lines cannot be told from the parent's.
    let found = if !records.is_empty() {
        records
    } else if forked {
        Vec::new()
    } else {
        counts
    };
    if !found.is_empty() {
        store.add_usage(&found).ok()?;
    }
    Some(())
}

/// "2026-12-27T10:31:32.330Z" to unix milliseconds.
pub fn parse_time(s: &str) -> Option<i64> {
    let (date, time) = s.strip_suffix('Z')?.split_once('T')?;
    let mut d = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.splitn(3, ':');
    let (h, min) = (
        t.next()?.parse::<i64>().ok()?,
        t.next()?.parse::<i64>().ok()?,
    );
    let sec: f64 = t.next()?.parse().ok()?;
    if !(1..=12).contains(&m)
        || !(1..=31).contains(&day)
        || !(0..24).contains(&h)
        || !(0..60).contains(&min)
        || !(0.0..61.0).contains(&sec)
    {
        return None;
    }
    // Days since 1970-01-01 (Howard Hinnant's civil calendar algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    Some(((days * 24 + h) * 60 + min) * 60_000 + (sec * 1000.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_time("2024-02-29T12:00:00.250Z"),
            Some(1_709_208_000_250)
        );
        assert_eq!(
            parse_time("2026-12-27T10:31:32.330Z"),
            Some(1_798_367_492_330)
        );
        for bad in [
            "",
            "2026-13-01T00:00:00Z",
            "yesterday",
            "2026-12-27",
            "2026-12-27T99:00:00Z",
        ] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }
}
