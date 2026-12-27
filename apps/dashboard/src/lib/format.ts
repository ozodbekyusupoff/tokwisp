const full = new Intl.NumberFormat("en-US", { maximumFractionDigits: 0 });
const short = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 });
const MINUS = "\u2212";
export const NONE = "\u2014";

const sign = (n: number, text: string) => (n < 0 ? MINUS + text : text);

/** 1,234,567 */
export const int = (n: number | null | undefined) => (n == null ? NONE : sign(Math.round(n), full.format(Math.abs(n))));
/** Whole below 10,000, then 12.3K, 4.5M. */
export const compact = (n: number | null | undefined) =>
  n == null ? NONE : Math.abs(n) < 10_000 ? int(n) : sign(n, short.format(Math.abs(n)));

/** Null means "no price known", which is never shown as $0. */
export function usd(n: number | null | undefined): string {
  if (n == null) return NONE;
  const a = Math.abs(n);
  const digits = a === 0 || a >= 0.1 ? 2 : a >= 0.01 ? 3 : 4;
  if (a > 0 && a < 0.0001) return sign(n, "<$0.0001");
  return sign(n, "$" + a.toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits }));
}
/** List prices are shown with every digit they have. */
export const price = (n: number | null | undefined) =>
  n == null ? NONE : "$" + n.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 6 });
/** Takes 0..100. */
export const pct = (n: number | null | undefined) =>
  n == null || !Number.isFinite(n) ? NONE : sign(Math.round(n * 10) / 10, Math.abs(n).toFixed(1) + "%");
/** Part of whole as 0..100, null when there is no whole. */
export const share = (part: number, whole: number) => (whole > 0 ? (part / whole) * 100 : null);
export const ms = (n: number | null | undefined) =>
  n == null ? NONE : n >= 1000 ? (n / 1000).toFixed(1) + " s" : n.toFixed(n < 10 ? 1 : 0) + " ms";
export function bytes(n: number): string {
  let i = 0;
  while (n >= 1024 && i < 4) { n /= 1024; i++; }
  return (i ? n.toFixed(1) : n) + " " + ["B", "KB", "MB", "GB", "TB"][i];
}
export const dateTime = (ts: number) =>
  new Date(ts).toLocaleString("en-US", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
/** Clock time today, date and time before that. */
export const time = (ts: number, now = Date.now()) => new Date(ts).toDateString() !== new Date(now).toDateString() ? dateTime(ts) :
  new Date(ts).toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
export const ago = (ts: number, now: number) => {
  const s = Math.max(0, Math.round((now - ts) / 1000));
  return s < 60 ? `${s}s ago` : s < 3600 ? `${Math.floor(s / 60)}m ago` : s < 86400 ? `${Math.floor(s / 3600)}h ago` : `${Math.floor(s / 86400)}d ago`;
};
export const duration = (from: number, to: number) => {
  const m = Math.max(0, Math.round((to - from) / 60000));
  return m < 1 ? "<1 min" : m < 60 ? `${m} min` : `${Math.floor(m / 60)}h ${m % 60}m`;
};
/** "passed-tests" -> "Passed tests" */
export const title = (id: string) => {
  const t = id.replace(/[-_]+/g, " ").trim();
  return t.charAt(0).toUpperCase() + t.slice(1);
};
/** "YYYY-MM-DD" is a calendar day, so it is read as local time and never shifted. */
export const parseDay = (day: string) => {
  const [y = 1970, m = 1, d = 1] = day.split("-").map(Number);
  return new Date(y, m - 1, d);
};
export const isoDay = (d: Date) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
export const dayLabel = (day: string) => parseDay(day).toLocaleDateString("en-US", { month: "short", day: "numeric" });
