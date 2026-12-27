import type { Day } from "./types";
import { dayLabel, isoDay, parseDay } from "./format";

export const WEEK = "Week of ";
export interface Bucket { label: string; original: number; optimized: number; net: number; saved_usd: number | null }

const add = (a: number | null, b: number | null) => (a === null ? b : b === null ? a : a + b);

/** Fills days without events with zero (nothing was recorded) and switches to weeks on long ranges. */
export function buckets(daily: Day[]): Bucket[] {
  if (!daily.length) return [];
  const byDay = new Map(daily.map((d) => [d.day, d]));
  const days = [...byDay.keys()].sort();
  const end = parseDay(days[days.length - 1]!);
  const out: Bucket[] = [];
  for (const d = parseDay(days[0]!); d <= end; d.setDate(d.getDate() + 1)) {
    const key = isoDay(d), row = byDay.get(key);
    out.push({ label: dayLabel(key), original: row?.original ?? 0, optimized: row?.optimized ?? 0, net: row?.net ?? 0, saved_usd: row ? row.saved_usd : 0 });
  }
  if (out.length <= 92) return out;
  const weeks: Bucket[] = [], start = parseDay(days[0]!);
  const year = (i: number) => new Date(start.getFullYear(), start.getMonth(), start.getDate() + i).getFullYear();
  for (let i = 0; i < out.length; i += 7) {
    const week = out.slice(i, i + 7);
    weeks.push(week.reduce((a, b) => ({ label: a.label, original: a.original + b.original, optimized: a.optimized + b.optimized,
      net: a.net + b.net, saved_usd: add(a.saved_usd, b.saved_usd) }), { ...week[0]!, label: `${WEEK}${week[0]!.label}, ${year(i)}`, original: 0, optimized: 0, net: 0, saved_usd: null }));
  }
  return weeks;
}

export function running(values: number[]): number[] {
  let sum = 0;
  return values.map((v) => (sum += v));
}

/** Round axis steps that always include zero. */
export function ticks(values: number[], count = 4): number[] {
  const lo = Math.min(0, ...values), hi = Math.max(0, ...values);
  if (lo === hi) return [0, 1];
  const raw = (hi - lo) / count, mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw * 0.999)!;
  const out: number[] = [];
  for (let i = Math.floor(lo / step + 1e-9); ; i++) {
    out.push(Number((i * step).toPrecision(12)));
    if (i * step >= hi - 1e-12) return out;
  }
}
