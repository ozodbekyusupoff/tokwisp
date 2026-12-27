import type { ReactNode } from "react";
import { compact, dateTime, duration, int, ms, NONE, pct, share, title, usd } from "../lib/format";
import { href, withParams } from "../lib/route";
import { buckets, running, WEEK } from "../lib/series";
import type { Column } from "../lib/table";
import type { ModelRow, Overview, ProjectRow, Session, SessionDetail, Technique, TokEvent, ToolRow, UsageTotals } from "../lib/types";
import { ChartPanel, Empty, Panel, Src, tokenSource } from "../ui/basics";
import { Bars, Parts, TimeChart } from "../ui/charts";

export interface PageProps {
  params: URLSearchParams;
  /** Query for the API, or null while the current session is still unknown. */
  query: string | null;
  id: string | null;
}

/** Colour and sign together: negative savings must be impossible to miss. */
export const Net = ({ n, format = int }: { n: number | null; format?: (n: number | null) => string }) =>
  <span className={n !== null && n < 0 ? "text-warn" : undefined}>{format(n)}</span>;

/** The API groups events without a model under this name; it is not a model to filter by. */
const NO_MODEL = "unknown";

/** An MCP server cannot know its agent's session, so it records its own beside it. */
export const isMcp = (s: { id: string }) => s.id.startsWith("mcp-");
export const agentName = (s: { id: string; agent: string }) => s.agent + (isMcp(s) ? " MCP server" : "");

/** For single amounts, where a dash alone would not explain itself. */
export const amount = (n: number | null) => (n === null ? "Unknown" : usd(n));

export const srcOf = (o: Overview) => <Src {...tokenSource(o.totals.exact_share)} />;
const net = <T extends { net: number }>(label = "Net saved"): Column<T> => ({ key: "net", label, num: true, src: "estimate", value: (r) => r.net, render: (r) => <Net n={r.net} /> });
const original = <T extends { original: number }>(): Column<T> => ({ key: "original", label: "Original", num: true, src: "estimate", value: (r) => r.original, render: (r) => int(r.original) });
const percent = <T,>(value: (r: T) => number | null, label = "Share saved"): Column<T> => ({ key: "percent", label, num: true, src: "estimate", value, render: (r) => <Net n={value(r)} format={pct} /> });
const money = <T,>(key: string, label: string, value: (r: T) => number | null): Column<T> => ({ key, label, num: true, src: "money", value, render: (r) => <Net n={value(r)} format={usd} /> });
const events = <T extends { events: number }>(): Column<T> => ({ key: "events", label: "Events", num: true, src: "exact", value: (r) => r.events, render: (r) => int(r.events) });

