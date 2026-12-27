//! Turns events and provider usage into the dashboard payloads of docs/CONTRACTS.md.
//!
//! `percent` is 0 to 100, shares and rates are 0 to 1. Every `saved_usd` is the value with re-reads.
//! Money is null when no price is known.
use crate::{now_ms, Event, Filter, Pricing, Reach, Store, Usage};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const LIVE_MS: i64 = 120_000;
/// How far before a period to look for the model a session was using.
const LOOKBACK_MS: i64 = 86_400_000;

fn net(e: &Event) -> i64 {
    e.original_tokens - e.optimized_tokens - e.overhead_tokens
}

fn percent(net: i64, original: i64) -> f64 {
    if original == 0 {
        0.0
    } else {
        net as f64 * 100.0 / original as f64
    }
}

/// None + None stays unknown, anything known counts.
fn add(sum: &mut Option<f64>, x: Option<f64>) {
    if let Some(x) = x {
        *sum = Some(sum.unwrap_or(0.0) + x);
    }
}

/// An event with the model that read it and the money it saved.
struct Priced {
    e: Event,
    day: String,
    model: Option<String>,
    first_pass: Option<f64>,
    with_rereads: Option<f64>,
}

struct Data<'a> {
    events: Vec<Priced>,
    /// Responses inside the filter, in time order.
    usage: Vec<(Usage, Option<f64>)>,
    prices: HashMap<String, Option<(&'a str, &'a Value)>>,
}

#[derive(Default)]
struct Group {
    original: i64,
    optimized: i64,
    net: i64,
    events: i64,
    actual: Option<f64>,
    saved: Option<f64>,
    provider: String,
    sessions: BTreeSet<String>,
}

impl Group {
    fn event(&mut self, p: &Priced) {
        self.original += p.e.original_tokens;
        self.optimized += p.e.optimized_tokens;
        self.net += net(&p.e);
        self.events += 1;
        add(&mut self.saved, p.with_rereads);
        self.session(&p.e.session);
    }
    fn session(&mut self, id: &str) {
        if !id.is_empty() {
            self.sessions.insert(id.into());
        }
    }
}

/// Largest first, ties by name, so equal data gives equal output.
fn sorted<K: Ord>(groups: BTreeMap<K, Group>) -> Vec<(K, Group)> {
    let mut v: Vec<_> = groups.into_iter().collect();
    v.sort_by_key(|(_, g)| std::cmp::Reverse(g.original));
    v
}

