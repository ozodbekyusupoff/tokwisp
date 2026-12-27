import { tokenSource } from "../ui/basics";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, request, takeToken } from "./api";
import { readBench } from "./bench";
import { bytes, compact, int, pct, price, share, title, usd } from "./format";
import { apiQuery, href, parseHash, withParams } from "./route";
import { buckets, running, ticks } from "./series";
import { filterRows, sortRows, toCsv, toJson, type Column } from "./table";

describe("format", () => {
  it("shows negatives with a minus and never turns missing into zero", () => {
    expect(int(-1234.4)).toBe("\u22121,234");
    expect(compact(-12_300)).toBe("\u221212.3K");
    expect(compact(9_999)).toBe("9,999");
    expect(usd(null)).toBe("\u2014");
    expect(pct(Number.NaN)).toBe("\u2014");
    expect(pct(-0.04)).toBe("0.0%");
  });
  it("keeps small money visible and list prices exact", () => {
    expect([usd(0), usd(12.345), usd(0.0123), usd(0.0012), usd(0.00001), usd(-0.5)]).toEqual(["$0.00", "$12.35", "$0.012", "$0.0012", "<$0.0001", "\u2212$0.50"]);
    expect(price(0.125)).toBe("$0.125");
  });
  it("has no share of nothing", () => { expect(share(5, 0)).toBeNull(); expect(share(-5, 50)).toBe(-10); });
  it("formats bytes and ids", () => { expect(bytes(1536)).toBe("1.5 KB"); expect(title("passed-tests")).toBe("Passed tests"); });
});

describe("route and ranges", () => {
  const now = new Date(2026, 11, 27, 15, 30);
  it("round-trips page, id and filters", () => {
    const r = parseHash(href("sessions", new URLSearchParams({ project: "a b" }), "x/y"));
    expect([r.page, r.id, r.params.get("project")]).toEqual(["sessions", "x/y", "a b"]);
    expect(parseHash("#/sessions/%zz").id).toBeNull();
    expect(withParams(r.params, { project: "" }).toString()).toBe("");
  });
  it("starts ranges on local midnight and includes the whole last custom day", () => {
    const q = (s: string, cur: string | null = null) => new URLSearchParams(apiQuery(new URLSearchParams(s), now, cur));
    expect(Number(q("range=today").get("from"))).toBe(new Date(2026, 11, 27).getTime());
    expect(Number(q("").get("from"))).toBe(new Date(2026, 11, 21).getTime());
    expect(q("range=all").toString()).toBe("");
    expect(q("range=session&agent=claude", "s1").toString()).toBe("session=s1&agent=claude");
    expect(Number(q("range=custom&from=2026-12-01&to=2026-12-02").get("to"))).toBe(new Date(2026, 11, 3).getTime() - 1);
  });
});

describe("series", () => {
  const d = (day: string, net: number, saved_usd: number | null = 1) => ({ day, original: 10, optimized: 10 - net, net, saved_usd });
  it("fills missing days with zero and keeps unknown money unknown", () => {
    const b = buckets([d("2026-12-03", -2, null), d("2026-12-01", 5)]);
    expect(b.map((x) => x.net)).toEqual([5, 0, -2]);
    expect(b.map((x) => x.saved_usd)).toEqual([1, 0, null]);
    expect(running(b.map((x) => x.net))).toEqual([5, 5, 3]);
  });
  it("groups long ranges by week without losing tokens", () => {
    const b = buckets([d("2026-01-01", 3), d("2026-12-01", 4)]);
    expect(b.length).toBeLessThan(60);
    expect(b.reduce((a, x) => a + x.net, 0)).toBe(7);
  });
  it("makes ticks that cover the values and zero", () => {
    for (const v of [[3], [-7, 120], [-0.004], [0], [1_234_567]]) {
      const t = ticks(v);
      expect(t).toContain(0);
      expect(t[0]!).toBeLessThanOrEqual(Math.min(0, ...v));
      expect(t.at(-1)!).toBeGreaterThanOrEqual(Math.max(0, ...v));
      expect(t.length).toBeLessThan(9);
    }
  });
});

