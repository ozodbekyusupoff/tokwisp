// Fixture server for tests and UI work only. It serves dist/ and invented data in the shapes of docs/CONTRACTS.md.
// node scripts/mock-api.mjs [--port 4811] [--case demo|real|empty|negative|error]
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";

const DIST = join(import.meta.dirname, "../dist");
export const TOKEN = "mock-token";
const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2" };
export const CSP = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

const MODELS = {
  "claude-opus-5-6": { provider: "anthropic", agent: "claude", input: 4, output: 20, read: 0.2, write: 5 },
  "claude-sonnet-5-6": { provider: "anthropic", agent: "claude", input: 2, output: 10, read: 0.1, write: 2.5 },
  "example-local-model": { provider: "local", agent: "opencode" },
};
const PROJECTS = ["example-shop-1a2b3c4d", "example-api-5e6f7a8b", "example-docs-9c0d1e2f", "a-project-with-a-very-long-directory-name-3a4b5c6d"];
const TOOLS = [
  ["Bash:npm test", "test", { "passed-tests": 0.7, "repeated-lines": 0.3 }, 0.78],
  ["Bash:cargo build", "build", { "progress-lines": 0.8, "repeated-lines": 0.2 }, 0.61],
  ["Bash:git diff", "diff", { "unchanged-context": 1 }, 0.34],
  ["Read", "file", { "already-seen": 0.6, "file-outline": 0.4 }, 0.42],
  ["Grep", "search", { "grouped-matches": 1 }, 0.47],
  ["Bash:kubectl logs", "log", { "repeated-lines": 0.9, "timestamps": 0.1 }, 0.83],
  ["tw_outline", "outline", { "file-outline": 1 }, -0.12],
];
const HOUR = 36e5, DAY = 24 * HOUR;

export function fixture(kind, now) {
  let seed = 7;
  const rnd = () => ((seed = (seed * 48271) % 2147483647) / 2147483647);
  const sessions = [], events = [];
  for (let i = 0; i < (kind === "empty" ? 0 : 46); i++) {
    const model = Object.keys(MODELS)[i % 9 === 8 ? 2 : i % 3 === 1 ? 1 : 0];
    const live = i < 2, n = 4 + Math.floor(rnd() * 22);
    const started = live ? now - (i + 1) * 40 * 6e4 : now - (i * 0.86 + rnd() * 0.3) * DAY - HOUR * 3;
    const ended = live ? now - (i + 1) * 2e4 : started + n * 4 * 6e4;
    const s = { id: `${(i * 7919 + 4096).toString(16).padStart(8, "0")}-mock-session`, project: PROJECTS[Math.floor(rnd() * rnd() * PROJECTS.length)], model, agent: MODELS[model].agent, started, ended, live, list: [], responses: n * 2 };
    for (let k = 0; k < n; k++) {
      const [tool, family, tech, rate] = TOOLS[Math.floor(rnd() * TOOLS.length)];
      const original = Math.round(400 + rnd() ** 3 * 22000), r = kind === "negative" ? -0.05 : Math.max(-0.2, Math.min(0.95, rate + (rnd() - 0.5) * 0.3));
      const optimized = Math.round(original * (1 - r)), saved = original - optimized;
      const e = { id: 0, ts: Math.round(started + ((ended - started) * (k + 1)) / n), session: s.id, project: s.project, agent: s.agent, model, source: tool.startsWith("tw_") ? "mcp" : k % 11 === 10 ? "run" : "hook", tool, kind: family, mode: "balanced", reach: k % 11 === 10 ? "printed" : "model", original_tokens: original, optimized_tokens: optimized, overhead_tokens: 24, method: "estimate", latency_us: Math.round(900 + rnd() ** 4 * 26000), reference: saved > 0 ? "tw_" + Math.floor(rnd() * 1e15).toString(36).padStart(10, "0").slice(0, 10) : null, techniques: Object.fromEntries(Object.entries(tech).map(([t, p]) => [t, Math.round(saved * p)])) };
      s.list.push(e); events.push(e);
    }
    sessions.push(s);
  }
  events.sort((a, b) => a.ts - b.ts).forEach((e, i) => (e.id = i + 1));
  return { sessions, events, demo: kind === "demo" };
}

