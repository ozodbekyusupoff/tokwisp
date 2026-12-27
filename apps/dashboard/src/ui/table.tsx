import { useState } from "react";
import { ArrowDown, ArrowUp } from "lucide-react";
import { save } from "../lib/api";
import { filterRows, sortRows, toCsv, toJson, type Cell, type Column, type Sort } from "../lib/table";
import { sourceName, useSource } from "./basics";
import { NONE, title } from "../lib/format";

const PAGE = 25;
const text = (v: Cell) => v === null ? NONE : typeof v === "boolean" ? (v ? "Yes" : "No") : typeof v === "number" ? v.toLocaleString("en-US", { maximumFractionDigits: 4 }) : v;

/** Sortable table. Unless `plain`, also with search, facet filters and export of exactly the rows shown. */
export function Table<T>({ name, rows, cols: given, sort: initial, facets = [], plain = false, rowKey }: {
  name: string; rows: T[]; cols: Column<T>[]; sort?: Sort; facets?: string[]; plain?: boolean; rowKey?: (r: T) => string | number;
}) {
  const source = useSource(), cols = given.map((c) => ({ ...c, src: source(c.src) }));
  const [sort, setSort] = useState<Sort | null>(initial ?? null);
  const [search, setSearch] = useState("");
  const [facet, setFacet] = useState<Record<string, string>>({});
  const [limit, setLimit] = useState(PAGE);
  const found = filterRows(rows, cols, search, facet);
  const shown = sort ? sortRows(found, cols, sort) : found;
  const file = (ext: string, type: string, text: string) =>
    save(`tokwisp-${name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}.${ext}`, new Blob([text], { type }));

  return (
    <div className="flex min-w-0 flex-col gap-3">
      {!plain && (
        <div className="flex flex-wrap items-center gap-2">
          {(rows.length > 8 || search) && <input type="search" className="field w-full sm:w-56" placeholder="Search" aria-label={`Search ${name}`}
            value={search} onChange={(e) => setSearch(e.target.value)} />}
          {facets.map((k) => {
            const col = cols.find((c) => c.key === k)!;
            const options = [...new Set(rows.map((r) => String(col.value(r) ?? "")))].filter(Boolean).sort();
            return (
              <select key={k} className="field" aria-label={`Filter by ${col.label}`} value={facet[k] ?? ""}
                onChange={(e) => setFacet({ ...facet, [k]: e.target.value })}>
                <option value="">{col.label}: all</option>
                {options.map((o) => <option key={o} value={o}>{title(o)}</option>)}
              </select>
            );
          })}
          <span role="status" className="text-xs text-muted">{shown.length === rows.length ? `${rows.length} ${rows.length === 1 ? "row" : "rows"}` : `${shown.length} of ${rows.length} rows`}</span>
          <span className="ml-auto flex gap-2">
            <button className="btn" disabled={!shown.length} onClick={() => file("csv", "text/csv", toCsv(shown, cols))}>Export CSV</button>
            <button className="btn" disabled={!shown.length} onClick={() => file("json", "application/json", toJson(shown, cols))}>Export JSON</button>
          </span>
        </div>
      )}
      <div className="-mx-4 overflow-x-auto px-4 sm:-mx-5 sm:px-5" tabIndex={0} role="region" aria-label={`${name} table`}>
        <table className="w-full border-collapse text-sm">
          <thead>
            <tr>
              {cols.map((c) => {
                const on = sort?.key === c.key;
                return (
                  <th key={c.key} scope="col" aria-sort={on ? (sort.desc ? "descending" : "ascending") : undefined}
                    className={`border-b border-line pr-5 pb-2 align-bottom font-medium last:pr-0 ${c.num ? "text-right" : "text-left"}`}>
                    <button className="inline-flex items-center gap-1 whitespace-nowrap hover:text-link"
                      onClick={() => setSort({ key: c.key, desc: on ? !sort.desc : !!c.num })}>
                      {c.label}
                      {on && (sort.desc ? <ArrowDown size={12} aria-hidden /> : <ArrowUp size={12} aria-hidden />)}
                    </button>
                    {c.src && <span className="block text-xs font-normal whitespace-nowrap text-muted">{sourceName(c.src)}</span>}
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {shown.slice(0, limit).map((r, i) => (
              <tr key={rowKey ? rowKey(r) : i} className="hover:bg-raised">
                {cols.map((c) => (
                  <td key={c.key} className={`max-w-80 truncate border-b border-line/60 py-2 pr-5 whitespace-nowrap last:pr-0 ${c.num ? "num text-right" : ""}`}>
                    {c.render ? c.render(r) : text(c.value(r))}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {!shown.length && <p className="py-4 text-center text-sm text-muted">{rows.length ? "No rows match. Clear the search or filters." : "Nothing recorded yet."}</p>}
      {shown.length > limit && <button className="btn self-center" onClick={() => setLimit(limit + PAGE)}>Show {Math.min(PAGE, shown.length - limit)} more</button>}
    </div>
  );
}
