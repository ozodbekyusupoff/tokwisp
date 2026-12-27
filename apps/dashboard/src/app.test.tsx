import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./app";
// @ts-expect-error plain JS fixture module
import { fixture, overview } from "../scripts/mock-api.mjs";

type Reply = { status?: number; body: unknown };
let replies: Record<string, Reply>;
const calls: { url: string; init: RequestInit }[] = [];

const config = { version: 1, enabled: true, mode: "extreme", extreme_opt_in: true, min_tokens: 400, retention_days: 7, max_store_mb: 256, memory_days: 90, redact: true, exclude: [], wrap: "auto", statusline: { style: "compact", theme: "wisp", ascii: false, chain: null }, dashboard_port: 4777, pricing_override: null };
const load = (kind: string) => {
  const d = fixture(kind, Date.now());
  replies["/api/overview"] = { body: overview(d, d.events) };
};

beforeEach(() => {
  calls.length = 0;
  replies = { "/api/sessions": { body: [] }, "/api/events": { body: [] }, "/api/benchmarks": { body: [] }, "/api/config": { body: config },
    "/api/privacy": { body: { home: "/h", db_bytes: 0, references: 0, reference_bytes: 0, memories: 0, oldest: null } } };
  load("real");
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
  vi.stubGlobal("scrollTo", () => {});
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    calls.push({ url, init });
    const r = replies[url.split("?")[0]!] ?? { status: 404, body: "" };
    return new Response(JSON.stringify(r.body), { status: r.status ?? 200 });
  });
});
afterEach(() => { cleanup(); vi.useRealTimers(); vi.unstubAllGlobals(); location.hash = ""; });
const open = (hash: string) => { location.hash = hash; return render(<App />); };

describe("states", () => {
  it("shows the ledger with sources and no demo banner on real data", async () => {
    open("#/overview");
    expect(await screen.findByText("Net tokens saved")).toBeTruthy();
    expect(screen.getAllByText("API-equivalent estimate").length).toBeGreaterThan(1);
    expect(screen.queryByText("Demo data.")).toBeNull();
  });
  it("keeps the demo banner on every page", async () => {
    load("demo");
    open("#/settings");
    expect(await screen.findByText("Demo data.")).toBeTruthy();
  });
  it("says that nothing was recorded", async () => {
    load("empty");
    open("#/tokens");
    expect(await screen.findByText("Nothing recorded for this range")).toBeTruthy();
  });
  it("shows negative savings as negative", async () => {
    load("negative");
    open("#/overview");
    expect(await screen.findByText(/added more tokens than it removed/)).toBeTruthy();
    expect(screen.getByText("Net tokens saved").nextElementSibling!.textContent).toMatch(/^\u2212/);
  });
  it("explains a missing token", async () => {
    replies["/api/overview"] = { status: 401, body: "" };
    open("#/overview");
    expect(await screen.findByText("This page is not connected")).toBeTruthy();
  });
  it("asks for no overview of a session that does not exist", async () => {
    open("#/overview?range=session");
    expect(await screen.findByText("No session recorded yet")).toBeTruthy();
  });
  it("shows the demo banner even when the first request failed", async () => {
    vi.useFakeTimers();
    replies["/api/overview"] = { status: 500, body: "" };
    open("#/overview");
    await act(() => vi.advanceTimersByTimeAsync(10));
    load("demo");
    await act(() => vi.advanceTimersByTimeAsync(3100));
    expect(screen.getByText("Demo data.")).toBeTruthy();
  });
  it("does not show the numbers of one filter under another that failed", async () => {
    open("#/overview");
    await screen.findByText("Net tokens saved");
    replies["/api/overview"] = { status: 500, body: "" };
    act(() => { location.hash = "#/overview?model=other"; });
    expect(await screen.findByText("Could not load this page")).toBeTruthy();
    expect(screen.queryByText("Net tokens saved")).toBeNull();
  });
  it("shows no $0 for models without a price, no 0 ms without a measurement, and no link for no model", async () => {
    const { body } = replies["/api/overview"] as { body: any };
    replies["/api/overview"] = { body: { ...body, totals: { ...body.totals, latency_ms_median: 0 },
      cost: { ...body.cost, actual: null, saved_first_pass: null, saved_with_rereads: null, baseline: null, unpriced_models: ["x"] },
      daily: body.daily.map((d: object) => ({ ...d, saved_usd: 0 })), models: [{ model: "unknown", provider: "", original: 10, net: 5, actual_usd: null, saved_usd: null }] } };
    open("#/cost");
    expect(await screen.findByText(/No price is known for the models/)).toBeTruthy();
    expect(screen.getByText("unknown").closest("a")).toBeNull();
    act(() => { location.hash = "#/overview"; });
    expect(await screen.findByText("Not measured")).toBeTruthy();
  });
  it("does not call weekly sums daily", async () => {
    const { body } = replies["/api/overview"] as { body: any };
    const day = (d: string) => ({ day: d, original: 9, optimized: 4, net: 5, saved_usd: 0 });
    replies["/api/overview"] = { body: { ...body, daily: [day("2025-11-22"), day("2026-12-26")] } };
    open("#/tokens?range=all");
    expect(await screen.findByText("Net savings per week")).toBeTruthy();
    expect(screen.queryByText("Net savings per day")).toBeNull();
    expect(screen.getByLabelText(/^Net savings per week, Week of Nov 22, 2025 to Week of Dec 26, 2026/)).toBeTruthy();
  });
  it("calls counts exact everywhere when every event was counted exactly", async () => {
    const { body } = replies["/api/overview"] as { body: any };
    replies["/api/overview"] = { body: { ...body, totals: { ...body.totals, exact_share: 1 } } };
    open("#/projects");
    await screen.findByText("All projects");
    expect(screen.getAllByText("Exactly counted").length).toBeGreaterThan(3);
    // Only the explanation of the labels still names the other kind.
    expect(screen.getAllByText("Estimated").length).toBe(1);
  });
  it("takes the agent's session as current, not the MCP server's", async () => {
    const row = (id: string, ended: number) => ({ id, agent: "claude-code", project: "p", model: null, started: 1, ended, live: true, original: 0, net: 0, percent: 0, actual_usd: null, saved_usd: null, events: 0 });
    replies["/api/sessions"] = { body: [row("mcp-9-9", 9), row("mine", 5)] };
    open("#/overview?range=session");
    await screen.findByText("Net tokens saved");
    expect(calls.some((c) => c.url === "/api/overview?session=mine")).toBe(true);
    expect(calls.some((c) => c.url.includes("mcp-9-9"))).toBe(false);
  });
  it("shows the worst benchmark result too, not only the best ones", async () => {
    const fixtures = Array.from({ length: 60 }, (_, i) => ({ name: `case-${i}`, kind: "log", results: [{ mode: "balanced", original: 100, optimized: i + 41, must_keep_total: 1, must_keep_missing: [] }] }));
    replies["/api/benchmarks"] = { body: [{ schema: 1, fixtures }] };
    open("#/benchmarks");
    const chart = (await screen.findByText("Tokens removed per test output")).closest("section")!;
    expect(chart.textContent).toContain("case-590.0%");
  });
  it("does not invent benchmark results", async () => {
    open("#/benchmarks");
    expect(await screen.findByText("No benchmark results in this build")).toBeTruthy();
  });
});

