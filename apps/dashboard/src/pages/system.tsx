import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { request, save, send } from "../lib/api";
import { bytes, int } from "../lib/format";
import type { Config, Privacy } from "../lib/types";
import { useApi } from "../lib/use-api";
import { Load, Notice, Panel, Src, Stat, Stats } from "../ui/basics";

function Row({ label, help, children }: { label: string; help: ReactNode; children: ReactNode }) {
  return (
    <label className="grid gap-2 border-t border-line py-3.5 first:border-t-0 first:pt-0 last:pb-0 sm:grid-cols-[minmax(0,1fr)_15rem] sm:items-center sm:gap-8">
      <span>
        <span className="block text-sm font-medium">{label}</span>
        <span className="mt-0.5 block text-sm text-muted">{help}</span>
      </span>
      <span className="flex sm:justify-end">{children}</span>
    </label>
  );
}
const Check = ({ value, set }: { value: boolean; set: (v: boolean) => void }) =>
  <input type="checkbox" className="size-5 accent-primary" checked={value} onChange={(e) => set(e.target.checked)} />;
const Num = ({ value, set, min, max }: { value: number; set: (v: number) => void; min: number; max: number }) =>
  <input type="number" className="field num w-full" required step={1} min={min} max={max} value={Number.isNaN(value) ? "" : value} onChange={(e) => set(e.target.valueAsNumber)} />;
const Pick = ({ value, set, options }: { value: string; set: (v: string) => void; options: [string, string, boolean?][] }) => (
  <select className="field w-full" value={value} onChange={(e) => set(e.target.value)}>
    {options.map(([v, l, off]) => <option key={v} value={v} disabled={off}>{l}</option>)}
  </select>
);

/** Only the changed top-level keys, so a setting changed elsewhere meanwhile is not written back. */
export const changed = (from: Config, to: Config) =>
  Object.fromEntries(Object.entries(to).filter(([k, v]) => JSON.stringify(v) !== JSON.stringify(from[k as keyof Config])));