describe("table", () => {
  type R = { n: string; v: number | null };
  const cols: Column<R>[] = [{ key: "n", label: "Name", value: (r) => r.n }, { key: "v", label: "Saved", num: true, src: "estimate", value: (r) => r.v }];
  const rows: R[] = [{ n: "beta app", v: 2 }, { n: "alpha", v: null }, { n: '=cmd,"x"', v: -10 }];
  it("needs every search word and an exact facet", () => {
    expect(filterRows(rows, cols, "APP beta")).toHaveLength(1);
    expect(filterRows(rows, cols, "", { n: "alph" })).toHaveLength(0);
    expect(filterRows(rows, cols, "", { n: "alpha" })).toHaveLength(1);
  });
  it("sorts numbers and keeps missing values last both ways", () => {
    expect(sortRows(rows, cols, { key: "v", desc: true }).map((r) => r.v)).toEqual([2, -10, null]);
    expect(sortRows(rows, cols, { key: "v", desc: false }).map((r) => r.v)).toEqual([-10, 2, null]);
  });
  it("exports sources, escapes cells and disarms formulas but not negative numbers", () => {
    expect(toCsv(rows, cols)).toBe('Name,Saved (estimate)\r\nbeta app,2\r\nalpha,\r\n"\'=cmd,""x""",-10\r\n');
    expect(JSON.parse(toJson(rows, cols))).toMatchObject({ sources: { v: "estimate" }, rows: [{ n: "beta app", v: 2 }, { v: null }, {}] });
  });
});

describe("benchmarks", () => {
  it("charts known fields and keeps everything else", () => {
    const b = readBench({ title: "T", setup: { model: "m" }, arms: [{ name: "a", runs: 4, passed: 3 }, { name: "bad" }], extra: [{ x: { y: 1 }, ok: true }] }, 0);
    expect(b.name).toBe("T");
    expect(b.facts).toEqual([["Setup model", "m"]]);
    expect(b.arms).toHaveLength(1);
    expect(b.tables.map((t) => t.name)).toEqual(["Arms", "Extra"]);
    expect(b.tables[1]!.rows).toEqual([{ "x.y": 1, ok: true }]);
  });
  it("reads tokwisp benchmark --json and counts lost facts", () => {
    const result = (mode: string, optimized: number, lost: string[]) => ({ mode, original: 100, optimized, must_keep_total: 4, must_keep_missing: lost });
    const b = readBench({ schema: 1, fixtures: [{ name: "a", kind: "log", results: [result("safe", 80, []), result("extreme", 10, ["E1"])] }, { name: "b", kind: "log", results: [result("safe", 60, [])] }], summary: [{ mode: "safe" }] }, 0);
    expect(b.modes).toEqual([{ mode: "safe", original: 200, optimized: 140, facts: 8, lost: 0 }, { mode: "extreme", original: 100, optimized: 10, facts: 4, lost: 1 }]);
    expect(b.tables.map((t) => t.name)).toEqual(["Summary"]);
  });
  it("accepts a bare list and a broken file", () => {
    expect(readBench([{ a: 1 }], 1)).toMatchObject({ name: "Benchmark 2", tables: [{ rows: [{ a: 1 }] }] });
    expect(readBench(null, 0).tables).toEqual([]);
  });
});

describe("labels", () => {
  it("rounds a mixed share down and never claims 0.0% or 100.0%", () => {
    expect(tokenSource(0.0002)).toEqual({ of: "estimate" });
    expect(tokenSource(0.9999)).toEqual({ of: "estimate", note: "99.9% of events exactly counted" });
    expect(tokenSource(1)).toEqual({ of: "exact" });
  });
});

describe("api client", () => {
  it("works when the browser blocks storage", async () => {
    history.replaceState(null, "", "/#t=held");
    const blocked = { getItem() { throw new Error("blocked"); }, setItem() { throw new Error("blocked"); }, clear() {} };
    vi.stubGlobal("sessionStorage", blocked);
    takeToken();
    const f = vi.fn(async (_url: string, _init: RequestInit) => new Response("{}"));
    vi.stubGlobal("fetch", f);
    await request("/api/overview");
    expect(f.mock.calls[0]![1].headers).toMatchObject({ "X-TokWisp-Token": "held" });
    vi.unstubAllGlobals();
  });
  beforeEach(() => sessionStorage.clear());
  afterEach(() => vi.unstubAllGlobals());
  it("moves the token out of the address and sends it as a header", async () => {
    history.replaceState(null, "", "/#t=secret");
    takeToken();
    expect(location.href).not.toContain("secret");
    const f = vi.fn(async (_url: string, _init: RequestInit) => new Response("{}"));
    vi.stubGlobal("fetch", f);
    await request("/api/overview");
    expect(f.mock.calls[0]![1].headers).toMatchObject({ "X-TokWisp-Token": "secret" });
  });
  it("tells apart no token, a server error and a stopped program", async () => {
    const kind = async (f: () => Promise<Response>) => { vi.stubGlobal("fetch", f); return request("/x").catch((e: ApiError) => [e.kind, e.message]); };
    expect(await kind(async () => new Response("", { status: 401 }))).toContain("auth");
    expect(await kind(async () => new Response("disk full", { status: 500 }))).toEqual(["server", "TokWisp answered with error 500: disk full"]);
    expect(await kind(async () => { throw new TypeError("failed"); })).toContain("offline");
  });
});