const sum = (a, f) => a.reduce((t, x) => t + f(x), 0);
const net = (e) => e.original_tokens - e.optimized_tokens - e.overhead_tokens;
const flow = (list) => ({ original: sum(list, (e) => e.original_tokens), net: sum(list, net) });
const group = (list, key) => Map.groupBy(list, key);
const day = (ts) => { const d = new Date(ts); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; };
const first = (list) => { const p = list.filter((e) => MODELS[e.model].write); return p.length ? sum(p, (e) => (net(e) * MODELS[e.model].write) / 1e6) : null; };
const rereads = (list) => { const p = first(list); return p === null ? null : p + sum(list.filter((e) => MODELS[e.model].write), (e) => (net(e) * MODELS[e.model].read * 9) / 1e6); };
const usage = (ss) => {
  const r = sum(ss, (s) => s.responses);
  return { input: r * 210, output: r * 640, cache_read: r * 48200, cache_write: r * 3100, reasoning: null, responses: r, cache_hit_rate: r ? 48200 / (48200 + 3100 + 210) : null };
};
const actual = (ss) => { const p = ss.filter((s) => MODELS[s.model].write); return p.length ? sum(p, (s) => (s.responses * (210 * MODELS[s.model].input + 640 * MODELS[s.model].output + 48200 * MODELS[s.model].read + 3100 * MODELS[s.model].write)) / 1e6) : null; };
const techniques = (list) => { const m = {}; for (const e of list) for (const [id, t] of Object.entries(e.techniques)) { m[id] ??= { id, tokens: 0, events: 0 }; m[id].tokens += t; m[id].events++; } return Object.values(m); };
const row = (s, list) => { const f = flow(list); return { id: s.id, agent: s.agent, project: s.project, model: s.model, started: Math.round(s.started), ended: Math.round(s.ended), live: s.live, ...f, percent: f.original ? (f.net / f.original) * 100 : 0, actual_usd: actual([s]), saved_usd: rereads(list), events: list.length }; };

export function overview(data, list) {
  const ids = new Set(list.map((e) => e.session)), ss = data.sessions.filter((s) => ids.has(s.id));
  const f = flow(list), lat = list.map((e) => e.latency_us / 1000).sort((a, b) => a - b), at = (p) => lat[Math.floor((lat.length - 1) * p)] ?? 0;
  const used = actual(ss), re = rereads(list);
  return {
    demo: data.demo,
    totals: { ...f, optimized: sum(list, (e) => e.optimized_tokens), overhead: sum(list, (e) => e.overhead_tokens), percent: f.original ? (f.net / f.original) * 100 : 0, events: list.length, sessions: ids.size, expansions: Math.floor(list.length / 23), latency_ms_median: at(0.5), latency_ms_p95: at(0.95), exact_share: 0,
      reach: { model: flow(list.filter((e) => e.reach === "model")), printed: flow(list.filter((e) => e.reach === "printed")) } },
    usage: usage(ss),
    cost: { currency: "USD", actual: used, saved_first_pass: first(list), saved_with_rereads: re, baseline: used === null || re === null ? null : used + re, unpriced_models: ss.some((s) => s.model === "example-local-model") ? ["example-local-model"] : [], label: "API-equivalent estimate" },
    daily: [...group(list, (e) => day(e.ts))].map(([d, l]) => ({ day: d, ...flow(l), optimized: sum(l, (e) => e.optimized_tokens), saved_usd: rereads(l) ?? 0 })),
    techniques: techniques(list),
    tools: [...group(list, (e) => e.tool)].map(([tool, l]) => ({ tool, ...flow(l), events: l.length })),
    projects: [...group(list, (e) => e.project)].map(([id, l]) => { const p = flow(l); return { id, ...p, percent: (p.net / p.original) * 100, saved_usd: rereads(l), sessions: new Set(l.map((e) => e.session)).size }; }),
    models: [...group(list, (e) => e.model)].map(([model, l]) => ({ model, provider: MODELS[model].provider, ...flow(l), actual_usd: actual(ss.filter((s) => s.model === model)), saved_usd: rereads(l) })),
  };
}

const BENCH = [
  { title: "Mock agent benchmark (invented)", date: "2026-01-01", arms: [{ name: "Without TokWisp", runs: 10, passed: 8 }, { name: "With TokWisp", runs: 10, passed: 8 }] },
  { title: "Mock offline benchmark (invented)", schema: 1, tokenizer: "o200k_base", fixtures: [["mock-test-log", 5200], ["mock-build-log", 2100], ["mock-short-output", 120]].map(([name, original]) => ({ name, command: "mock", kind: "log", bytes: original * 4,
    results: [["safe", 0.6], ["balanced", 0.4], ["aggressive", 0.2]].map(([mode, k]) => ({ mode, applied_mode: mode, original, optimized: original < 200 ? original : Math.round(original * k), time_us: 40, must_keep_total: 5, must_keep_missing: mode === "aggressive" && original === 2100 ? ["warning: mock"] : [] })) })) },
];

