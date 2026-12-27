//! `tokwisp benchmark`: offline compression numbers on fixed fixtures. Result shape in docs/CONTRACTS.md.
use crate::cmd::core::*;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Instant;
use tokwisp_compress::{compress, Input, Mode};
use tokwisp_tokens::{count, Method};

include!(concat!(env!("OUT_DIR"), "/fixtures.rs"));

/// The published o200k_base encoding; Claude's own tokenizer is not public.
const EXACT_MODEL: &str = "gpt-5";
const RUNS: usize = 5;

/// An entry of benchmarks/fixtures.json.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Fixture {
    id: String,
    /// Relative to fixtures.json.
    file: String,
    command: Option<String>,
    exit_code: Option<i32>,
    /// "captured" from a real program, or "reproduced" by hand in its format.
    origin: String,
    category: String,
    /// Strings that have to survive every mode.
    must_keep: Vec<String>,
    #[serde(skip)]
    text: String,
}

fn load(dir: Option<&str>) -> Result<Vec<Fixture>, String> {
    let read = |file: &str| -> Result<Vec<u8>, String> {
        match dir {
            Some(d) => std::fs::read(std::path::Path::new(d).join(file))
                .map_err(|e| format!("{d}/{file}: {e}")),
            None => TEXTS
                .iter()
                .find(|(n, _)| *n == file)
                .map(|(_, t)| t.to_vec())
                .ok_or_else(|| format!("{file} is not built in")),
        }
    };
    let list = match dir {
        Some(_) => read("fixtures.json")?,
        None => FIXTURES.into(),
    };
    let mut all: Vec<Fixture> =
        serde_json::from_slice(&list).map_err(|e| format!("fixtures.json: {e}"))?;
    for f in &mut all {
        f.text = String::from_utf8(read(&f.file)?).map_err(|_| format!("{}: not UTF-8", f.file))?;
    }
    if all.is_empty() {
        return Err("fixtures.json lists nothing".into());
    }
    Ok(all)
}

pub fn benchmark(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["mode", "fixtures", "out"], &["json"])?;
    let modes = match a.get("mode") {
        Some(m) => vec![m.parse()?],
        None => vec![Mode::Safe, Mode::Balanced, Mode::Aggressive, Mode::Extreme],
    };
    let result = measure(&load(a.get("fixtures"))?, &modes)?;
    if let Some(out) = a.get("out") {
        let text = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
        let write = || {
            if let Some(dir) = std::path::Path::new(out).parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(out, text + "\n")
        };
        write().map_err(|e| format!("{out}: {e}"))?;
    }
    if a.has("json") {
        println!("{result}");
    } else {
        print!("{}", table(&result));
    }
    let missing = result["summary"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|s| s["must_keep_missing"] != 0);
    Ok(i32::from(missing))
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

fn percent(original: usize, optimized: usize) -> f64 {
    if original == 0 {
        return 0.0;
    }
    (1000.0 * (original as f64 - optimized as f64) / original as f64).round() / 10.0
}

fn exact(text: &str) -> Result<usize, String> {
    let c = count(text, Some(EXACT_MODEL));
    if c.method != Method::Exact {
        return Err("this build has no exact tokenizer".into());
    }
    Ok(c.tokens)
}

/// One mode over all fixtures.
#[derive(Clone, Default)]
struct Sum {
    original: usize,
    optimized: usize,
    percents: Vec<f64>,
    times: Vec<f64>,
    missing: usize,
}