impl<'a> Data<'a> {
    fn load(store: &Store, f: &Filter, pricing: &'a Pricing) -> Result<Self, String> {
        let all = store.usage_since(
            f.from.map(|t| t.saturating_sub(LOOKBACK_MS)),
            f.session.as_deref(),
        )?;
        let events = store.events_by_day(f)?;
        let mut compactions: HashMap<String, Vec<i64>> = HashMap::new();
        for (session, ts) in store.compactions()? {
            compactions.entry(session).or_default().push(ts);
        }
        let names = all
            .iter()
            .map(|u| &u.model)
            .chain(events.iter().filter_map(|(e, _)| e.model.as_ref()));
        let mut prices = HashMap::new();
        for name in names {
            if !prices.contains_key(name) {
                prices.insert(name.clone(), pricing.find(name));
            }
        }
        let mut by_session: HashMap<&str, Vec<&Usage>> = HashMap::new();
        for u in &all {
            by_session.entry(&u.session).or_default().push(u);
        }
        let events = events
            .into_iter()
            .map(|(e, day)| {
                let responses = by_session.get(e.session.as_str()).map_or(&[][..], |v| v);
                let next = responses.partition_point(|u| u.ts <= e.ts);
                let reader = responses.get(next).or(responses.last());
                let model = e
                    .model
                    .clone()
                    .or(reader.map(|u| u.model.clone()))
                    // The query already matched a response from before the look-back.
                    .or(f.model.clone());
                let entry = model
                    .as_ref()
                    .and_then(|m| prices.get(m).copied().flatten());
                let prompt = responses.get(next).map_or(0, |u| u.prompt());
                let rates = entry.and_then(|(_, m)| Pricing::rates_at(m, prompt, e.ts));
                let first_pass =
                    rates.map(|r| net(&e) as f64 * r.cache_write_5m.unwrap_or(r.input) / 1e6);
                let end = compactions
                    .get(&e.session)
                    .and_then(|c| c.get(c.partition_point(|t| *t < e.ts)))
                    .map_or(responses.len(), |c| {
                        responses.partition_point(|u| u.ts <= *c)
                    });
                // The first response after the event is the one `first_pass` pays for.
                let later = end.saturating_sub(next + 1) as f64;
                let rereads = rates
                    .and_then(|r| r.cache_read)
                    .map_or(0.0, |r| net(&e) as f64 * r * later / 1e6);
                Priced {
                    with_rereads: first_pass.map(|x| x + rereads),
                    first_pass,
                    model,
                    day,
                    e,
                }
            })
            .collect();
        let same = |want: &Option<String>, is: &str| want.as_deref().is_none_or(|w| w == is);
        let mut counted = HashSet::new();
        let usage = all
            .iter()
            .filter(|u| {
                f.from.is_none_or(|t| u.ts >= t)
                    && f.to.is_none_or(|t| u.ts <= t)
                    && same(&f.project, &u.project)
                    && same(&f.agent, &u.agent)
                    && same(&f.model, &u.model)
                    // A resumed session repeats the responses of the one it continues.
                    && counted.insert((&u.message_id, u.ts))
            })
            .map(|u| {
                let cost = prices
                    .get(&u.model)
                    .copied()
                    .flatten()
                    .and_then(|(_, m)| Pricing::cost_of(m, u));
                (u.clone(), cost)
            })
            .collect();
        Ok(Data {
            events,
            usage,
            prices,
        })
    }

    fn usage_json(&self) -> Value {
        let sum = |f: fn(&Usage) -> i64| self.usage.iter().map(|(u, _)| f(u)).sum::<i64>();
        let (input, read) = (sum(|u| u.input), sum(|u| u.cache_read));
        let write = sum(|u| u.cache_write_5m + u.cache_write_1h);
        let prompt = input + read + write;
        json!({
            "input": input,
            "output": sum(|u| u.output),
            "cache_read": read,
            "cache_write": write,
            "reasoning": self.usage.iter().filter_map(|(u, _)| u.reasoning).reduce(|a, b| a + b),
            "responses": self.usage.len(),
            "cache_hit_rate": (prompt > 0).then_some(read as f64 / prompt as f64),
        })
    }

    fn cost_json(&self) -> Value {
        let (mut actual, mut first, mut rereads) = (None, None, None);
        for (_, cost) in &self.usage {
            add(&mut actual, *cost);
        }
        for p in &self.events {
            add(&mut first, p.first_pass);
            add(&mut rereads, p.with_rereads);
        }
        if self.events.is_empty() && actual.is_some() {
            (first, rereads) = (Some(0.0), Some(0.0));
        }
        let used = self
            .usage
            .iter()
            .filter(|(u, _)| u.prompt() + u.output > 0)
            .map(|(u, _)| &u.model);
        let unpriced: BTreeSet<&String> = used
            .chain(self.events.iter().filter_map(|p| p.model.as_ref()))
            .filter(|m| self.prices.get(*m).copied().flatten().is_none())
            .collect();
        json!({
            "currency": "USD",
            "actual": actual,
            "saved_first_pass": first,
            "saved_with_rereads": rereads,
            "baseline": actual.zip(rereads).map(|(a, s)| a + s),
            "unpriced_models": unpriced,
            "label": "API-equivalent estimate",
        })
    }

