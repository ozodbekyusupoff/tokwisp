use crate::{now_ms, Config, Pricing, Rates, Usage};
use serde_json::Value;

const BUNDLED: &str = include_str!("../../../packages/pricing/pricing.json");
const DAY_MS: i64 = 86_400_000;

fn merge(base: &mut Value, over: Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                merge(b.entry(k).or_insert(Value::Null), v);
            }
        }
        (b, o) => *b = o,
    }
}

/// The user's own price also replaces the bundled long-context, scheduled and peak price, unless
/// the user gives those as well.
fn drop_replaced_tiers(data: &mut Value, over: &Value) {
    for (provider, p) in over["providers"].as_object().into_iter().flatten() {
        for (id, mine) in p["models"].as_object().into_iter().flatten() {
            let Some(theirs) = data
                .pointer_mut(&format!(
                    "/providers/{}/models/{}",
                    escape(provider),
                    escape(id)
                ))
                .and_then(Value::as_object_mut)
            else {
                continue;
            };
            let prices = mine
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(_, v)| v.is_number());
            for (field, _) in prices {
                for tier in ["long_context", "peak"] {
                    if let Some(t) = theirs.get_mut(tier).and_then(Value::as_object_mut) {
                        t.remove(field);
                    }
                }
                let scheduled = theirs.get_mut("scheduled").and_then(Value::as_array_mut);
                for s in scheduled
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_object_mut)
                {
                    s.remove(field);
                }
            }
        }
    }
}

/// JSON pointer escaping: OpenRouter ids contain slashes.
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// "claude-opus-5-6-20261001", "gpt-5.5-2026-04-23" and "claude-opus-5-6@20261001" without the date.
fn undated(id: &str) -> &str {
    let b = id.as_bytes();
    let shape = |tail: &[u8]| {
        b.len() > tail.len()
            && b[b.len() - tail.len()..]
                .iter()
                .zip(tail)
                .all(|(c, t)| match t {
                    b'0' => c.is_ascii_digit(),
                    b'@' => matches!(c, b'-' | b'@'),
                    _ => c == t,
                })
    };
    if shape(b"@0000-00-00") {
        &id[..id.len() - 11]
    } else if shape(b"@00000000") {
        &id[..id.len() - 9]
    } else {
        id
    }
}

/// "2027-01-01" as unix milliseconds.
fn date_ms(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    // Days since 1970-01-01 in the proleptic Gregorian calendar, years starting in March.
    let y = if m <= 2 { y - 1 } else { y };
    let year_days = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    Some(
        (365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + year_days - 719_468)
            * DAY_MS,
    )
}

fn in_peak(peak: &Value, ts: i64) -> bool {
    let day = ["thu", "fri", "sat", "sun", "mon", "tue", "wed"]
        [ts.div_euclid(DAY_MS).rem_euclid(7) as usize];
    let minute = ts.rem_euclid(DAY_MS) / 60_000;
    let at = |v: &Value| {
        let (h, m) = v.as_str()?.split_once(':')?;
        Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
    };
    let hit = |span: &Value| matches!((at(&span[0]), at(&span[1])), (Some(a), Some(b)) if a <= minute && minute < b);
    peak["utc_weekdays"]
        .as_array()
        .is_some_and(|d| d.iter().any(|x| x == day))
        && peak["utc_hours"]
            .as_array()
            .is_some_and(|h| h.iter().any(hit))
}

impl Pricing {
    pub fn load(cfg: &Config) -> Result<Self, String> {
        let mut data: Value = serde_json::from_str(BUNDLED).map_err(|e| e.to_string())?;
        if let Some(path) = &cfg.pricing_override {
            let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
            let text = std::fs::read_to_string(path).map_err(|e| fail(&e))?;
            let over = serde_json::from_str(&text).map_err(|e| fail(&e))?;
            drop_replaced_tiers(&mut data, &over);
            merge(&mut data, over);
        }
        Ok(Pricing { data })
    }

    /// Like [`Pricing::load`], but an override that cannot be used costs only itself: the bundled prices, and what to tell the user.
    pub fn load_or_bundled(cfg: &Config) -> Result<(Self, Option<String>), String> {
        Self::load(cfg).map(|p| (p, None)).or_else(|e| {
            let bundled = Self::load(&Config {
                pricing_override: None,
                ..cfg.clone()
            })?;
            Ok((bundled, Some(format!("pricing_override {e}. Using the bundled prices. Correct the file, or run: tokwisp config set pricing_override null"))))
        })
    }

