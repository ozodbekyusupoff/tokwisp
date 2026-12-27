import { useEffect, useId, useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";
import { ticks, WEEK } from "../lib/series";

export interface Series { name: string; color: string; values: (number | null)[] }

const H = 232, TOP = 12, BOTTOM = 26, RIGHT = 22;

function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [w, set] = useState(640);
  useEffect(() => {
    if (!ref.current || typeof ResizeObserver === "undefined") return;
    const o = new ResizeObserver(([e]) => set(Math.max(240, e!.contentRect.width)));
    o.observe(ref.current);
    return () => o.disconnect();
  }, []);
  return [ref, w] as const;
}

/** Column with a rounded data end; square on the zero line. Works below zero too. */
function column(x: number, w: number, y0: number, y: number) {
  const h = Math.abs(y - y0);
  if (h < 0.5) return "";
  const r = Math.min(4, w / 2, h), s = y < y0 ? 1 : -1;
  return `M${x},${y0}V${y + s * r}Q${x},${y} ${x + r},${y}H${x + w - r}Q${x + w},${y} ${x + w},${y + s * r}V${y0}Z`;
}

/** Columns or a cumulative line over time: crosshair, tooltip, arrow keys. One axis. */
export function TimeChart({ name, labels, series, kind, format, full = format }: {
  name: string; labels: string[]; series: Series[]; kind: "columns" | "line"; format: (n: number | null) => string; full?: (n: number | null) => string;
}) {
  const [box, w] = useWidth();
  const [at, setAt] = useState<number | null>(null);
  const [keys, setKeys] = useState(false);
  const n = labels.length;
  const t = ticks(series.flatMap((s) => s.values.map((v) => v ?? 0)));
  const lo = t[0]!, hi = t[t.length - 1]!;
  const left = 10 + 7.2 * Math.max(...t.map((v) => format(v).length));
  const y = (v: number) => TOP + ((hi - v) / (hi - lo)) * (H - TOP - BOTTOM);
  const band = (w - left - RIGHT) / (kind === "line" ? Math.max(1, n - 1) : n);
  const x = (i: number) => left + band * (kind === "line" ? i : i + 0.5);
  const barW = Math.max(1, Math.min(20, (band * 0.72 - 2 * (series.length - 1)) / series.length));
  const every = Math.max(1, Math.ceil((Math.max(...labels.map((l) => l.replace(WEEK, "").length)) * 6.6 + 14) / band));
  const i = at === null ? null : Math.min(at, n - 1);

  const move = (e: PointerEvent<HTMLDivElement>) => {
    const px = e.clientX - e.currentTarget.getBoundingClientRect().left;
    setKeys(false);
    setAt(Math.max(0, Math.min(n - 1, Math.round((px - left) / band - (kind === "line" ? 0 : 0.5)))));
  };
  const key = (e: KeyboardEvent) => {
    const next = { ArrowRight: (i ?? -1) + 1, ArrowLeft: (i ?? n) - 1, Home: 0, End: n - 1 }[e.key];
    if (e.key === "Escape") setAt(null);
    if (next === undefined) return;
    e.preventDefault();
    setKeys(true);
    setAt(Math.max(0, Math.min(n - 1, next)));
  };
  const read = (k: number) => `${labels[k]}: ${series.map((s) => `${s.name} ${full(s.values[k] ?? null)}`).join(", ")}`;

  return (
    <div>
      {series.length > 1 && <Legend items={series} />}
      <div ref={box} className="relative" tabIndex={0} role="group" aria-label={`${name}, ${labels[0]} to ${labels[n - 1]}. Use arrow keys to read values.`}
        onPointerMove={move} onPointerDown={move} onPointerLeave={() => setAt(null)} onKeyDown={key} onBlur={() => setAt(null)}>
        <svg width={w} height={H} aria-hidden className="block max-w-full">
          {t.map((v) => (
            <g key={v}>
              <line x1={left} x2={w - RIGHT} y1={y(v)} y2={y(v)} stroke={v === 0 ? "var(--edge)" : "var(--grid)"} strokeOpacity={v === 0 ? 0.7 : 1} shapeRendering="crispEdges" />
              <text x={left - 8} y={y(v) + 4} textAnchor="end" className="num fill-muted text-[11px]">{format(v)}</text>
            </g>
          ))}
          {labels.map((l, k) => (n - 1 - k) % every === 0 && (
            <text key={k} x={x(k)} y={H - 8} textAnchor="middle" className="fill-muted text-[11px]">{l.replace(WEEK, "")}</text>
          ))}
          {i !== null && (kind === "line"
            ? <line x1={x(i)} x2={x(i)} y1={TOP} y2={H - BOTTOM} stroke="var(--edge)" />
            : <rect x={x(i) - band / 2} width={band} y={TOP} height={H - TOP - BOTTOM} fill="var(--raised)" opacity={0.7} />)}
          {kind === "columns" && series.map((s, j) => s.values.map((v, k) => v !== null && (
            <path key={`${j}-${k}`} d={column(x(k) + (j - series.length / 2) * (barW + 2) + 1, barW, y(0), y(v))} fill={v < 0 ? "var(--neg)" : s.color} />
          )))}
          {kind === "line" && series.map((s) => {
            const pts = s.values.map((v, k) => `${x(k)},${y(v ?? 0)}`);
            const dot = i ?? n - 1;
            return (
              <g key={s.name}>
                <path d={`M${x(0)},${y(0)}L${pts.join("L")}V${y(0)}Z`} fill={s.color} opacity={0.1} />
                <path d={`M${pts.join("L")}`} fill="none" stroke={s.color} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
                <circle cx={x(dot)} cy={y(s.values[dot] ?? 0)} r={4.5} fill={s.color} stroke="var(--surface)" strokeWidth={2} />
              </g>
            );
          })}
        </svg>
        {i !== null && (
          <Tip left={x(i)} width={w}>
            <div className="mb-1 text-muted">{labels[i]}</div>
            {series.map((s) => (
              <div key={s.name} className="flex items-center gap-2">
                <span className="h-0.5 w-3" style={{ background: kind === "columns" && (s.values[i] ?? 0) < 0 ? "var(--neg)" : s.color }} />
                <span className="num font-medium">{full(s.values[i] ?? null)}</span>
                <span className="text-muted">{s.name}</span>
              </div>
            ))}
          </Tip>
        )}
        <span className="sr-only" aria-live="polite">{keys && i !== null ? read(i) : ""}</span>
      </div>
    </div>
  );
}

