import { Component, createContext, useContext, useId, useState, type ReactNode } from "react";
import { ApiError } from "../lib/api";
import { pct } from "../lib/format";
import type { Loaded } from "../lib/use-api";
import type { Source } from "../lib/table";
import { Table } from "./table";
import type { Column } from "../lib/table";

const SOURCES: Record<Source, [string, string]> = {
  provider: ["Provider-reported", "Taken from the usage numbers in the model provider's own responses."],
  exact: ["Exactly counted", "Counted by TokWisp, not estimated."],
  estimate: ["Estimated", "Token counts from a local estimator, because the provider's tokenizer is not available offline."],
  money: ["API-equivalent estimate", "Tokens multiplied by public API prices. Not a bill, and not what a subscription saved."],
  measured: ["Measured here", "Timed or read by TokWisp on this computer."],
  benchmark: ["Benchmark", "Measured in a benchmark run on fixed test tasks, not on your work."],
};
export const sourceName = (s: Source) => SOURCES[s][0];
export const sourceList = Object.values(SOURCES);

/** True where every event behind the token counts was counted exactly, so "Estimated" would be wrong. */
export const AllExact = createContext(false);
export const useSource = () => {
  const exact = useContext(AllExact);
  return <S extends Source | undefined>(s: S) => (exact && s === "estimate" ? "exact" : s);
};

/** Tells where the number beside it comes from. */
export function Src({ of, note }: { of: Source; note?: string }) {
  const [name, help] = SOURCES[useSource()(of)];
  return <span className="text-xs text-muted" title={help}>{name}{note ? `, ${note}` : ""}</span>;
}

/** Token totals can mix exact and estimated counts; the label says how much of each. */
export const tokenSource = (exactShare: number): { of: Source; note?: string } =>
  exactShare >= 1 ? { of: "exact" } : exactShare >= 0.001 ? { of: "estimate", note: `${pct(Math.floor(exactShare * 1000) / 10)} of events exactly counted` } : { of: "estimate" };

export function Panel({ title, src, note, actions, children, className = "" }: {
  title: string; src?: ReactNode; note?: ReactNode; actions?: ReactNode; children: ReactNode; className?: string;
}) {
  const id = useId();
  return (
    <section aria-labelledby={id} className={`panel flex flex-col p-4 sm:p-5 ${className}`}>
      <header className="mb-4 flex items-start justify-between gap-3">
        <div className="min-w-0">
          <h2 id={id} className="text-[0.9375rem] font-semibold">{title}</h2>
          {src}
          {note && <p className="mt-1 max-w-[68ch] text-sm text-muted">{note}</p>}
        </div>
        {actions}
      </header>
      {children}
    </section>
  );
}

/** A chart with its table twin behind one button. */
export function ChartPanel<T>({ rows, cols, children, ...p }: {
  title: string; src: ReactNode; note?: ReactNode; className?: string; rows: T[]; cols: Column<T>[]; children: ReactNode;
}) {
  const [table, setTable] = useState(false);
  return (
    <Panel {...p} actions={rows.length > 0 &&
      <button className="btn" aria-label={`Show ${p.title} as ${table ? "chart" : "table"}`} onClick={() => setTable(!table)}>{table ? "Chart" : "Table"}</button>}>
      {rows.length === 0 ? <Empty>Nothing recorded for this range and these filters.</Empty>
        : table ? <Table name={p.title} rows={rows} cols={cols} /> : children}
    </Panel>
  );
}

export function Stat({ label, value, src, sub, tone = "" }: { label: string; value: ReactNode; src: ReactNode; sub?: ReactNode; tone?: string }) {
  return (
    <div className="min-w-0 p-4 sm:px-5">
      <dt className="text-sm text-muted">{label}</dt>
      <dd>
        <div className={`num mt-1 text-lg font-medium whitespace-nowrap sm:text-xl ${tone}`}>{value}</div>
        <div className="mt-1 leading-snug">{src}</div>
        {sub && <div className="mt-1 text-xs text-muted">{sub}</div>}
      </dd>
    </div>
  );
}
/** Hairline-divided row of numbers. */
export const Stats = ({ children, className = "" }: { children: ReactNode; className?: string }) => (
  <dl className={`stats ${className}`}>{children}</dl>
);

export const Empty = ({ children }: { children: ReactNode }) => <p className="py-8 text-center text-sm text-muted">{children}</p>;

export function Notice({ tone = "warn", children, role }: { tone?: "warn" | "bad" | "good" | "muted"; children: ReactNode; role?: "alert" | "status" }) {
  const color = { warn: "text-warn", bad: "text-bad", good: "text-good", muted: "text-muted" }[tone];
  return <div role={role} className={`panel px-4 py-3 text-sm ${color}`}>{children}</div>;
}

/** Loading, error, stale and empty handling for one request. */
export function Load<T>({ of, children }: { of: Loaded<T>; children: (data: T) => ReactNode }) {
  if (of.data === null)
    return of.error ? (
      <div role="alert" className="panel flex flex-col items-start gap-3 p-5">
        <p className="font-medium">{(of.error as ApiError).kind === "auth" ? "This page is not connected" : "Could not load this page"}</p>
        <p className="max-w-[60ch] text-sm text-muted">{of.error.message}</p>
        <button className="btn" onClick={of.reload}>Try again</button>
      </div>
    ) : (
      <div role="status" className="flex flex-col gap-4">
        <span className="sr-only">Loading</span>
        {["h-44", "h-72", "h-56"].map((h) => <div key={h} className={`panel ${h} animate-pulse`} />)}
      </div>
    );
  return (
    <div aria-busy={of.stale} className={`flex flex-col gap-4 transition-opacity ${of.stale ? "opacity-50" : ""}`}>
      {of.error && (
        <Notice tone="bad" role="alert">
          {of.error.message} Showing the last answer{of.at ? ` from ${new Date(of.at).toLocaleTimeString("en-US", { hour12: false })}` : ""}.
        </Notice>
      )}
      {children(of.data)}
    </div>
  );
}

export class Boundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) { return { error }; }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div role="alert" className="panel p-5">
        <p className="font-medium">This page could not be drawn</p>
        <p className="mt-2 text-sm text-muted">The data has an unexpected shape: {this.state.error.message}. Your stored data is not affected.</p>
        <button className="btn mt-3" onClick={() => this.setState({ error: null })}>Try again</button>
      </div>
    );
  }
}