function Form({ config, theme, setTheme }: { config: Config; theme: string; setTheme: (t: string) => void }) {
  const [saved, setSaved] = useState(config);
  const [c, set] = useState(config);
  const [words, setWords] = useState(config.exclude.join(" "));
  const [state, setState] = useState<{ tone: "good" | "bad"; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const put = (p: Partial<Config>) => { setState(null); set({ ...c, ...p }); };
  const next = { ...c, exclude: words.split(/[\s,]+/).filter(Boolean) };
  const diff = changed(saved, next), dirty = Object.keys(diff).length > 0;

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const now: Config = await (await send("PUT", "/api/config", diff)).json();
      setSaved(now); set(now); setWords(now.exclude.join(" "));
      setState({ tone: "good", text: "Settings saved. They apply from the next tool call." });
    } catch (err) {
      setState({ tone: "bad", text: `Not saved. ${(err as Error).message}` });
    }
    setBusy(false);
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-4">
      <Panel title="Compression"><div>
        <Row label="TokWisp is on" help="When off, tool outputs reach your agent unchanged."><Check value={c.enabled} set={(v) => put({ enabled: v })} /></Row>
        <Row label="Mode" help="Errors, warnings, file paths and exit codes are kept in every mode.">
          <Pick value={c.mode} set={(v) => put({ mode: v })} options={[["safe", "Safe"], ["balanced", "Balanced"], ["aggressive", "Aggressive"], ["auto", "Auto"], ["extreme", "Extreme", !c.extreme_opt_in]]} />
        </Row>
        <Row label="Allow extreme mode" help="Extreme leaves out the most text. Your agent may need to ask for the full text more often.">
          <Check value={c.extreme_opt_in} set={(v) => put({ extreme_opt_in: v, mode: !v && c.mode === "extreme" ? "aggressive" : c.mode })} />
        </Row>
        <Row label="Smallest output to shorten" help="In estimated tokens. Shorter outputs pass through untouched."><Num value={c.min_tokens} set={(v) => put({ min_tokens: v })} min={0} max={1_000_000} /></Row>
        <Row label="Rewrite noisy commands" help="Runs builds and tests through tokwisp run, so your agent gets the short output at once. Automatic does this only where it cannot cause an extra permission prompt.">
          <Pick value={c.wrap} set={(v) => put({ wrap: v })} options={[["auto", "Automatic"], ["always", "Always"], ["never", "Never"]]} />
        </Row>
        <Row label="Commands never shortened" help="First words of commands, separated by spaces.">
          <input className="field num w-full" value={words} placeholder="none" spellCheck={false} autoCapitalize="off" onChange={(e) => { setState(null); setWords(e.target.value); }} />
        </Row>
      </div></Panel>
      <Panel title="Storage"><div>
        <Row label="Remove secrets before storing" help="API keys, tokens, private keys and passwords are replaced before anything is written to disk."><Check value={c.redact} set={(v) => put({ redact: v })} /></Row>
        <Row label="Keep full texts for" help="Days. Older originals are deleted."><Num value={c.retention_days} set={(v) => put({ retention_days: v })} min={1} max={3650} /></Row>
        <Row label="Largest store" help="Megabytes. The oldest originals are deleted first."><Num value={c.max_store_mb} set={(v) => put({ max_store_mb: v })} min={1} max={1_000_000} /></Row>
        <Row label="Keep project memory for" help="Days."><Num value={c.memory_days} set={(v) => put({ memory_days: v })} min={1} max={3650} /></Row>
      </div></Panel>
      <Panel title="Status line"><div>
        <Row label="Detail" help="How much the status line shows in your agent."><Pick value={c.statusline.style} set={(v) => put({ statusline: { ...c.statusline, style: v } })} options={[["minimal", "Minimal"], ["compact", "Compact"], ["detailed", "Detailed"]]} /></Row>
        <Row label="Colors" help="None prints plain text."><Pick value={c.statusline.theme} set={(v) => put({ statusline: { ...c.statusline, theme: v } })} options={[["wisp", "Wisp"], ["mono", "Mono"], ["none", "None"]]} /></Row>
        <Row label="ASCII only" help="For terminals without Unicode symbols."><Check value={c.statusline.ascii} set={(v) => put({ statusline: { ...c.statusline, ascii: v } })} /></Row>
      </div></Panel>
      <Panel title="Dashboard"><div>
        <Row label="Theme" help="Kept in this browser. Applies at once."><Pick value={theme} set={setTheme} options={[["dark", "Dark"], ["light", "Light"]]} /></Row>
        <Row label="Port" help="Used the next time you run tokwisp dashboard."><Num value={c.dashboard_port} set={(v) => put({ dashboard_port: v })} min={1} max={65535} /></Row>
        <div className="border-t border-line pt-3.5">
          <p className="text-sm font-medium">Own price file</p>
          <p className="mt-0.5 text-sm text-muted">Its prices are used before the bundled ones. Set it with <code className="num text-text">tokwisp config set pricing_override &lt;path&gt;</code>.</p>
          <p className="num mt-1.5 text-sm break-all">{c.pricing_override ?? "None"}</p>
        </div>
      </div></Panel>
      <div className={`flex flex-wrap items-center gap-3 rounded-[10px] border border-line bg-surface p-3 ${dirty ? "sticky bottom-20 z-10 md:bottom-4" : ""}`}>
        <button className="btn btn-primary" disabled={!dirty || busy}>{busy ? "Saving" : "Save settings"}</button>
        <button type="button" className="btn" disabled={!dirty || busy} onClick={() => { set(saved); setWords(saved.exclude.join(" ")); setState(null); }}>Discard changes</button>
        <span role="status" className={`min-w-0 text-sm ${state?.tone === "bad" ? "text-bad" : state ? "text-good" : "text-muted"}`}>{state?.text ?? (dirty ? "Unsaved changes" : "No unsaved changes")}</span>
      </div>
    </form>
  );
}
export const SettingsPage = (p: { theme: string; setTheme: (t: string) => void }) => (
  <Load of={useApi<Config>("/api/config", false)}>{(c) => <Form config={c} {...p} />}</Load>
);

type What = "cache" | "memory" | "analytics" | "all";
const DELETE: Record<What, { label: string; help: string; ask: string }> = {
  cache: { label: "Delete full texts", help: "The stored originals. References already in a conversation can no longer be expanded.", ask: "Delete every stored full text?" },
  memory: { label: "Delete memory", help: "Decisions, tasks and notes that TokWisp keeps for your projects.", ask: "Delete the memory of every project?" },
  analytics: { label: "Delete analytics", help: "Events, sessions and usage. Every page here starts from zero.", ask: "Delete all analytics?" },
  all: { label: "Delete everything", help: "Full texts, memory and analytics. Your settings and the code search index stay. To delete the index, run tokwisp cache clear.", ask: "Delete all data TokWisp has stored?" },
};