    /// Provider key and price entry of a model.
    pub(crate) fn find(&self, model: &str) -> Option<(&str, &Value)> {
        // Claude Code marks the 1M context window like this; the price is the same.
        let model = model.strip_suffix("[1m]").unwrap_or(model);
        let models = || {
            self.data["providers"]
                .as_object()
                .into_iter()
                .flatten()
                .flat_map(|(p, v)| {
                    v["models"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(move |(id, m)| (p.as_str(), id, m))
                })
        };
        let named = |name: &str| {
            models().find(|(_, id, m)| {
                *id == name
                    || m["aliases"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|x| x == name))
            })
        };
        named(model)
            .or_else(|| named(undated(model)))
            .or_else(|| models().find(|(_, id, _)| undated(id) == model))
            .map(|(p, _, m)| (p, m))
    }

    /// Prices of one entry at a moment. Rates that end on `None` are unpublished, never free.
    pub(crate) fn rates_at(entry: &Value, input_tokens: i64, ts: i64) -> Option<Rates> {
        let mut layers = vec![entry];
        for s in entry["scheduled"].as_array().into_iter().flatten() {
            if s["from"]
                .as_str()
                .and_then(date_ms)
                .is_some_and(|from| ts >= from)
            {
                layers.push(s);
            }
        }
        if in_peak(&entry["peak"], ts) {
            layers.push(&entry["peak"]);
        }
        let long = &entry["long_context"];
        if long["above_input_tokens"]
            .as_i64()
            .is_some_and(|above| input_tokens > above)
        {
            layers.push(long);
        }
        let get = |names: &[&str]| {
            layers.iter().rev().find_map(|l| {
                names
                    .iter()
                    .find_map(|n| l[*n].as_f64().filter(|v| *v >= 0.0))
            })
        };
        Some(Rates {
            input: get(&["input"])?,
            output: get(&["output"])?,
            cache_read: get(&["cache_read"]),
            // OpenAI sells 30 minute and 12 hour writes: they are its short and long tier.
            cache_write_5m: get(&["cache_write_5m", "cache_write_30m", "cache_write"]),
            cache_write_1h: get(&["cache_write_1h", "cache_write_12h"]),
        })
    }

    /// Resolves ids, aliases and dated ids; long-context tier chosen by `input_tokens`. None for unknown models: never guess a price.
    ///
    /// `input_tokens` is the whole prompt, cache reads and writes included. Prices are those of today.
    pub fn rates(&self, model: &str, input_tokens: i64) -> Option<Rates> {
        Self::rates_at(self.find(model)?.1, input_tokens, now_ms())
    }

    pub fn cost(&self, u: &Usage) -> Option<f64> {
        Self::cost_of(self.find(&u.model)?.1, u)
    }

