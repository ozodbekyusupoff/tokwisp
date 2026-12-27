import type { ReactNode } from "react";
import { compact, int, ms, pct, price, share } from "../lib/format";
import { href } from "../lib/route";
import type { Overview, Pricing, Rates, Session, SessionDetail, TokEvent } from "../lib/types";
import type { Column } from "../lib/table";
import { useApi } from "../lib/use-api";
import { AllExact, Empty, Load, Notice, Panel, Src, Stat, Stats } from "../ui/basics";
import { Table } from "../ui/table";
import {
  CumulativeSavings, DailySavings, Effectiveness, ModelBars, Net, OriginalVsOptimized, ProjectBars, SessionTimeline, Techniques, UsageParts,
  eventCols, modelCols, projectCols, sessionCols, amount, srcOf, toolCols, type PageProps,
} from "./shared";

const NothingYet = () => (
  <Panel title="Nothing recorded for this range">
    <p className="max-w-[62ch] text-sm text-muted">TokWisp records an event each time it shortens a tool output for your agent. Choose a longer range or clear the filters. If this is a new install, run <code className="num text-text">tokwisp doctor</code> to check that your agent is connected.</p>
  </Panel>
);

function WithOverview({ query, children }: { query: string | null; children: (o: Overview) => ReactNode }) {
  return (
    <Load of={useApi<Overview>(query === null ? null : "/api/overview" + query)}>{(o) => o.totals.events === 0 && o.usage.responses === 0
      ? <NothingYet /> : <AllExact value={o.totals.exact_share >= 1}>{children(o)}</AllExact>}</Load>
  );
}
/** The API sends 0 when no event was timed. */
const took = (n: number) => (n > 0 ? ms(n) : "Not measured");

/** Two bars on one scale: what tools produced, and what was sent instead, TokWisp's own tokens included. */
function Ledger({ o }: { o: Overview }) {
  const t = o.totals, sent = t.optimized + t.overhead, max = Math.max(t.original, sent, 1);
  const w = (n: number) => ({ width: `${(n / max) * 100}%` });
  return (
    <section aria-label="Token ledger" className="panel overflow-hidden">
      <div className="grid gap-6 p-4 sm:p-6 lg:grid-cols-[auto_minmax(0,1fr)] lg:items-center lg:gap-12">
        <div>
          <h2 className="text-sm text-muted">Net tokens saved</h2>
          <p className={`num mt-1 text-[2.75rem] leading-none font-medium sm:text-[3.25rem] ${t.net < 0 ? "text-warn" : ""}`} title={int(t.net)}>{compact(t.net)}</p>
          <p className="mt-3 text-sm"><Net n={share(t.net, t.original)} format={pct} /> <span className="text-muted">of the original output</span></p>
          {srcOf(o)}
        </div>
        <div className="flex min-w-0 flex-col gap-4">
          <div>
            <p className="mb-1.5 flex justify-between gap-3 text-sm"><span className="text-muted">Original</span><span className="num">{int(t.original)}</span></p>
            <div className="h-5"><div className="bar-h h-full bg-before" style={w(t.original)} /></div>
          </div>
          <div>
            <p className="mb-1.5 flex justify-between gap-3 text-sm"><span className="text-muted">Sent after TokWisp</span><span className="num">{int(sent)}</span></p>
            <div className="flex h-5 gap-0.5">
              <div className="min-w-0.5 bg-series" style={w(t.optimized)} />
              {t.overhead > 0 && <div className="bar-h bg-neg" style={w(t.overhead)} />}
            </div>
          </div>
          <ul className="flex flex-wrap gap-x-5 gap-y-1 text-xs text-muted">
            <li className="flex items-center gap-1.5"><span className="size-2.5 rounded-[3px] bg-series" />Optimized <span className="num text-text">{int(t.optimized)}</span></li>
            <li className="flex items-center gap-1.5"><span className="size-2.5 rounded-[3px] bg-neg" />TokWisp overhead <span className="num text-text">{int(t.overhead)}</span></li>
          </ul>
        </div>
      </div>
      <Stats className="border-t border-line">
        <Stat label="Saved, with cached re-reads" value={<Net n={o.cost.saved_with_rereads} format={amount} />} src={<Src of="money" />} />
        <Stat label="Model usage" value={amount(o.cost.actual)} src={<Src of="money" />} />
        <Stat label="Cache hit rate" value={o.usage.cache_hit_rate === null ? "Not reported" : pct(o.usage.cache_hit_rate * 100)} src={<Src of="provider" />} />
        <Stat label="Sessions" value={int(t.sessions)} src={<Src of="exact" />} />
        <Stat label="Time added per event" value={took(t.latency_ms_median)} src={<Src of="measured" note="median" />} />
      </Stats>
    </section>
  );
}
const Worse = ({ o }: { o: Overview }) => o.totals.net < 0 && (
  <Notice>TokWisp added more tokens than it removed in this range. The Optimizations page shows which tools caused it.</Notice>
);

