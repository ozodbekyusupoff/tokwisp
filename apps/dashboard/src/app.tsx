import { useEffect, useMemo, useRef, useState } from "react";
import { Activity, ChartNoAxesColumn, CircleDollarSign, Cpu, FlaskConical, FolderGit2, History, LayoutDashboard, Menu, Moon, Pause, Play, Settings, Shield, Sun, WandSparkles, X, type LucideIcon } from "lucide-react";
import { isoDay } from "./lib/format";
import { apiQuery, DEFAULT_RANGE, href, parseHash, RANGES, useHash, withParams } from "./lib/route";
import type { Overview, Session } from "./lib/types";
import { LiveUpdates, useApi } from "./lib/use-api";
import { Boundary, Load, Panel, sourceList } from "./ui/basics";
import { CostPage, ModelsPage, OptimizationsPage, OverviewPage, ProjectsPage, TokensPage } from "./pages/analytics";
import { BenchmarksPage } from "./pages/benchmarks";
import { LivePage, SessionsPage } from "./pages/sessions";
import { PrivacyPage, SettingsPage } from "./pages/system";
import { isMcp, type PageProps } from "./pages/shared";

const NAV: { id: string; label: string; icon: LucideIcon; filters?: boolean; group?: string }[] = [
  { id: "overview", label: "Overview", icon: LayoutDashboard, filters: true },
  { id: "live", label: "Live sessions", icon: Activity },
  { id: "tokens", label: "Tokens", icon: ChartNoAxesColumn, filters: true, group: "Analysis" },
  { id: "cost", label: "Cost", icon: CircleDollarSign, filters: true },
  { id: "optimizations", label: "Optimizations", icon: WandSparkles, filters: true },
  { id: "projects", label: "Projects", icon: FolderGit2, filters: true },
  { id: "models", label: "Models", icon: Cpu, filters: true },
  { id: "sessions", label: "Sessions", icon: History, filters: true },
  { id: "benchmarks", label: "Benchmarks", icon: FlaskConical },
  { id: "settings", label: "Settings", icon: Settings, group: "TokWisp" },
  { id: "privacy", label: "Privacy", icon: Shield },
];
const BOTTOM = ["overview", "live", "tokens", "sessions"];
const STATIC = ["benchmarks", "settings", "privacy"];

const Mark = () => (
  <svg viewBox="0 0 24 24" className="size-5" aria-hidden><path d="M4 6.5h16M4 12h10M4 17.5h4.5" stroke="var(--primary)" strokeWidth="3" strokeLinecap="round" /></svg>
);

function NavList({ page, params }: { page: string; params: URLSearchParams }) {
  return (
    <ul className="flex flex-col gap-0.5">
      {NAV.map((n) => (
        <li key={n.id}>
          {n.group && <p className="mt-4 mb-1 px-2.5 text-xs text-muted">{n.group}</p>}
          <a href={href(n.id, params)} aria-current={page === n.id ? "page" : undefined}
            className={`flex h-8 items-center gap-2.5 rounded-md px-2.5 text-sm pointer-coarse:h-11 ${page === n.id ? "bg-raised font-medium text-text" : "text-muted hover:text-text"}`}>
            <n.icon size={16} strokeWidth={1.75} aria-hidden className={page === n.id ? "text-link" : ""} />{n.label}
          </a>
        </li>
      ))}
    </ul>
  );
}