function Tip({ left, width, children }: { left: number; width: number; children: ReactNode }) {
  const right = left > width / 2;
  return (
    <div aria-hidden className="pointer-events-none absolute top-2 z-10 rounded-md border border-line bg-raised px-3 py-2 text-xs whitespace-nowrap shadow-lg"
      style={right ? { right: width - left + 12 } : { left: left + 12 }}>{children}</div>
  );
}

export const Legend = ({ items }: { items: { name: string; color: string }[] }) => (
  <ul className="mb-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
    {items.map((s) => <li key={s.name} className="flex items-center gap-1.5"><span className="size-2.5 rounded-[3px]" style={{ background: s.color }} />{s.name}</li>)}
  </ul>
);

export interface BarRow { key: string; label: string; value: number | null; detail: string; href?: string }

/** Ranked bars from one zero line. Values below zero go left, in another colour and with a minus sign. */
export function Bars({ rows, format, max, limit = 8 }: { rows: BarRow[]; format: (n: number | null) => string; max?: number; limit?: number }) {
  const id = useId();
  const [open, setOpen] = useState<string | null>(null);
  const top = rows.slice(0, limit);
  const lo = Math.min(0, ...top.map((r) => r.value ?? 0)), hi = Math.max(max ?? 0, ...top.map((r) => r.value ?? 0));
  const span = hi - lo || 1, zero = (-lo / span) * 100;
  return (
    <>
      <ul className="-mx-1 flex flex-col gap-1">
        {top.map((r) => {
          const v = r.value ?? 0, size = (Math.abs(v) / span) * 100;
          return (
            <li key={r.key} className="relative grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-1 rounded-md px-1 py-1.5 hover:bg-raised sm:grid-cols-[minmax(0,11rem)_minmax(0,1fr)_4.75rem]"
              tabIndex={0} aria-describedby={open === r.key ? id : undefined}
              onPointerEnter={() => setOpen(r.key)} onPointerLeave={() => setOpen(null)} onFocus={() => setOpen(r.key)} onBlur={() => setOpen(null)}>
              {r.href ? <a className="truncate text-sm hover:text-link hover:underline" href={r.href}>{r.label}</a> : <span className="truncate text-sm">{r.label}</span>}
              <span className="num text-right text-sm sm:order-last">{format(r.value)}</span>
              <span className="relative col-span-2 h-2.5 sm:col-span-1" aria-hidden>
                {lo < 0 && <span className="absolute inset-y-[-3px] w-px bg-edge" style={{ left: `${zero}%` }} />}
                {r.value !== null && v !== 0 && (
                  <span className={`bar-h absolute inset-y-0 ${v < 0 ? "rotate-180 bg-neg" : "bg-series"}`}
                    style={{ left: `${v < 0 ? zero - size : zero}%`, width: `${size}%` }} />
                )}
              </span>
              {open === r.key && (
                <span id={id} role="tooltip" className="pointer-events-none absolute top-full right-1 z-10 max-w-full rounded-md border border-line bg-raised px-3 py-2 text-xs shadow-lg">{r.detail}</span>
              )}
            </li>
          );
        })}
      </ul>
      {rows.length > limit && <p className="mt-3 text-xs text-muted">Largest {limit} of {rows.length}. The table has all of them.</p>}
    </>
  );
}

/** One whole split into parts, with a legend that carries every value. */
export function Parts({ name, parts, format }: { name: string; parts: { name: string; value: number; color: string }[]; format: (n: number) => string }) {
  const total = parts.reduce((a, p) => a + p.value, 0);
  if (total <= 0) return null;
  return (
    <figure aria-label={name}>
      <div className="flex h-3 gap-0.5" aria-hidden>
        {parts.filter((p) => p.value > 0).map((p) => <span key={p.name} title={`${p.name}: ${format(p.value)}`} className="min-w-0.5 rounded-[3px]" style={{ flexGrow: p.value, flexBasis: 0, background: p.color }} />)}
      </div>
      <figcaption>
        <ul className="mt-3 grid gap-x-6 gap-y-1.5 text-sm sm:grid-cols-2">
          {parts.map((p) => (
            <li key={p.name} className="flex items-center gap-2">
              <span className="size-2.5 shrink-0 rounded-[3px]" style={{ background: p.color }} />
              <span className="text-muted">{p.name}</span>
              <span className="num ml-auto">{format(p.value)}</span>
              <span className="num w-14 text-right text-muted">{((p.value / total) * 100).toFixed(1)}%</span>
            </li>
          ))}
        </ul>
      </figcaption>
    </figure>
  );
}