export const techniqueCols: Column<Technique>[] = [
  { key: "id", label: "Technique", value: (r) => r.id, render: (r) => title(r.id) },
  { key: "tokens", label: "Tokens saved", num: true, src: "estimate", value: (r) => r.tokens, render: (r) => <Net n={r.tokens} /> },
  events(),
];
export const toolCols: Column<ToolRow>[] = [{ key: "tool", label: "Tool", value: (r) => r.tool }, original(), net(), percent((r) => share(r.net, r.original)), events()];
export const projectCols = (params: URLSearchParams): Column<ProjectRow>[] => [
  { key: "id", label: "Project", value: (r) => r.id, render: (r) => <a className="link" href={href("overview", withParams(params, { project: r.id }))}>{r.id}</a> },
  original(), net(), percent((r) => share(r.net, r.original)), money("saved_usd", "Saved", (r) => r.saved_usd),
  { key: "sessions", label: "Sessions", num: true, src: "exact", value: (r) => r.sessions },
];
export const modelCols = (params: URLSearchParams): Column<ModelRow>[] => [
  { key: "model", label: "Model", value: (r) => r.model, render: (r) => (r.model === NO_MODEL ? r.model : <a className="link" href={href("overview", withParams(params, { model: r.model }))}>{r.model}</a>) },
  { key: "provider", label: "Provider", value: (r) => r.provider },
  original(), net(), percent((r) => share(r.net, r.original)),
  money("actual_usd", "Used", (r) => r.actual_usd), money("saved_usd", "Saved", (r) => r.saved_usd),
];
export const sessionCols = (params: URLSearchParams): Column<Session>[] => [
  { key: "started", label: "Started", value: (r) => new Date(r.started).toISOString(), render: (r) => <a className="link num" href={href("sessions", params, r.id)}>{dateTime(r.started)}</a> },
  { key: "project", label: "Project", value: (r) => r.project },
  { key: "agent", label: "Agent", value: agentName },
  { key: "model", label: "Model", value: (r) => r.model },
  { key: "state", label: "State", value: (r) => (r.live ? "live" : "ended"), render: (r) => (r.live ? <span className="text-good">Live</span> : <span className="text-muted">Ended</span>) },
  { key: "minutes", label: "Length", num: true, src: "measured", value: (r) => Math.round((r.ended - r.started) / 60000), render: (r) => duration(r.started, r.ended) },
  original(), net(), percent((r) => share(r.net, r.original)), money("actual_usd", "Used", (r) => r.actual_usd), money("saved_usd", "Saved", (r) => r.saved_usd), events(),
  { key: "id", label: "Session", value: (r) => r.id, render: (r) => <span className="num text-muted">{r.id.slice(0, 8)}</span> },
];
export const eventCols: Column<TokEvent>[] = [
  { key: "ts", label: "Time", value: (r) => new Date(r.ts).toISOString(), render: (r) => <span className="num">{dateTime(r.ts)}</span> },
  { key: "tool", label: "Tool", value: (r) => r.tool },
  { key: "source", label: "Source", value: (r) => r.source },
  { key: "original_tokens", label: "Original", num: true, value: (r) => r.original_tokens, render: (r) => int(r.original_tokens) },
  { key: "optimized_tokens", label: "Optimized", num: true, value: (r) => r.optimized_tokens, render: (r) => int(r.optimized_tokens) },
  { key: "overhead_tokens", label: "Overhead", num: true, value: (r) => r.overhead_tokens, render: (r) => int(r.overhead_tokens) },
  { key: "net", label: "Net saved", num: true, value: (r) => r.original_tokens - r.optimized_tokens - r.overhead_tokens, render: (r) => <Net n={r.original_tokens - r.optimized_tokens - r.overhead_tokens} /> },
  { key: "method", label: "Counted", value: (r) => r.method, render: (r) => (r.method === "exact" ? "Exactly" : "Estimated") },
  { key: "reach", label: "Reached", value: (r) => r.reach, render: (r) => (r.reach === "model" ? "Model" : r.reach === "printed" ? "Printed" : NONE) },
  { key: "latency", label: "Time added", num: true, src: "measured", value: (r) => (r.latency_us ? r.latency_us / 1000 : null), render: (r) => (r.latency_us ? ms(r.latency_us / 1000) : NONE) },
  { key: "techniques", label: "Techniques", value: (r) => Object.keys(r.techniques).join(" "), render: (r) => Object.keys(r.techniques).map(title).join(", ") || NONE },
  { key: "reference", label: "Full text", value: (r) => r.reference, render: (r) => <span className="num text-muted">{r.reference ?? NONE}</span> },
];

type B = ReturnType<typeof buckets>[number];
const day: Column<B> = { key: "day", label: "Period", value: (b) => b.label };

function OneDay({ children }: { children: ReactNode }) {
  return <p className="my-auto py-6 text-sm text-muted">{children} Choose a longer range to see a trend.</p>;
}