function Filters({ page, params, sessions }: { page: string; params: URLSearchParams; sessions: Session[] }) {
  const range = params.get("range") ?? DEFAULT_RANGE;
  const go = (change: Record<string, string>) => { location.hash = href(page, withParams(params, change)); };
  const setRange = (r: string) => go({ range: r, from: r === "custom" ? params.get("from") ?? isoDay(new Date(Date.now() - 13 * 864e5)) : "", to: r === "custom" ? params.get("to") ?? isoDay(new Date()) : "" });
  const from = params.get("from") ?? "", to = params.get("to") ?? "";
  const select = (key: "project" | "model" | "agent", all: string) => {
    const now = params.get(key) ?? "";
    const values = [...new Set([...sessions.map((s) => s[key] ?? ""), now])].filter(Boolean).sort();
    return (
      <select className={`field w-full sm:w-auto sm:max-w-44 sm:min-w-0 sm:flex-1 lg:flex-none lg:w-38 ${now ? "border-link" : ""}`} aria-label={`Filter by ${key}`} value={now} onChange={(e) => go({ [key]: e.target.value })}>
        <option value="">{all}</option>
        {values.map((v) => <option key={v} value={v}>{v}</option>)}
      </select>
    );
  };
  return (
    <div className="mb-4 grid grid-cols-2 gap-2 sm:flex sm:flex-wrap sm:items-center">
      <fieldset className="hidden rounded-md border border-line bg-surface p-0.5 lg:flex">
        <legend className="sr-only">Time range</legend>
        {RANGES.map(([id, label]) => (
          <label key={id} className="flex h-7 cursor-pointer items-center rounded-[5px] px-2.5 text-sm text-muted select-none hover:text-text has-checked:bg-raised has-checked:font-medium has-checked:text-text has-focus-visible:outline-2 has-focus-visible:outline-link">
            <input type="radio" name="range" className="sr-only" checked={range === id} onChange={() => setRange(id)} />{label}
          </label>
        ))}
      </fieldset>
      <select className="field w-full sm:w-auto sm:max-w-44 sm:min-w-0 sm:flex-1 lg:hidden" aria-label="Time range" value={range} onChange={(e) => setRange(e.target.value)}>
        {RANGES.map(([id, label]) => <option key={id} value={id}>{label}</option>)}
      </select>
      {range === "custom" && (
        <>
          <input type="date" className="field w-full sm:w-auto" aria-label="From" value={from} max={to || undefined} onChange={(e) => go({ from: e.target.value })} />
          <input type="date" className="field w-full sm:w-auto" aria-label="To" value={to} min={from || undefined} onChange={(e) => go({ to: e.target.value })} />
        </>
      )}
      {select("project", "All projects")}{select("model", "All models")}{select("agent", "All agents")}
      {["project", "model", "agent"].some((k) => params.get(k)) && <button className="btn" onClick={() => go({ project: "", model: "", agent: "" })}>Clear filters</button>}
    </div>
  );
}