    /// An unpublished cache price falls back to the input price, as the providers document.
    pub(crate) fn cost_of(entry: &Value, u: &Usage) -> Option<f64> {
        let r = Self::rates_at(entry, u.prompt(), u.ts)?;
        let short = r.cache_write_5m.unwrap_or(r.input);
        Some(
            (u.input as f64 * r.input
                + u.output as f64 * r.output
                + u.cache_read as f64 * r.cache_read.unwrap_or(r.input)
                + u.cache_write_5m as f64 * short
                + u.cache_write_1h as f64 * r.cache_write_1h.unwrap_or(short))
                / 1e6,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pricing() -> Pricing {
        // Fixed numbers, so an update of the bundled prices cannot break the arithmetic.
        Pricing {
            data: json!({"providers": {
                "a": {"models": {
                    "alpha-1": {"aliases": ["alpha"], "input": 4, "output": 20, "cache_read": 0.4, "cache_write_5m": 5, "cache_write_1h": 8,
                        "long_context": {"above_input_tokens": 1000, "input": 8, "output": 30}},
                    "beta-20250101": {"aliases": [], "input": 1, "output": 2}}},
                "b": {"models": {
                    "gamma": {"input": 1, "output": 2, "cache_read": 0.1, "cache_write_30m": 1.25, "cache_write_12h": 2.5,
                        "scheduled": [{"from": "2027-01-01", "input": 3}],
                        "peak": {"utc_hours": [["01:00", "04:00"]], "utc_weekdays": ["mon"], "output": 9}}}}
            }}),
        }
    }

    fn usage(model: &str) -> Usage {
        Usage {
            model: model.into(),
            ts: 1,
            ..Default::default()
        }
    }

    #[test]
    fn names() {
        let p = pricing();
        for m in [
            "alpha-1",
            "alpha",
            "alpha-1[1m]",
            "alpha-1-20260101",
            "alpha-1-2026-01-01",
            "alpha-1@20260101",
            "beta",
            "beta-20250101",
        ] {
            assert!(p.rates(m, 0).is_some(), "{m}");
        }
        for m in [
            "",
            "alpha-2",
            "alph",
            "alpha-1-x",
            "alpha-1-2026",
            "-20260101",
            "us.vendor.alpha-1-v1:0",
            "ключ-2026",
        ] {
            assert_eq!(p.rates(m, 0), None, "{m}");
        }
    }

    #[test]
    fn arithmetic() {
        let p = pricing();
        let u = Usage {
            input: 100,
            output: 50,
            cache_read: 500,
            cache_write_5m: 200,
            cache_write_1h: 100,
            ..usage("alpha")
        };
        let want = (100.0 * 4.0 + 50.0 * 20.0 + 500.0 * 0.4 + 200.0 * 5.0 + 100.0 * 8.0) / 1e6;
        assert!((p.cost(&u).unwrap() - want).abs() < 1e-12);
        // Exactly at the limit is still short; cached tokens count towards it; the whole request moves.
        assert_eq!(p.rates("alpha", 1000).unwrap().input, 4.0);
        let long = p
            .cost(&Usage {
                cache_read: 601,
                ..u.clone()
            })
            .unwrap();
        let want = (100.0 * 8.0 + 50.0 * 30.0 + 601.0 * 0.4 + 200.0 * 5.0 + 100.0 * 8.0) / 1e6;
        assert!((long - want).abs() < 1e-12);
        // Missing cache prices are billed as input, not as free.
        let u = Usage {
            cache_read: 10,
            cache_write_5m: 10,
            cache_write_1h: 10,
            ..usage("beta")
        };
        assert!((p.cost(&u).unwrap() - 30.0 / 1e6).abs() < 1e-12);
        assert_eq!(p.cost(&usage("nobody")), None);
        assert_eq!(p.cost(&usage("alpha")), Some(0.0));
    }

    #[test]
    fn dates_and_hours() {
        assert_eq!(date_ms("1970-01-01"), Some(0));
        assert_eq!(date_ms("2027-01-01"), Some(1_798_761_600_000));
        assert_eq!(date_ms("2024-02-29"), Some(1_709_164_800_000));
        assert_eq!(date_ms("soon"), None);
        let p = pricing();
        let at = |ts| Pricing::rates_at(p.find("gamma").unwrap().1, 0, ts).unwrap();
        let new_year = date_ms("2027-01-01").unwrap();
        assert_eq!((at(new_year - 1).input, at(new_year).input), (1.0, 3.0));
        // 2027-01-04 is a Monday.
        let hour = 3_600_000;
        let monday = date_ms("2027-01-04").unwrap();
        assert_eq!(at(monday + hour - 1).output, 2.0);
        assert_eq!(at(monday + hour).output, 9.0);
        assert_eq!(at(monday + 4 * hour).output, 2.0);
        assert_eq!(at(monday + DAY_MS + hour).output, 2.0);
        assert_eq!(
            (at(0).cache_write_5m, at(0).cache_write_1h),
            (Some(1.25), Some(2.5))
        );
    }

    #[test]
    fn bundled_file_and_override() {
        let bundled = Pricing::load(&Config::default()).unwrap();
        for (_, provider) in bundled.data["providers"].as_object().unwrap() {
            for (id, _) in provider["models"].as_object().unwrap() {
                assert!(
                    bundled
                        .rates(id, 0)
                        .is_some_and(|r| r.input > 0.0 && r.output > 0.0),
                    "{id}"
                );
            }
        }
        let path =
            std::env::temp_dir().join(format!("tokwisp-pricing-{}.json", std::process::id()));
        let cfg = Config {
            pricing_override: Some(path.clone()),
            ..Default::default()
        };
        assert!(Pricing::load(&cfg).is_err());
        let (p, note) = Pricing::load_or_bundled(&cfg).unwrap();
        assert_eq!(p.data, bundled.data);
        assert!(note.unwrap().contains(path.to_str().unwrap()));
        std::fs::write(&path, r#"{"providers":{"anthropic":{"models":{"claude-opus-5-6":{"input":77}}},"google":{"models":{"gemini-3.8-flash":{"input":3}}},"openrouter":{"models":{"x-ai/grok-4.7":{"input":9,"long_context":{"output":99}}}},"mine":{"models":{"local":{"input":0,"output":0}}}}}"#).unwrap();
        let (p, note) = Pricing::load_or_bundled(&cfg).unwrap();
        assert_eq!(note, None);
        std::fs::remove_file(&path).unwrap();
        let (new, old) = (
            p.rates("claude-opus-5-6", 0).unwrap(),
            bundled.rates("claude-opus-5-6", 0).unwrap(),
        );
        assert_eq!((new.input, new.output), (77.0, old.output));
        assert_eq!(p.rates("local", 5).unwrap().input, 0.0);
        // The user's price holds after a scheduled change and for long prompts too.
        let at = |m, tokens, ts| Pricing::rates_at(p.find(m).unwrap().1, tokens, ts).unwrap();
        assert_eq!(at("gemini-3.8-flash", 0, i64::MAX).input, 3.0);
        let long = at("x-ai/grok-4.7", 1_000_000, 0);
        assert_eq!((long.input, long.output), (9.0, 99.0));
    }
}