fn measure(fixtures: &[Fixture], modes: &[Mode]) -> Result<Value, String> {
    let mut rows = Vec::new();
    let mut sums = vec![Sum::default(); modes.len()];
    for spec in fixtures {
        let (name, text) = (&spec.id, &spec.text);
        // Facts are compared without colour codes, which may sit in the middle of one.
        let plain = clean(text);
        if let Some(k) = spec.must_keep.iter().find(|k| !plain.contains(k.as_str())) {
            return Err(format!("{name}: must_keep text is not in the fixture: {k}"));
        }
        let original = exact(text)?;
        let mut results = Vec::new();
        let mut kind = String::new();
        for (mode, sum) in modes.iter().zip(&mut sums) {
            let input = Input {
                text,
                command: spec.command.as_deref(),
                exit_code: spec.exit_code,
                mode: *mode,
                query: None,
            };
            let mut times = Vec::new();
            let mut out = compress(&input);
            for _ in 0..RUNS {
                let t = Instant::now();
                out = compress(&input);
                times.push(t.elapsed().as_nanos() as f64 / 1000.0);
            }
            // What an agent would really receive: the marker line counts, and a result that is not smaller is not used.
            let mut shown = out.text.clone();
            if out.lossy {
                shown.push('\n');
                shown.push_str(&marker_for(
                    "tw",
                    out.omitted_lines,
                    text.lines().count(),
                    "tw_7k2m9qx4ab",
                ));
            }
            let mut optimized = exact(&shown)?;
            if optimized >= original {
                (shown, optimized) = (text.clone(), original);
            }
            let shown = clean(&shown);
            let missing: Vec<&String> = spec
                .must_keep
                .iter()
                .filter(|k| !shown.contains(k.as_str()))
                .collect();
            let time = (median(times) * 10.0).round() / 10.0;
            let p = percent(original, optimized);
            sum.original += original;
            sum.optimized += optimized;
            sum.percents.push(p);
            sum.times.push(time);
            sum.missing += missing.len();
            kind.clone_from(&out.kind);
            results.push(json!({"mode": mode_name(*mode), "applied_mode": mode_name(out.mode), "original": original, "optimized": optimized,
                "percent": p, "time_us": time, "must_keep_total": spec.must_keep.len(), "must_keep_missing": missing}));
        }
        rows.push(json!({"name": name, "command": spec.command, "origin": spec.origin, "category": spec.category, "kind": kind, "bytes": text.len(), "results": results}));
    }
    let summary: Vec<Value> = modes
        .iter()
        .zip(sums)
        .map(|(m, s)| {
            json!({"mode": mode_name(*m), "fixtures": fixtures.len(), "original": s.original, "optimized": s.optimized,
                "percent_total": percent(s.original, s.optimized), "percent_median": median(s.percents), "time_us_median": median(s.times), "must_keep_missing": s.missing})
        })
        .collect();
    Ok(
        json!({"schema": 1, "version": env!("CARGO_PKG_VERSION"), "tokenizer": "o200k_base", "fixtures": rows, "summary": summary}),
    )
}

fn table(r: &Value) -> String {
    let mut out = String::from("Fewer tokens per fixture, marker line included (exact o200k_base counts; Claude counts differ)\n\n");
    let modes: Vec<&str> = r["summary"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s["mode"].as_str())
        .collect();
    out.push_str(&format!("{:<28}{:>9}", "fixture", "tokens"));
    for m in &modes {
        out.push_str(&format!("{m:>12}"));
    }
    out.push('\n');
    for f in r["fixtures"].as_array().into_iter().flatten() {
        let results = f["results"].as_array().cloned().unwrap_or_default();
        out.push_str(&format!(
            "{:<28}{:>9}",
            f["name"].as_str().unwrap_or(""),
            results
                .first()
                .map_or(0, |x| x["original"].as_u64().unwrap_or(0))
        ));
        for x in &results {
            let lost = x["must_keep_missing"].as_array().map_or(0, Vec::len);
            let cell = format!(
                "{:.1}%{}",
                x["percent"].as_f64().unwrap_or(0.0),
                if lost > 0 { "!" } else { "" }
            );
            out.push_str(&format!("{cell:>12}"));
        }
        out.push('\n');
    }
    for (label, key) in [
        ("all fixtures together", "percent_total"),
        ("median", "percent_median"),
    ] {
        out.push_str(&format!("{label:<37}"));
        for s in r["summary"].as_array().into_iter().flatten() {
            out.push_str(&format!(
                "{:>12}",
                format!("{:.1}%", s[key].as_f64().unwrap_or(0.0))
            ));
        }
        out.push('\n');
    }
    out.push_str(&format!("{:<37}", "median time"));
    for s in r["summary"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "{:>12}",
            format!(
                "{:.2} ms",
                s["time_us_median"].as_f64().unwrap_or(0.0) / 1000.0
            )
        ));
    }
    out.push('\n');
    if out.contains("%!") {
        out.push_str("\n! something that had to be kept was lost; details with --json\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn medians_and_percents() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(vec![4.0, 1.0]), 2.5);
        assert_eq!(
            (percent(200, 50), percent(0, 0), percent(10, 11)),
            (75.0, 0.0, -10.0)
        );
    }
    #[test]
    fn a_fixture_with_a_wrong_expectation_is_an_error() {
        let f = [Fixture {
            text: "text".into(),
            must_keep: vec!["absent".into()],
            ..Fixture::default()
        }];
        assert!(measure(&f, &[Mode::Safe]).unwrap_err().contains("absent"));
    }
}
