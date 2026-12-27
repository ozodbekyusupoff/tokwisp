import type { Cell, Column } from "./table";
import { title } from "./format";

type Obj = Record<string, unknown>;
/** One setup of an agent benchmark: `arms: [{name, runs, passed}]`. */
export interface Arm { name: string; runs: number; passed: number }
/** One fixture in one mode, from `tokwisp benchmark --json`. Facts are lines the compressed text must still contain. */
export interface Fixture { name: string; mode: string; kind: string; original: number; optimized: number; percent: number; facts: number; lost: number; missing: string }
export interface Mode { mode: string; original: number; optimized: number; facts: number; lost: number }
export interface List { name: string; rows: Obj[]; cols: Column<Obj>[] }
export interface Bench {
  name: string;
  /** Plain facts of the file: date, method, versions. */
  facts: [string, string | number | boolean][];
  arms: Arm[];
  fixtures: Fixture[];
  modes: Mode[];
  /** Every list that is not shown in full elsewhere. */
  tables: List[];
}

const isObj = (v: unknown): v is Obj => typeof v === "object" && v !== null && !Array.isArray(v);
const isScalar = (v: unknown): v is string | number | boolean => ["string", "number", "boolean"].includes(typeof v);
const num = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const str = (v: unknown) => (typeof v === "string" ? v : "");
const objs = (v: unknown) => (Array.isArray(v) ? v.filter(isObj) : []);

/** {a:{b:1}} -> {"a.b":1}; lists inside a row become text or their length. */
function flat(o: Obj, prefix = ""): Obj {
  const out: Obj = {};
  for (const [k, v] of Object.entries(o)) {
    if (isObj(v)) Object.assign(out, flat(v, `${prefix}${k}.`));
    else out[prefix + k] = Array.isArray(v) ? (v.every(isScalar) ? v.join(", ") : `${v.length} items`) : v;
  }
  return out;
}
const cell = (v: unknown): Cell => (isScalar(v) ? v : null);
const label = (k: string) => title(k.replaceAll(".", " "));

/** Result files differ by benchmark, so known fields get a chart and everything else is listed, never dropped. */
export function readBench(file: unknown, index: number): Bench {
  const f: Obj = isObj(file) ? file : { results: file };
  const fixtures = objs(f.fixtures).flatMap((x) => objs(x.results).filter((r) => num(r.original) && num(r.optimized) && r.original > 0).map((r): Fixture => {
    const missing = Array.isArray(r.must_keep_missing) ? r.must_keep_missing : [];
    const original = r.original as number, optimized = r.optimized as number;
    return { name: str(x.name), mode: str(r.mode), kind: str(x.kind), original, optimized, percent: (1 - optimized / original) * 100,
      facts: num(r.must_keep_total) ? r.must_keep_total : 0, lost: missing.length, missing: missing.join(", ") };
  }));
  const modes = [...Map.groupBy(fixtures, (x) => x.mode)].map(([mode, list]) => {
    const sum = (k: "original" | "optimized" | "facts" | "lost") => list.reduce((a, x) => a + x[k], 0);
    return { mode, original: sum("original"), optimized: sum("optimized"), facts: sum("facts"), lost: sum("lost") };
  });
  const arms = objs(f.arms).filter((o) => typeof o.name === "string" && num(o.runs) && num(o.passed) && o.runs > 0) as unknown as Arm[];

  const lists = Object.entries(f).filter(([, v]) => objs(v).length > 0);
  const charted = fixtures.length ? ["fixtures"] : [];
  const own = ["title", "name", "id"].map((k) => f[k]).find((v) => typeof v === "string") as string | undefined;
  const rest = flat(Object.fromEntries(Object.entries(f).filter(([k]) => !lists.some(([l]) => l === k))));
  return {
    name: own ?? (fixtures.length ? "Offline compression" : `Benchmark ${index + 1}`),
    facts: Object.entries(rest).filter((e): e is [string, string | number | boolean] => isScalar(e[1]) && e[1] !== own).map(([k, v]) => [label(k), v]),
    arms, fixtures, modes,
    tables: lists.filter(([k]) => !charted.includes(k)).map(([name, list]) => {
      const rows = objs(list).map((o) => flat(o));
      const keys = [...new Set(rows.flatMap((r) => Object.keys(r)))];
      return { name: title(name), rows, cols: keys.map((k) => ({ key: k, label: label(k), value: (r: Obj) => cell(r[k]), num: rows.some((r) => num(r[k])) })) };
    }),
  };
}