export function start({ port = 4811, kind = "demo" } = {}) {
  const data = fixture(kind, Date.now());
  let config = { version: 1, enabled: true, mode: "balanced", extreme_opt_in: false, min_tokens: 400, retention_days: 7, max_store_mb: 256, memory_days: 90, redact: true, exclude: ["vim"], wrap: "auto", statusline: { style: "compact", theme: "wisp", ascii: false, chain: null }, dashboard_port: 4777, pricing_override: null };
  const pick = (q) => data.events.filter((e) => (!q.get("from") || e.ts >= +q.get("from")) && (!q.get("to") || e.ts <= +q.get("to")) && ["project", "model", "agent", "session"].every((k) => !q.get(k) || e[k] === q.get(k)));
  const api = {
    "GET /api/overview": (q) => overview(data, pick(q)),
    "GET /api/sessions": (q) => { const l = group(pick(q), (e) => e.session); return data.sessions.filter((s) => l.has(s.id)).map((s) => row(s, l.get(s.id))); },
    "GET /api/session": (q) => {
      const s = data.sessions.find((x) => x.id === q.get("id"));
      if (!s) return null;
      let total = 0;
      return { ...row(s, s.list), usage: usage([s]), techniques: techniques(s.list), events: s.list.slice(-200), timeline: s.list.map((e) => ({ ts: e.ts, original: e.original_tokens, optimized: e.optimized_tokens, net_total: (total += net(e)) })) };
    },
    "GET /api/events": (q) => pick(q).slice(-(+q.get("limit") || 100)).reverse(),
    "GET /api/benchmarks": () => (kind === "empty" ? [] : BENCH),
    "GET /api/config": () => config,
    "PUT /api/config": (_q, body) => {
      if ("pricing_override" in body || body.retention_days === 0 || body.memory_days === 0) throw new Error("this setting can only be changed on the command line"); // the binary refuses these too
      return (config = { ...config, ...body });
    },
    "GET /api/pricing": async () => JSON.parse(await readFile(join(import.meta.dirname, "../../../packages/pricing/pricing.json"), "utf8")),
    "GET /api/privacy": () => ({ home: "/home/example/.tokwisp", db_bytes: 4_812_800, references: 312, reference_bytes: 3_902_100, memories: 9, oldest: data.events[0]?.ts ?? null }),
    "POST /api/delete": () => ({ ok: true }),
    "GET /api/export": (q) => (q.get("format") === "csv" ? "id,ts\r\n" + data.events.map((e) => `${e.id},${e.ts}`).join("\r\n") : data.events),
  };
  const server = createServer(async (req, res) => {
    const url = new URL(req.url, "http://localhost");
    const reply = (code, body, type = "application/json") => { res.writeHead(code, { "Content-Type": type, "Content-Security-Policy": CSP, "Cache-Control": "no-store" }); res.end(body); };
    if (url.pathname.startsWith("/api/")) {
      if (req.headers["x-tokwisp-token"] !== TOKEN) return reply(401, "missing token");
      if (kind === "error") return reply(500, "mock failure");
      const run = api[`${req.method} ${url.pathname}`];
      let raw = "";
      for await (const c of req) raw += c;
      let out;
      try { out = run && (await run(url.searchParams, raw && JSON.parse(raw))); } catch (e) { return reply(400, e.message, "text/plain"); }
      return out == null ? reply(404, "not found") : reply(200, typeof out === "string" ? out : JSON.stringify(out));
    }
    const path = normalize(url.pathname === "/" ? "/index.html" : url.pathname);
    try { reply(200, await readFile(join(DIST, path)), TYPES[extname(path)] ?? "application/octet-stream"); } catch { reply(404, "not found", "text/plain"); }
  });
  return new Promise((ok) => server.listen(port, "127.0.0.1", () => ok(server)));
}

if (process.argv[1] === import.meta.filename) {
  const arg = (n, d) => { const i = process.argv.indexOf(n); return i < 0 ? d : process.argv[i + 1]; };
  const port = +arg("--port", 4811), kind = arg("--case", "demo");
  await start({ port, kind });
  console.log(`Mock data (${kind}), for tests only: http://127.0.0.1:${port}/#t=${TOKEN}`);
}