    fn techniques(&self) -> Value {
        let mut sums: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
        for (id, tokens) in self.events.iter().flat_map(|p| &p.e.techniques) {
            let s = sums.entry(id).or_default();
            s.0 += tokens;
            s.1 += 1;
        }
        let mut v: Vec<_> = sums.into_iter().collect();
        v.sort_by_key(|(_, (tokens, _))| std::cmp::Reverse(*tokens));
        v.iter()
            .map(|(id, (tokens, events))| json!({"id": id, "tokens": tokens, "events": events}))
            .collect()
    }

    fn sessions(&self) -> Vec<(i64, Map<String, Value>)> {
        #[derive(Default)]
        struct Session {
            g: Group,
            started: i64,
            ended: i64,
            agent: String,
            project: String,
            model: Option<String>,
        }
        let mut all: BTreeMap<&str, Session> = BTreeMap::new();
        fn visit<'m, 'k>(
            all: &'m mut BTreeMap<&'k str, Session>,
            id: &'k str,
            ts: i64,
            agent: &str,
            project: &str,
        ) -> &'m mut Session {
            let s = all.entry(id).or_insert_with(|| Session {
                started: ts,
                ended: ts,
                ..Default::default()
            });
            s.started = s.started.min(ts);
            s.ended = s.ended.max(ts);
            if !agent.is_empty() {
                s.agent = agent.into();
            }
            if !project.is_empty() {
                s.project = project.into();
            }
            s
        }
        for p in self.events.iter().filter(|p| !p.e.session.is_empty()) {
            let s = visit(&mut all, &p.e.session, p.e.ts, &p.e.agent, &p.e.project);
            s.model = p.model.clone().or(s.model.take());
            s.g.event(p);
        }
        for (u, cost) in self.usage.iter().filter(|(u, _)| !u.session.is_empty()) {
            let s = visit(&mut all, &u.session, u.ts, &u.agent, &u.project);
            s.model = Some(u.model.clone());
            add(&mut s.g.actual, *cost);
        }
        let now = now_ms();
        let mut rows: Vec<_> = all
            .into_iter()
            .map(|(id, s)| {
                let row = json!({
                    "id": id,
                    "agent": s.agent,
                    "project": s.project,
                    "model": s.model,
                    "started": s.started,
                    "ended": s.ended,
                    "live": now - s.ended <= LIVE_MS,
                    "original": s.g.original,
                    "net": s.g.net,
                    "percent": percent(s.g.net, s.g.original),
                    "actual_usd": s.g.actual,
                    "saved_usd": s.g.saved,
                    "events": s.g.events,
                });
                (s.ended, row.as_object().cloned().unwrap_or_default())
            })
            .collect();
        rows.sort_by_key(|(ended, _)| std::cmp::Reverse(*ended));
        rows
    }
}

fn millis(sorted_us: &[i64], share: f64) -> f64 {
    let at = (sorted_us.len() as f64 * share).ceil() as usize;
    sorted_us
        .get(at.saturating_sub(1))
        .map_or(0.0, |us| *us as f64 / 1000.0)
}