export function OverviewPage({ params, query }: PageProps) {
  const recent = useApi<Session[]>(query === null ? null : "/api/sessions" + query);
  const session = params.get("range") === "session" ? new URLSearchParams(query ?? "").get("session") : null;
  const detail = useApi<SessionDetail>(session && "/api/session?id=" + encodeURIComponent(session));
  return (
    <WithOverview query={query}>{(d) => (
      <>
        <Worse o={d} />
        <Ledger o={d} />
        {session ? detail.data && <SessionTimeline s={detail.data} /> : (
          <div className="grid gap-4 xl:grid-cols-[3fr_2fr]"><OriginalVsOptimized o={d} /><CumulativeSavings o={d} /></div>
        )}
        <div className="grid gap-4 xl:grid-cols-2"><Techniques rows={d.techniques} /><ProjectBars rows={d.projects} params={params} /></div>
        {recent.data && (
          <Panel title="Recent sessions" actions={<a className="btn" href={href("sessions", params)}>All sessions</a>}>
            <Table name="Recent sessions" plain rowKey={(s) => s.id} rows={[...recent.data].sort((a, b) => b.started - a.started).slice(0, 5)}
              cols={sessionCols(params).filter((c) => !["id", "minutes", "events", "actual_usd"].includes(c.key))} />
          </Panel>
        )}
      </>
    )}</WithOverview>
  );
}

export function TokensPage({ query }: PageProps) {
  return (
    <WithOverview query={query}>{(o) => {
      const t = o.totals, src = srcOf(o);
      return (
        <>
          <Worse o={o} />
          <Stats className="panel">
            <Stat label="Original" value={int(t.original)} src={src} />
            <Stat label="Optimized" value={int(t.optimized)} src={src} />
            <Stat label="Overhead" value={int(t.overhead)} src={src} sub={`${pct(share(t.overhead, t.original))} of the original`} />
            <Stat label="Net saved" value={<Net n={t.net} />} src={src} sub={`${pct(share(t.net, t.original))} of the original`} />
          </Stats>
          <OriginalVsOptimized o={o} />
          <div className="grid gap-4 xl:grid-cols-2"><DailySavings o={o} unit="tokens" /><CumulativeSavings o={o} /></div>
          <div className="grid gap-4 xl:grid-cols-2">
            <Panel title="What the model processed" src={<Src of="provider" />}>
              {o.usage.responses ? <UsageParts u={o.usage} /> : <Empty>No provider-reported usage for this range.</Empty>}
            </Panel>
            <Panel title="Did the saving reach the model?" src={src}>
              <Table name="Reach" plain rows={[
                { where: "Replaced before the model read it", ...t.reach.model }, { where: "Printed by the command line; a model may not have read it", ...t.reach.printed },
              ]} cols={[
                { key: "where", label: "Where", value: (r) => r.where, render: (r) => <span className="whitespace-normal">{r.where}</span> },
                { key: "original", label: "Original", num: true, value: (r) => r.original, render: (r) => int(r.original) },
                { key: "net", label: "Net saved", num: true, value: (r) => r.net, render: (r) => <Net n={r.net} /> },
              ]} />
            </Panel>
          </div>
          <Panel title="Tools"><Table name="Tools" rows={o.tools} cols={toolCols} rowKey={(r) => r.tool} sort={{ key: "net", desc: true }} /></Panel>
        </>
      );
    }}</WithOverview>
  );
}

interface PriceRow extends Rates { id: string; provider: string; verified: string }
const rate = (key: "input" | "cache_read" | "cache_write_5m" | "output", label: string): Column<PriceRow> =>
  ({ key, label, num: true, value: (r) => r[key] ?? null, render: (r) => price(r[key]) });

