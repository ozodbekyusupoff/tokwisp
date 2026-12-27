import { useState } from "react";
import { readBench, type Bench, type Fixture } from "../lib/bench";
import { int, pct, share, title } from "../lib/format";
import type { Column } from "../lib/table";
import { useApi } from "../lib/use-api";
import { ChartPanel, Load, Panel, Src } from "../ui/basics";
import { Bars } from "../ui/charts";
import { Table } from "../ui/table";
import { Net } from "./shared";

const src = <Src of="benchmark" />;
const saved = (r: { original: number; optimized: number }) => share(r.original - r.optimized, r.original);
const tokens = <T extends { original: number; optimized: number }>(): Column<T>[] => [
  { key: "original", label: "Original", num: true, src: "benchmark", value: (r) => r.original, render: (r) => int(r.original) },
  { key: "optimized", label: "Optimized", num: true, src: "benchmark", value: (r) => r.optimized, render: (r) => int(r.optimized) },
  { key: "percent", label: "Share saved", num: true, src: "benchmark", value: saved, render: (r) => <Net n={saved(r)} format={pct} /> },
];
const facts = <T extends { facts: number; lost: number }>(): Column<T>[] => [
  { key: "facts", label: "Facts checked", num: true, src: "benchmark", value: (r) => r.facts },
  { key: "lost", label: "Facts lost", num: true, src: "benchmark", value: (r) => r.lost, render: (r) => <span className={r.lost ? "text-bad" : ""}>{r.lost}</span> },
];
const fixtureCols: Column<Fixture>[] = [
  { key: "name", label: "Test output", value: (r) => r.name }, { key: "kind", label: "Kind", value: (r) => r.kind }, { key: "mode", label: "Mode", value: (r) => r.mode, render: (r) => title(r.mode) },
  ...tokens<Fixture>(), ...facts<Fixture>(), { key: "missing", label: "Lost text", value: (r) => r.missing },
];

function Offline({ b }: { b: Bench }) {
  const [mode, setMode] = useState(b.modes.some((m) => m.mode === "balanced") ? "balanced" : b.modes[0]!.mode);
  const list = b.fixtures.filter((f) => f.mode === mode).sort((x, y) => y.percent - x.percent);
  const checked = b.modes.filter((m) => m.facts > 0);
  return (
    <>
      <div className="grid gap-4 xl:grid-cols-2">
        <ChartPanel title="Tokens removed by mode" src={src} note="Over all test outputs together." rows={b.modes} cols={[{ key: "mode", label: "Mode", value: (r) => r.mode, render: (r) => title(r.mode) }, ...tokens<typeof b.modes[number]>()]}>
          <Bars format={pct} max={100} rows={b.modes.map((m) => ({ key: m.mode, label: title(m.mode), value: saved(m), detail: `${int(m.original)} to ${int(m.optimized)} tokens` }))} />
        </ChartPanel>
        <ChartPanel title="Quality: facts kept by mode" src={src} note="Errors, paths and values that must still be in the shortened text." rows={checked} cols={[{ key: "mode", label: "Mode", value: (r) => r.mode, render: (r) => title(r.mode) }, ...facts<typeof b.modes[number]>()]}>
          <Bars format={pct} max={100} rows={checked.map((m) => ({ key: m.mode, label: title(m.mode), value: share(m.facts - m.lost, m.facts), detail: `${int(m.facts - m.lost)} of ${int(m.facts)} facts kept` }))} />
        </ChartPanel>
      </div>
      <Panel title="Tokens removed per test output" src={src} actions={
        <select className="field shrink-0" aria-label="Mode" value={mode} onChange={(e) => setMode(e.target.value)}>{b.modes.map((m) => <option key={m.mode} value={m.mode}>{title(m.mode)}</option>)}</select>}>
        <Bars format={pct} max={100} limit={list.length} rows={list.map((f) => ({ key: f.name, label: f.name, value: f.percent, detail: `${int(f.original)} to ${int(f.optimized)} tokens, ${f.facts - f.lost} of ${f.facts} facts kept` }))} />
      </Panel>
      <Panel title="All results"><Table name="Offline benchmark" rows={b.fixtures} cols={fixtureCols} facets={["mode", "kind"]} /></Panel>
    </>
  );
}

export function BenchmarksPage() {
  return (
    <Load of={useApi<unknown[]>("/api/benchmarks", false)}>{(files) => files.length === 0 ? (
      <Panel title="No benchmark results in this build">
        <p className="max-w-[62ch] text-sm text-muted">Results are added to the program when it is built. To measure compression on the bundled test outputs yourself, run <code className="num text-text">tokwisp benchmark</code>.</p>
      </Panel>
    ) : <>{files.map(readBench).map((b, i) => (
      <section key={i} className="flex flex-col gap-4 not-first:mt-6" aria-label={b.name}>
        <Panel title={b.name} src={src} note="Fixed test tasks. Your own projects can give different results.">
          <dl className="grid gap-x-8 gap-y-2 text-sm sm:grid-cols-2">
            {b.facts.map(([k, v]) => (
              <div key={k} className="flex justify-between gap-4 border-b border-line/60 pb-2">
                <dt className="shrink-0 text-muted">{k}</dt>
                <dd className={`min-w-0 text-right break-words ${typeof v === "number" ? "num" : ""}`}>{typeof v === "number" ? v.toLocaleString("en-US", { maximumFractionDigits: 4 }) : typeof v === "boolean" ? (v ? "Yes" : "No") : v}</dd>
              </div>
            ))}
          </dl>
        </Panel>
        {b.arms.length > 0 && (
          <ChartPanel title="Quality: tasks passed" src={src} rows={b.arms} cols={[
            { key: "name", label: "Setup", value: (r) => r.name }, { key: "passed", label: "Passed", num: true, src: "benchmark", value: (r) => r.passed }, { key: "runs", label: "Runs", num: true, src: "benchmark", value: (r) => r.runs },
          ]}>
            <Bars format={pct} max={100} rows={b.arms.map((a) => ({ key: a.name, label: a.name, value: (a.passed / a.runs) * 100, detail: `${a.passed} of ${a.runs} runs passed` }))} />
          </ChartPanel>
        )}
        {b.fixtures.length > 0 && <Offline b={b} />}
        {b.tables.map((t) => <Panel key={t.name} title={t.name} src={src}><Table name={`${b.name} ${t.name}`} rows={t.rows} cols={t.cols} /></Panel>)}
      </section>
    ))}</>}</Load>
  );
}
