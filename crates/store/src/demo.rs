use crate::db::{insert_event, insert_usage, DEMO_ID};
use crate::{now_ms, Event, Reach, Store, Usage};

const MINUTE: i64 = 60_000;
const DAY: i64 = 1440 * MINUTE;

/// Tool, kind, technique, typical size in tokens, percent left after compression, weight.
const TOOLS: [(&str, &str, &str, i64, i64, u64); 9] = [
    ("Bash:npm test", "test", "passed-tests", 5200, 14, 5),
    ("Bash:cargo build", "build", "progress-lines", 3400, 18, 4),
    ("Bash:git diff", "diff", "diff-context", 4100, 58, 3),
    ("Bash:git log", "log", "repeated-lines", 1900, 45, 2),
    ("Bash:docker build", "build", "layer-cache", 6100, 22, 1),
    ("Read", "code", "function-bodies", 3800, 47, 6),
    ("Grep", "search", "grouped-matches", 2300, 52, 4),
    ("tw_outline", "code", "outline", 2900, 21, 2),
    ("Bash:ls -la", "listing", "none", 240, 100, 2),
];
const PROJECTS: [&str; 3] = [
    "demo-shop-00000001",
    "demo-api-00000002",
    "demo-docs-00000003",
];
const AGENTS: [(&str, &str, &str, u64); 3] = [
    ("claude-code", "anthropic", "claude-opus-5-6", 5),
    ("claude-code", "anthropic", "claude-sonnet-5-6", 3),
    ("codex", "openai", "gpt-6.2-sol", 2),
];

/// xorshift: the demo looks the same on every start.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn between(&mut self, a: i64, b: i64) -> i64 {
        a + self.below((b - a) as u64) as i64
    }
    fn pick<'t, T>(&mut self, from: &'t [T], weight: fn(&T) -> u64) -> &'t T {
        let mut n = self.below(from.iter().map(weight).sum());
        from.iter()
            .find(|x| {
                let w = weight(x);
                let hit = n < w;
                n = n.saturating_sub(w);
                hit
            })
            .unwrap_or(&from[0])
    }
}

impl Store {
    /// Clearly invented data for --demo; only ever called on a separate temporary database.
    pub fn seed_demo(&self) -> Result<(), String> {
        let used = self.privacy()?;
        if !used["oldest"].is_null() {
            return Err("demo data only goes into an empty database".into());
        }
        let now = now_ms();
        self.write(|c| {
            c.pragma_update(None, "application_id", DEMO_ID)?;
            let mut dice = Dice(0x7457_1590_2027);
            // The last session is still running.
            for n in 0..48 {
                let steps = dice.between(12, 60);
                let start = if n == 47 {
                    now - steps * MINUTE
                } else {
                    now - DAY * (47 - n) * 30 / 48 - dice.between(2, 9) * 60 * MINUTE
                };
                let (agent, provider, model, _) = *dice.pick(&AGENTS, |a| a.3);
                let project = PROJECTS[dice.below(3) as usize];
                let session = format!("demo-session-{:02}", n + 1);
                let mut context = dice.between(14_000, 24_000);
                for step in 0..steps {
                    let ts = start + step * MINUTE;
                    let (tool, kind, technique, size, left, _) = *dice.pick(&TOOLS, |t| t.5);
                    let original = size * dice.between(40, 190) / 100;
                    let optimized = original * (left * dice.between(80, 121) / 100).min(100) / 100;
                    let changed = optimized < original;
                    // Now and then the agent asks for the original, which costs what it brings back.
                    let expanded = changed && dice.below(14) == 0;
                    let event = Event {
                        ts,
                        session: session.clone(),
                        project: project.into(),
                        agent: agent.into(),
                        model: Some(model.into()),
                        source: if tool.starts_with("tw_") { "mcp" } else { "hook" }.into(),
                        tool: tool.into(),
                        kind: kind.into(),
                        mode: "balanced".into(),
                        reach: Some(Reach::Model),
                        original_tokens: original,
                        optimized_tokens: optimized,
                        overhead_tokens: if changed { 32 } else { 0 },
                        method: "estimate".into(),
                        latency_us: dice.between(1_800, 9_500),
                        techniques: changed.then(|| (technique.to_string(), original - optimized)).into_iter().collect(),
                        ..Default::default()
                    };
                    insert_event(c, &event)?;
                    if expanded {
                        insert_event(
                            c,
                            &Event {
                                ts: ts + 20_000,
                                source: "expand".into(),
                                tool: "tw_expand".into(),
                                original_tokens: 0,
                                optimized_tokens: 0,
                                overhead_tokens: original / 3,
                                techniques: Default::default(),
                                ..event.clone()
                            },
                        )?;
                    }
                    let fresh = optimized + dice.between(150, 900);
                    let openai = provider == "openai";
                    insert_usage(
                        c,
                        &Usage {
                            session: session.clone(),
                            message_id: format!("demo-{:02}-{step:03}", n + 1),
                            ts: ts + 40_000,
                            project: project.into(),
                            agent: agent.into(),
                            provider: provider.into(),
                            model: model.into(),
                            input: if openai { fresh } else { 4 },
                            output: dice.between(120, 1_400),
                            cache_read: context,
                            cache_write_5m: if openai { 0 } else { fresh },
                            cache_write_1h: 0,
                            reasoning: openai.then(|| dice.between(0, 120)),
                        },
                    )?;
                    context += fresh;
                }
            }
            for (i, (kind, text)) in [
                ("decision", "Demo: prices are stored in cents as integers"),
                ("constraint", "Demo: the public API must stay compatible with version 2"),
                ("location", "Demo: checkout logic lives in src/checkout/total.ts"),
            ]
            .iter()
            .enumerate()
            {
                c.execute(
                    "INSERT INTO memory (project, kind, text, created, expires) VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![PROJECTS[0], kind, text, now - i as i64 * DAY, now + 60 * DAY],
                )?;
            }
            Ok(())
        })
    }
}