describe("live updates", () => {
  const polls = () => calls.filter((c) => c.url.startsWith("/api/overview?")).length;
  const hide = (v: boolean) => { Object.defineProperty(document, "hidden", { configurable: true, value: v }); document.dispatchEvent(new Event("visibilitychange")); };
  it("polls every 3 s only while visible, stops when paused, and keeps the last answer on failure", async () => {
    vi.useFakeTimers();
    open("#/overview");
    const wait = (n: number) => act(() => vi.advanceTimersByTimeAsync(n));
    await wait(10);
    expect(polls()).toBe(1);
    await wait(3100);
    expect(polls()).toBe(2);
    hide(true);
    await wait(20_000);
    expect(polls()).toBe(2);
    hide(false);
    await wait(10);
    expect(polls()).toBe(3);
    replies["/api/overview"] = { status: 500, body: "" };
    await wait(3100);
    expect(screen.getByText(/Showing the last answer/)).toBeTruthy();
    expect(screen.getByText("Net tokens saved")).toBeTruthy();
    fireEvent.click(screen.getByText("Pause updates"));
    const n = polls();
    await wait(10_000);
    expect(polls()).toBe(n);
  });
});

describe("settings and privacy", () => {
  it("sends only what changed and leaves extreme mode with its opt-in", async () => {
    open("#/settings");
    fireEvent.click(await screen.findByLabelText(/Allow extreme mode/));
    fireEvent.click(screen.getByText("Save settings"));
    await waitFor(() => expect(calls.some((c) => c.init.method === "PUT")).toBe(true));
    expect(JSON.parse(calls.find((c) => c.init.method === "PUT")!.init.body as string)).toEqual({ mode: "aggressive", extreme_opt_in: false });
  });
  it("edits only what the program accepts", async () => {
    replies["/api/config"] = { body: { ...config, pricing_override: "/my/pricing.json" } };
    open("#/settings");
    fireEvent.change(await screen.findByLabelText(/Rewrite noisy commands/), { target: { value: "never" } });
    expect(screen.getByText("/my/pricing.json").tagName).toBe("P");
    expect((screen.getByLabelText(/Keep full texts for/) as HTMLInputElement).min).toBe("1");
    fireEvent.click(screen.getByText("Save settings"));
    await waitFor(() => expect(calls.some((c) => c.init.method === "PUT")).toBe(true));
    expect(JSON.parse(calls.find((c) => c.init.method === "PUT")!.init.body as string)).toEqual({ wrap: "never" });
  });
  it("deletes only after confirmation", async () => {
    replies["/api/delete"] = { body: {} };
    open("#/privacy");
    fireEvent.click(await screen.findByText("Delete memory"));
    expect(calls.some((c) => c.init.method === "POST")).toBe(false);
    expect(screen.getByText("Delete the memory of every project?")).toBeTruthy();
    fireEvent.click(screen.getAllByText("Delete memory").at(-1)!);
    expect(await screen.findByText("Deleted.")).toBeTruthy();
    expect(calls.find((c) => c.init.method === "POST")!.init.body).toBe('{"what":"memory"}');
  });
});