export function App() {
  const { page: raw, id, params } = parseHash(useHash());
  const nav = NAV.find((n) => n.id === raw) ?? NAV[0]!;
  const page = nav.id;
  const [theme, setThemeState] = useState(document.documentElement.dataset.theme ?? "dark");
  const [live, setLive] = useState(true);
  const drawer = useRef<HTMLDialogElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const setTheme = (t: string) => { applyTheme(t); setThemeState(t); };

  const isSession = params.get("range") === "session";
  const demo = useApi<Overview>("/api/overview", false);
  const sessions = useApi<Session[]>("/api/sessions", !!nav.filters);
  const current = useMemo(() => {
    // An MCP server's session is current only when there is no other.
    return [...(sessions.data ?? [])].sort((a, b) => Number(isMcp(a)) - Number(isMcp(b)) || b.ended - a.ended)[0]?.id ?? null;
  }, [sessions.data]);
  const waiting = isSession && !!nav.filters && current === null;
  const props: PageProps = { params, id, query: waiting ? null : apiQuery(params, new Date(), current) };

  const first = useRef(true);
  useEffect(() => {
    document.title = `${nav.label} - TokWisp`;
    drawer.current?.close();
    if (first.current) { first.current = false; return; }
    scrollTo(0, 0);
    heading.current?.focus({ preventScroll: true });
  }, [nav.label, id]);

  const view = () => {
    if (waiting && !id) return sessions.data
      ? <Panel title="No session recorded yet"><p className="text-sm text-muted">Start your agent in a project where TokWisp is on, or choose another range.</p></Panel>
      : <Load of={sessions}>{() => null}</Load>;
    switch (page) {
      case "live": return <LivePage {...props} />;
      case "tokens": return <TokensPage {...props} />;
      case "cost": return <CostPage {...props} />;
      case "optimizations": return <OptimizationsPage {...props} />;
      case "projects": return <ProjectsPage {...props} />;
      case "models": return <ModelsPage {...props} />;
      case "sessions": return <SessionsPage {...props} />;
      case "benchmarks": return <BenchmarksPage />;
      case "settings": return <SettingsPage theme={theme} setTheme={setTheme} />;
      case "privacy": return <PrivacyPage />;
      default: return <OverviewPage {...props} />;
    }
  };

  return (
    <LiveUpdates value={live}>
      <a href="#main" onClick={(e) => { e.preventDefault(); heading.current?.focus(); }} className="btn sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:inline-flex focus:h-8 focus:px-3">Skip to content</a>
      <div className="md:grid md:grid-cols-[11.5rem_minmax(0,1fr)] lg:grid-cols-[13.5rem_minmax(0,1fr)]">
        <aside className="sticky top-0 hidden h-dvh overflow-y-auto border-r border-line p-3 md:block">
          <p className="mb-4 flex items-center gap-2 px-2 pt-1.5 text-base font-semibold"><Mark />TokWisp</p>
          <nav aria-label="Pages"><NavList page={page} params={params} /></nav>
        </aside>
        <main className="mx-auto w-full max-w-[82rem] min-w-0 px-4 pt-4 pb-28 md:px-6 md:pt-5 md:pb-10">
          {demo.data?.demo && <div className="mb-4 rounded-md border border-warn/50 bg-warn/5 px-4 py-2.5 text-sm" role="note"><b className="font-semibold text-warn">Demo data.</b> Every number on this dashboard is invented to show how it works. None of it was measured.</div>}
          <header className="mb-4 flex items-center gap-2">
            <h1 ref={heading} tabIndex={-1} className="mr-auto text-xl font-semibold outline-none">{page === "sessions" && id ? "Session" : nav.label}</h1>
            {!STATIC.includes(page) && (
              <button className="btn" onClick={() => setLive(!live)}>
                {live ? <Pause size={14} aria-hidden /> : <Play size={14} aria-hidden />}{live ? "Pause updates" : "Resume updates"}
              </button>
            )}
            <button className="btn px-2.5" onClick={() => setTheme(theme === "dark" ? "light" : "dark")} aria-label={theme === "dark" ? "Use light theme" : "Use dark theme"}>
              {theme === "dark" ? <Sun size={15} aria-hidden /> : <Moon size={15} aria-hidden />}
            </button>
          </header>
          {nav.filters && !(page === "sessions" && id) && <Filters page={page} params={params} sessions={sessions.data ?? []} />}
          <Boundary key={page + (id ?? "")}>{view()}</Boundary>
          <details className="mt-8 text-sm text-muted">
            <summary className="w-fit hover:text-text">What the labels under the numbers mean</summary>
            <dl className="mt-3 grid gap-3 sm:grid-cols-2">{sourceList.map(([name, help]) => <div key={name}><dt className="font-medium text-text">{name}</dt><dd>{help}</dd></div>)}</dl>
          </details>
        </main>
      </div>
      <nav aria-label="Main pages" className="fixed inset-x-0 bottom-0 z-20 grid grid-cols-5 border-t border-line bg-surface pb-[env(safe-area-inset-bottom)] md:hidden">
        {BOTTOM.map((b) => {
          const n = NAV.find((x) => x.id === b)!;
          return <a key={b} href={href(b, params)} aria-current={page === b ? "page" : undefined} className={`flex h-14 flex-col items-center justify-center gap-1 text-xs ${page === b ? "font-medium text-text" : "text-muted"}`}><n.icon size={18} strokeWidth={1.75} aria-hidden className={page === b ? "text-link" : ""} />{n.label.split(" ")[0]}</a>;
        })}
        <button aria-haspopup="dialog" onClick={() => drawer.current?.showModal()} className={`flex h-14 flex-col items-center justify-center gap-1 text-xs ${BOTTOM.includes(page) ? "text-muted" : "font-medium text-text"}`}><Menu size={18} strokeWidth={1.75} aria-hidden />More</button>
      </nav>
      <dialog ref={drawer} aria-label="All pages" onClick={(e) => { if (e.target === e.currentTarget || (e.target as Element).closest("a")) e.currentTarget.close(); }}
        className="mt-auto mb-0 w-full max-w-none rounded-t-xl border border-line bg-surface p-0 text-text backdrop:bg-black/60 md:hidden">
        <div className="p-4 pb-8">
          <div className="mb-2 flex items-center justify-between"><p className="flex items-center gap-2 text-base font-semibold"><Mark />TokWisp</p><button className="btn px-2.5" aria-label="Close" onClick={() => drawer.current?.close()}><X size={16} aria-hidden /></button></div>
          <nav aria-label="All pages"><NavList page={page} params={params} /></nav>
        </div>
      </dialog>
    </LiveUpdates>
  );
}

export function savedTheme() {
  try { return localStorage.getItem("tokwisp-theme") === "light" ? "light" : "dark"; } catch { return "dark"; }
}
export function applyTheme(t: string) {
  document.documentElement.dataset.theme = t;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", t === "light" ? "#F6F6F9" : "#08090D");
  try { localStorage.setItem("tokwisp-theme", t); } catch { /* storage blocked: the theme just is not remembered */ }
}