export function OriginalVsOptimized({ o, className }: { o: Overview; className?: string }) {
  const b = buckets(o.daily);
  return (
    <ChartPanel title="Original and optimized tokens" src={srcOf(o)} className={className} rows={b}
      cols={[day, { key: "original", label: "Original", num: true, src: "estimate", value: (r) => r.original, render: (r) => int(r.original) },
        { key: "optimized", label: "Optimized", num: true, src: "estimate", value: (r) => r.optimized, render: (r) => int(r.optimized) }]}>
      {b.length === 1 ? <OneDay>{b[0]!.label}: <b className="num text-text">{int(b[0]!.original)}</b> original, <b className="num text-text">{int(b[0]!.optimized)}</b> optimized.</OneDay> :
        <TimeChart name="Original and optimized tokens" labels={b.map((d) => d.label)} kind="columns" format={compact} full={int}
          series={[{ name: "Original", color: "var(--base)", values: b.map((d) => d.original) }, { name: "Optimized", color: "var(--series)", values: b.map((d) => d.optimized) }]} />}
    </ChartPanel>
  );
}

export function CumulativeSavings({ o, className }: { o: Overview; className?: string }) {
  const b = buckets(o.daily), sum = running(b.map((d) => d.net));
  const rows = b.map((d, i) => ({ ...d, sum: sum[i]! }));
  return (
    <ChartPanel title="Cumulative net savings" src={srcOf(o)} className={className} rows={rows}
      cols={[{ key: "day", label: "Period", value: (r) => r.label }, { key: "sum", label: "Net saved so far", num: true, src: "estimate", value: (r) => r.sum, render: (r) => <Net n={r.sum} /> }]}>
      {b.length === 1 ? <OneDay>{b[0]!.label}: <b className="num text-text">{int(b[0]!.net)}</b> net tokens saved.</OneDay> :
        <TimeChart name="Cumulative net savings" labels={b.map((d) => d.label)} kind="line" format={compact} full={int} series={[{ name: "net tokens", color: "var(--series)", values: sum }]} />}
    </ChartPanel>
  );
}

export function DailySavings({ o, unit, className }: { o: Overview; unit: "tokens" | "usd"; className?: string }) {
  const b = buckets(o.daily), usdMode = unit === "usd";
  const value = (d: B) => (usdMode ? d.saved_usd : d.net), format = usdMode ? usd : int;
  const per = b[0]?.label.startsWith(WEEK) ? "week" : "day";
  const name = usdMode ? `Estimated savings per ${per}, USD` : `Net savings per ${per}`;
  // The API sends 0 for days without a price, which must not read as "saved $0".
  if (usdMode && b.length > 0 && o.cost.saved_with_rereads === null)
    return <Panel title={name} src={<Src of="money" />} className={className}><Empty>No price is known for the models in this range, so there is no amount to show.</Empty></Panel>;
  return (
    <ChartPanel title={name} src={usdMode ? <Src of="money" /> : srcOf(o)} className={className} rows={b}
      note={usdMode && o.cost.unpriced_models.length > 0 ? "Tokens of models without a public price count as $0 here." : undefined}
      cols={[day, { key: "saved", label: "Saved", num: true, src: usdMode ? "money" : "estimate", value, render: (r) => <Net n={value(r)} format={format} /> }]}>
      {b.length === 1 ? <OneDay>{b[0]!.label}: <b className="num text-text">{format(value(b[0]!))}</b> saved.</OneDay> :
        <TimeChart name={name} labels={b.map((d) => d.label)} kind="columns" format={usdMode ? usd : compact} full={format} series={[{ name: "saved", color: "var(--series)", values: b.map(value) }]} />}
    </ChartPanel>
  );
}

export const Techniques = ({ rows, className }: { rows: Technique[]; className?: string }) => (
  <ChartPanel title="Savings by technique" src={<Src of="estimate" />} className={className} rows={rows} cols={techniqueCols}>
    <Bars format={compact} rows={[...rows].sort((a, b) => b.tokens - a.tokens).map((t) => ({ key: t.id, label: title(t.id), value: t.tokens, detail: `${int(t.tokens)} tokens in ${int(t.events)} events` }))} />
  </ChartPanel>
);

