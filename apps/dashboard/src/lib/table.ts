import type { ReactNode } from "react";

export type Cell = string | number | boolean | null;
/** Where a number comes from. Shown next to every number in the app. */
export type Source = "provider" | "exact" | "estimate" | "measured" | "benchmark" | "money";

export interface Column<T> {
  key: string;
  label: string;
  value: (row: T) => Cell;
  render?: (row: T) => ReactNode;
  num?: boolean;
  src?: Source;
}
export interface Sort { key: string; desc: boolean }

/** Every word of the search must appear somewhere in the row; facets must match exactly. */
export function filterRows<T>(rows: T[], cols: Column<T>[], search: string, facets: Record<string, string> = {}): T[] {
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const active = Object.entries(facets).filter(([, v]) => v);
  if (!words.length && !active.length) return rows;
  return rows.filter((r) => {
    if (!active.every(([k, v]) => String(cols.find((c) => c.key === k)?.value(r) ?? "") === v)) return false;
    const text = cols.map((c) => c.value(r) ?? "").join("\n").toLowerCase();
    return words.every((w) => text.includes(w));
  });
}

/** Missing values stay last in both directions: "no price" is neither cheap nor expensive. */
export function sortRows<T>(rows: T[], cols: Column<T>[], sort: Sort): T[] {
  const col = cols.find((c) => c.key === sort.key);
  if (!col) return rows;
  return [...rows].sort((a, b) => {
    const x = col.value(a), y = col.value(b);
    if (x === null || y === null) return x === y ? 0 : x === null ? 1 : -1;
    const d = typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y), "en", { numeric: true });
    return sort.desc ? -d : d;
  });
}

const csvCell = (v: Cell) => {
  let s = v === null ? "" : String(v);
  // Names come from repositories; a leading = + - @ would run as a formula in a spreadsheet.
  if (typeof v === "string" && /^[=+\-@\t\r]/.test(s)) s = "'" + s;
  return /[",\n\r]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
};
const unit = (s?: Source) => (s ? ` (${s === "money" ? "API-equivalent estimate, USD" : s})` : "");

export const toCsv = <T,>(rows: T[], cols: Column<T>[]) =>
  [cols.map((c) => csvCell(c.label + unit(c.src))), ...rows.map((r) => cols.map((c) => csvCell(c.value(r))))].map((l) => l.join(",")).join("\r\n") + "\r\n";

export const toJson = <T,>(rows: T[], cols: Column<T>[]) =>
  JSON.stringify({ sources: Object.fromEntries(cols.filter((c) => c.src).map((c) => [c.key, c.src])),
    rows: rows.map((r) => Object.fromEntries(cols.map((c) => [c.key, c.value(r)]))) }, null, 2);