export function CostPage({ params, query }: PageProps) {
  const pricing = useApi<Pricing>("/api/pricing", false);
  const prices: PriceRow[] = Object.values(pricing.data?.providers ?? {}).flatMap((p) => Object.entries(p.models).map(([id, m]) => ({ ...m, id, provider: p.name, verified: p.verified })));
  return (
    <WithOverview query={query}>{(o) => (
      <>
        <Notice tone="muted">These are API-equivalent estimates: tokens multiplied by public API prices. If you pay for a subscription, they are neither your bill nor money you got back.</Notice>
        <Stats className="panel">
          <Stat label="Model usage" value={amount(o.cost.actual)} src={<Src of="money" />} sub="From provider-reported tokens" />
          <Stat label="Saved on first pass" value={<Net n={o.cost.saved_first_pass} format={amount} />} src={<Src of="money" />} sub="Each removed token counted once" />
          <Stat label="Saved with re-reads" value={<Net n={o.cost.saved_with_rereads} format={amount} />} src={<Src of="money" />} sub="Plus cache reads that later responses avoided" />
          <Stat label="Without TokWisp" value={amount(o.cost.baseline)} src={<Src of="money" />} sub="Usage plus saved with re-reads" />
        </Stats>
        {o.cost.unpriced_models.length > 0 && (
          <Notice>No public price is known for {o.cost.unpriced_models.join(", ")}. Their tokens are counted, but they are left out of every amount here.</Notice>
        )}
        <DailySavings o={o} unit="usd" />
        <Panel title="Cost by model"><Table name="Cost by model" plain rows={o.models} cols={modelCols(params)} rowKey={(r) => r.model} sort={{ key: "actual_usd", desc: true }} /></Panel>
        <Panel title="Cost by project"><Table name="Cost by project" plain rows={o.projects} cols={projectCols(params)} rowKey={(r) => r.id} sort={{ key: "saved_usd", desc: true }} /></Panel>
        {pricing.data && (
          <Panel title="Price list" note={`USD per million tokens, from the providers' public price pages. Price list ${pricing.data.version}.`}>
            <Table name="Prices" rows={prices} rowKey={(r) => r.provider + r.id} facets={["provider"]} cols={[
              { key: "id", label: "Model", value: (r) => r.id }, { key: "provider", label: "Provider", value: (r) => r.provider },
              rate("input", "Input"), rate("cache_read", "Cache read"), rate("cache_write_5m", "Cache write"), rate("output", "Output"),
              { key: "verified", label: "Checked", value: (r) => r.verified, render: (r) => <span className="num">{r.verified}</span> },
            ]} />
          </Panel>
        )}
      </>
    )}</WithOverview>
  );
}

export function OptimizationsPage({ query }: PageProps) {
  const events = useApi<TokEvent[]>(query === null ? null : `/api/events${query}${query ? "&" : "?"}limit=500`);
  return (
    <WithOverview query={query}>{(o) => (
      <>
        <Worse o={o} />
        <Stats className="panel">
          <Stat label="Events" value={int(o.totals.events)} src={<Src of="exact" />} />
          <Stat label="Overhead" value={int(o.totals.overhead)} src={srcOf(o)} sub={`${pct(share(o.totals.overhead, o.totals.original))} of the original`} />
          <Stat label="Full text requested" value={int(o.totals.expansions)} src={<Src of="exact" />} sub={`${pct(share(o.totals.expansions, o.totals.events))} of events`} />
          <Stat label="Time added, median" value={took(o.totals.latency_ms_median)} src={<Src of="measured" />} />
          <Stat label="Time added, 95th percentile" value={took(o.totals.latency_ms_p95)} src={<Src of="measured" />} />
        </Stats>
        <div className="grid gap-4 xl:grid-cols-2"><Techniques rows={o.techniques} /><Effectiveness rows={o.tools} /></div>
        {events.data && <Panel title="Events" note="The newest 500 events. Privacy has an export of all of them.">
          <Table name="Events" rows={events.data} cols={eventCols} rowKey={(r) => r.id} facets={["source", "method"]} sort={{ key: "ts", desc: true }} />
        </Panel>}
      </>
    )}</WithOverview>
  );
}

export const ProjectsPage = ({ params, query }: PageProps) => (
  <WithOverview query={query}>{(o) => (
    <>
      <ProjectBars rows={o.projects} params={params} />
      <Panel title="All projects" note="Choose a project to filter every page by it."><Table name="Projects" rows={o.projects} cols={projectCols(params)} rowKey={(r) => r.id} sort={{ key: "net", desc: true }} /></Panel>
    </>
  )}</WithOverview>
);
export const ModelsPage = ({ params, query }: PageProps) => (
  <WithOverview query={query}>{(o) => (
    <>
      <div className="grid gap-4 xl:grid-cols-2">
        <ModelBars rows={o.models} params={params} />
        <Panel title="What the models processed" src={<Src of="provider" />}>
          {o.usage.responses ? <UsageParts u={o.usage} /> : <Empty>No provider-reported usage for this range.</Empty>}
        </Panel>
      </div>
      <Panel title="All models" note="Choose a model to filter every page by it."><Table name="Models" rows={o.models} cols={modelCols(params)} rowKey={(r) => r.model} facets={["provider"]} sort={{ key: "net", desc: true }} /></Panel>
    </>
  )}</WithOverview>
);
