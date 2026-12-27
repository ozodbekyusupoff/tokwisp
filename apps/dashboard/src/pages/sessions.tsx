import { useEffect, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { ago, dateTime, duration, int, pct, share, time } from "../lib/format";
import { href } from "../lib/route";
import type { Session, SessionDetail, TokEvent } from "../lib/types";
import { useApi } from "../lib/use-api";
import { AllExact, Empty, Load, Panel, Src, Stat, Stats } from "../ui/basics";
import { Table } from "../ui/table";
import { agentName, amount, eventCols, Net, sessionCols, SessionTimeline, Techniques, UsageParts, type PageProps } from "./shared";

function SessionStats({ s, className }: { s: Session | SessionDetail; className?: string }) {
  return (
    <Stats className={className}>
      <Stat label="Net saved" value={<Net n={s.net} />} src={<Src of="estimate" />} sub={s.original > 0 ? `${pct(share(s.net, s.original))} of ${int(s.original)}` : "No tool output recorded"} />
      <Stat label="Saved" value={<Net n={s.saved_usd} format={amount} />} src={<Src of="money" />} />
      <Stat label="Model usage" value={amount(s.actual_usd)} src={<Src of="money" />} />
      <Stat label="Length" value={duration(s.started, s.ended)} src={<Src of="measured" />} />
    </Stats>
  );
}

export function SessionsPage({ params, query, id }: PageProps) {
  return id ? <Detail id={id} params={params} /> : <History params={params} query={query} />;
}

const History = ({ params, query }: Omit<PageProps, "id">) => (
  <Load of={useApi<Session[]>(query === null ? null : "/api/sessions" + query)}>{(rows) => (
    <Panel title="Session history" note="Choose a start time to open the session.">
      <Table name="Sessions" rows={rows} cols={sessionCols(params)} rowKey={(r) => r.id} facets={["agent", "state"]} sort={{ key: "started", desc: true }} />
    </Panel>
  )}</Load>
);

const Detail = ({ id, params }: { id: string; params: URLSearchParams }) => (
  <>
    <a className="link mb-4 inline-flex items-center gap-1.5 text-sm" href={href("sessions", params)}><ArrowLeft size={14} aria-hidden />All sessions</a>
    <Load of={useApi<SessionDetail>("/api/session?id=" + encodeURIComponent(id))}>{(s) => (
      <AllExact value={s.timeline.length > 0 && s.timeline.length === s.events.length && s.events.every((e) => e.method === "exact")}>
        <section className="panel overflow-hidden" aria-label="Session summary">
          <div className="p-4 sm:p-5">
            <h2 className="text-lg font-semibold">{s.project} {s.live && <span className="ml-1 text-sm font-medium text-good">Live</span>}</h2>
            <p className="mt-1 text-sm text-muted">{agentName(s)}, {s.model ?? "model not reported"}. Started {dateTime(s.started)}.</p>
            <p className="num mt-1 text-xs break-all text-muted">{s.id}</p>
          </div>
          <SessionStats s={s} className="border-t border-line" />
        </section>
        <SessionTimeline s={s} />
        <div className="grid gap-4 xl:grid-cols-2">
          <Techniques rows={s.techniques} />
          <Panel title="What the model processed" src={<Src of="provider" />}>
            {s.usage.responses ? <UsageParts u={s.usage} /> : <Empty>The provider reported no usage for this session.</Empty>}
          </Panel>
        </div>
        <Panel title="Events" note="The last 200 events of this session.">
          <Table name={`Session ${s.id.slice(0, 8)} events`} rows={s.events} cols={eventCols} rowKey={(r) => r.id} facets={["source", "method"]} sort={{ key: "ts", desc: true }} />
        </Panel>
      </AllExact>
    )}</Load>
  </>
);

/** Re-renders every 5 s so "12s ago" stays true without new data. */
function useNow() {
  const [now, set] = useState(Date.now);
  useEffect(() => { const t = setInterval(() => set(Date.now()), 5000); return () => clearInterval(t); }, []);
  return now;
}

function LiveSession({ s, now, params }: { s: Session; now: number; params: URLSearchParams }) {
  const d = useApi<SessionDetail>("/api/session?id=" + encodeURIComponent(s.id));
  return (
    <section className="flex flex-col gap-4" aria-label={`Live session in ${s.project}`}>
      <div className="panel overflow-hidden">
        <div className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-1 p-4 sm:px-5">
          <h2 className="min-w-0 truncate text-base font-semibold"><a className="hover:text-link hover:underline" href={href("sessions", params, s.id)}>{s.project}</a></h2>
          <p className="text-sm text-muted">{agentName(s)}, {s.model ?? "model not reported"}. Last activity {ago(s.ended, now)}</p>
        </div>
        <SessionStats s={s} className="border-t border-line" />
      </div>
      {d.data && <SessionTimeline s={d.data} title={`Net savings in ${s.project}`} />}
    </section>
  );
}

const SHOWN = 4;
export function LivePage({ params }: PageProps) {
  const now = useNow();
  const events = useApi<TokEvent[]>("/api/events?limit=50");
  return (
    <Load of={useApi<Session[]>("/api/sessions")}>{(all) => {
      const live = all.filter((s) => s.live).sort((a, b) => b.ended - a.ended);
      return (
        <>
          {live.length === 0 && (
            <Panel title="No session is live">
              <p className="max-w-[62ch] text-sm text-muted">A session shows up here within two minutes of its last tool call or model response. Start your agent in a project where TokWisp is on.</p>
            </Panel>
          )}
          {live.length > 0 && <div className={live.length > 1 ? "grid gap-4 xl:grid-cols-2" : ""}>{live.slice(0, SHOWN).map((s) => <LiveSession key={s.id} s={s} now={now} params={params} />)}</div>}
          {live.length > SHOWN && <p className="text-sm text-muted">{live.length - SHOWN} more live sessions are in the <a className="link" href={href("sessions", params)}>session list</a>.</p>}
          {events.data && (
            <Panel title="Latest events" note="The newest 50 events from every session.">
              <Table name="Latest events" plain rows={events.data} rowKey={(r) => r.id}
                cols={[{ key: "ts", label: "Time", value: (r) => r.ts, render: (r) => <span className="num">{time(r.ts)}</span> }, { key: "project", label: "Project", value: (r) => r.project },
                  ...eventCols.filter((c) => ["tool", "original_tokens", "net", "method", "latency", "techniques"].includes(c.key))]} />
            </Panel>
          )}
        </>
      );
    }}</Load>
  );
}