export function Effectiveness({ rows, className }: { rows: ToolRow[]; className?: string }) {
  const list = rows.filter((t) => t.original > 0).sort((a, b) => b.original - a.original);
  return (
    <ChartPanel title="Compression by tool" src={<Src of="estimate" />} note="Net saving as a share of the original output. Tools with the most output first." className={className} rows={list} cols={toolCols}>
      <Bars format={pct} max={100} rows={list.map((t) => ({ key: t.tool, label: t.tool, value: share(t.net, t.original), detail: `${int(t.net)} of ${int(t.original)} tokens saved in ${int(t.events)} events` }))} />
    </ChartPanel>
  );
}

export const ProjectBars = ({ rows, params, className }: { rows: ProjectRow[]; params: URLSearchParams; className?: string }) => (
  <ChartPanel title="Net savings by project" src={<Src of="estimate" />} className={className} rows={rows} cols={projectCols(params)}>
    <Bars format={compact} rows={[...rows].sort((a, b) => b.net - a.net).map((p) => ({ key: p.id, label: p.id, value: p.net,
      href: href("overview", withParams(params, { project: p.id })), detail: `${pct(share(p.net, p.original))} of ${int(p.original)} tokens, ${int(p.sessions)} sessions` }))} />
  </ChartPanel>
);
export const ModelBars = ({ rows, params, className }: { rows: ModelRow[]; params: URLSearchParams; className?: string }) => (
  <ChartPanel title="Net savings by model" src={<Src of="estimate" />} className={className} rows={rows} cols={modelCols(params)}>
    <Bars format={compact} rows={[...rows].sort((a, b) => b.net - a.net).map((m) => ({ key: m.model, label: m.model, value: m.net,
      href: m.model === NO_MODEL ? undefined : href("overview", withParams(params, { model: m.model })), detail: `${pct(share(m.net, m.original))} of ${int(m.original)} tokens` }))} />
  </ChartPanel>
);

export function UsageParts({ u }: { u: UsageTotals }) {
  return (
    <div className="flex flex-col gap-4">
      <Parts name="Provider-reported tokens" format={int} parts={[
        { name: "Cache read", value: u.cache_read, color: "#0e9f6e" }, { name: "Cache write", value: u.cache_write, color: "#c2571a" },
        { name: "Input, not cached", value: u.input, color: "#2b7fd4" }, { name: "Output", value: u.output, color: "#d6428a" },
      ]} />
      <p className="text-xs text-muted">
        {int(u.responses)} model responses. {u.cache_hit_rate === null ? "The provider did not report a cache hit rate." : `${pct(u.cache_hit_rate * 100)} of input came from the cache.`}
        {u.reasoning !== null && ` ${int(u.reasoning)} of the output tokens were reasoning.`}
      </p>
    </div>
  );
}

export function SessionTimeline({ s, title: name = "Net savings through the session", className }: { s: SessionDetail; title?: string; className?: string }) {
  const p = s.timeline;
  const clock = (ts: number) => new Date(ts).toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit", hour12: false });
  return (
    <ChartPanel title={name} src={<Src of="estimate" />} className={className} rows={p}
      cols={[{ key: "ts", label: "Time", value: (r) => new Date(r.ts).toISOString(), render: (r) => dateTime(r.ts) },
        { key: "original", label: "Original", num: true, src: "estimate", value: (r) => r.original, render: (r) => int(r.original) },
        { key: "optimized", label: "Optimized", num: true, src: "estimate", value: (r) => r.optimized, render: (r) => int(r.optimized) },
        { key: "net_total", label: "Net saved so far", num: true, src: "estimate", value: (r) => r.net_total, render: (r) => <Net n={r.net_total} /> }]}>
      {p.length === 1 ? <p className="py-6 text-sm text-muted">One event so far: <b className="num text-text">{int(p[0]!.net_total)}</b> net tokens saved.</p> :
        <TimeChart name={name} labels={p.map((x) => clock(x.ts))} kind="line" format={compact} full={int} series={[{ name: "net tokens", color: "var(--series)", values: p.map((x) => x.net_total) }]} />}
    </ChartPanel>
  );
}