export function PrivacyPage() {
  const p = useApi<Privacy>("/api/privacy", false);
  const [ask, setAsk] = useState<What | null>(null);
  const [busy, setBusy] = useState(false);
  const [state, setState] = useState<{ tone: "good" | "bad"; text: string } | null>(null);
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => { if (ask) dialog.current?.showModal(); else dialog.current?.close(); }, [ask]);

  const act = async (work: () => Promise<string>) => {
    setBusy(true);
    try { setState({ tone: "good", text: await work() }); }
    catch (e) { setState({ tone: "bad", text: (e as Error).message }); }
    setBusy(false);
    setAsk(null);
  };
  const remove = (what: What) => act(async () => { await send("POST", "/api/delete", { what }); p.reload(); return "Deleted."; });
  const download = (format: "csv" | "json") => act(async () => {
    save(`tokwisp-events.${format}`, await (await request(`/api/export?format=${format}`)).blob());
    return `Export ready: tokwisp-events.${format}`;
  });

  return (
    <Load of={p}>{(d) => (
      <>
        <Panel title="Everything stays on this computer">
          <ul className="flex max-w-[68ch] list-disc flex-col gap-1.5 pl-5 text-sm text-muted">
            <li>TokWisp has no account, no telemetry and no server. This page talks only to the program on your own machine.</li>
            <li>It goes online only when you run <code className="num text-text">tokwisp update</code> or <code className="num text-text">tokwisp pricing update</code>.</li>
            <li>Your data is in the folder below: one database, and an index of names and file paths for each project where code search was used. Only your user account can read them.</li>
          </ul>
          <p className="num mt-4 rounded-md bg-raised px-3 py-2 text-sm break-all">{d.home}</p>
        </Panel>
        <Stats className="panel">
          <Stat label="Database size" value={bytes(d.db_bytes)} src={<Src of="measured" />} />
          <Stat label="Stored full texts" value={int(d.references)} src={<Src of="exact" />} sub={bytes(d.reference_bytes)} />
          <Stat label="Memory notes" value={int(d.memories)} src={<Src of="exact" />} />
          <Stat label="Oldest entry" value={d.oldest === null ? "None" : new Date(d.oldest).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" })} src={<Src of="measured" />} />
        </Stats>
        {state && <Notice tone={state.tone} role={state.tone === "bad" ? "alert" : "status"}>{state.text}</Notice>}
        <Panel title="Export" note="Every recorded event: time, project, tool, token counts. Exports hold no tool output.">
          <div className="flex gap-2">
            <button className="btn" disabled={busy} onClick={() => download("csv")}>Export CSV</button>
            <button className="btn" disabled={busy} onClick={() => download("json")}>Export JSON</button>
          </div>
        </Panel>
        <Panel title="Delete">
          <ul>
            {(Object.keys(DELETE) as What[]).map((w) => (
              <li key={w} className="flex flex-wrap items-center justify-between gap-3 border-t border-line py-3.5 first:border-t-0 first:pt-0 last:pb-0">
                <p className="max-w-[56ch] text-sm text-muted">{DELETE[w].help}</p>
                <button className="btn btn-danger w-40" disabled={busy} onClick={() => { setState(null); setAsk(w); }}>{DELETE[w].label}</button>
              </li>
            ))}
          </ul>
        </Panel>
        <dialog ref={dialog} aria-labelledby="ask" onClose={() => setAsk(null)} className="panel m-auto w-[min(26rem,calc(100vw-2rem))] p-5 text-text backdrop:bg-black/60">
          <h2 id="ask" className="text-base font-semibold">{ask && DELETE[ask].ask}</h2>
          <p className="mt-2 text-sm text-muted">{ask && DELETE[ask].help} This cannot be undone.</p>
          <div className="mt-5 flex justify-end gap-2">
            <button className="btn" autoFocus onClick={() => setAsk(null)}>Keep data</button>
            <button className="btn btn-danger" disabled={busy} onClick={() => ask && remove(ask)}>{ask && DELETE[ask].label}</button>
          </div>
        </dialog>
      </>
    )}</Load>
  );
}