impl Store {
    /// Dashboard and `tw stats --json` payloads; shapes in docs/CONTRACTS.md.
    pub fn overview(&self, f: &Filter, p: &Pricing) -> Result<Value, String> {
        let data = Data::load(self, f, p)?;
        let (mut total, mut model, mut printed) =
            (Group::default(), Group::default(), Group::default());
        let mut daily: BTreeMap<&str, Group> = BTreeMap::new();
        let mut tools: BTreeMap<&str, Group> = BTreeMap::new();
        let mut projects: BTreeMap<&str, Group> = BTreeMap::new();
        let mut models: BTreeMap<&str, Group> = BTreeMap::new();
        for e in &data.events {
            total.event(e);
            match e.e.reach {
                Some(Reach::Model) => model.event(e),
                Some(Reach::Printed) => printed.event(e),
                None => {}
            }
            daily.entry(&e.day).or_default().event(e);
            tools.entry(&e.e.tool).or_default().event(e);
            projects.entry(&e.e.project).or_default().event(e);
            models
                .entry(e.model.as_deref().unwrap_or("unknown"))
                .or_default()
                .event(e);
        }
        for (u, cost) in &data.usage {
            total.session(&u.session);
            projects.entry(&u.project).or_default().session(&u.session);
            let m = models.entry(&u.model).or_default();
            m.provider.clone_from(&u.provider);
            add(&mut m.actual, *cost);
        }
        let mut latency: Vec<i64> = data
            .events
            .iter()
            .map(|e| e.e.latency_us)
            .filter(|us| *us > 0)
            .collect();
        latency.sort_unstable();
        let count = |f: fn(&Event) -> bool| data.events.iter().filter(|p| f(&p.e)).count();
        let reach = |g: &Group| json!({"original": g.original, "net": g.net});
        Ok(json!({
            "demo": self.is_demo()?,
            "totals": {
                "original": total.original,
                "optimized": total.optimized,
                "overhead": total.original - total.optimized - total.net,
                "net": total.net,
                "percent": percent(total.net, total.original),
                "events": total.events,
                "sessions": total.sessions.len(),
                "expansions": count(|e| e.source == "expand"),
                "latency_ms_median": millis(&latency, 0.5),
                "latency_ms_p95": millis(&latency, 0.95),
                "exact_share": count(|e| e.method == "exact") as f64 / total.events.max(1) as f64,
                "reach": {"model": reach(&model), "printed": reach(&printed)},
            },
            "usage": data.usage_json(),
            "cost": data.cost_json(),
            "daily": daily.iter().map(|(day, g)| json!({
                "day": day, "original": g.original, "optimized": g.optimized, "net": g.net,
                "saved_usd": g.saved,
            })).collect::<Value>(),
            "techniques": data.techniques(),
            "tools": sorted(tools).iter().map(|(tool, g)| json!({
                "tool": tool, "original": g.original, "net": g.net, "events": g.events,
            })).collect::<Value>(),
            "projects": sorted(projects).iter().map(|(id, g)| json!({
                "id": id, "original": g.original, "net": g.net, "percent": percent(g.net, g.original),
                "saved_usd": g.saved, "sessions": g.sessions.len(),
            })).collect::<Value>(),
            "models": sorted(models).iter().map(|(name, g)| {
                let priced = data.prices.get(*name).copied().flatten().map_or("", |(provider, _)| provider);
                let provider = if g.provider.is_empty() { priced } else { &g.provider };
                json!({"model": name, "provider": provider, "original": g.original, "net": g.net,
                    "actual_usd": g.actual, "saved_usd": g.saved})
            }).collect::<Value>(),
        }))
    }

    /// Most recently active first.
    pub fn sessions(&self, f: &Filter, p: &Pricing) -> Result<Value, String> {
        let rows = Data::load(self, f, p)?.sessions();
        Ok(rows
            .into_iter()
            .map(|(_, row)| Value::Object(row))
            .collect())
    }

    /// One session with its last 200 events, newest first; null when there is no such session.
    pub fn session(&self, id: &str, p: &Pricing) -> Result<Value, String> {
        let filter = Filter {
            session: Some(id.into()),
            ..Default::default()
        };
        let data = Data::load(self, &filter, p)?;
        let Some((_, mut row)) = data.sessions().pop() else {
            return Ok(Value::Null);
        };
        let mut total = 0;
        let timeline = data.events.iter().map(|p| {
            total += net(&p.e);
            json!({"ts": p.e.ts, "original": p.e.original_tokens, "optimized": p.e.optimized_tokens, "net_total": total})
        });
        let timeline: Value = timeline.collect();
        let last: Vec<&Event> = data.events.iter().rev().take(200).map(|p| &p.e).collect();
        // The row counts events; the details list them under the same name.
        row.insert(
            "events".into(),
            serde_json::to_value(last).map_err(|e| e.to_string())?,
        );
        row.insert("usage".into(), data.usage_json());
        row.insert("techniques".into(), data.techniques());
        row.insert("timeline".into(), timeline);
        Ok(Value::Object(row))
    }
}
