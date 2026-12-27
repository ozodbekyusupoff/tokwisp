import { useSyncExternalStore } from "react";
import { parseDay } from "./format";

/** #/page/id?range=7d&project=... — filters live in the address, so reload and back keep them. */
export interface Route { page: string; id: string | null; params: URLSearchParams }

export function parseHash(hash: string): Route {
  const [path = "", query = ""] = hash.replace(/^#\/?/, "").split("?", 2);
  const [page, id] = path.split("/");
  let decoded: string | null = null;
  try { decoded = id ? decodeURIComponent(id) : null; } catch { /* malformed escape: treat as no id */ }
  return { page: page || "overview", id: decoded, params: new URLSearchParams(query) };
}
export function href(page: string, params?: URLSearchParams, id?: string): string {
  const q = params?.toString();
  return `#/${page}${id ? "/" + encodeURIComponent(id) : ""}${q ? "?" + q : ""}`;
}
/** Copy of the filters with some changed; empty removes one. */
export function withParams(params: URLSearchParams, change: Record<string, string>): URLSearchParams {
  const next = new URLSearchParams(params);
  for (const [k, v] of Object.entries(change)) v ? next.set(k, v) : next.delete(k);
  return next;
}
const subscribe = (cb: () => void) => {
  addEventListener("hashchange", cb);
  return () => removeEventListener("hashchange", cb);
};
export const useHash = () => useSyncExternalStore(subscribe, () => location.hash);

export const RANGES = [
  ["session", "Current session"], ["today", "Today"], ["7d", "7 days"], ["30d", "30 days"], ["all", "All time"], ["custom", "Custom"],
] as const;
export const DEFAULT_RANGE = "7d";

/** API query for the chosen range and filters. Starts on local midnights, so the query is stable while polling. */
export function apiQuery(params: URLSearchParams, now: Date, currentSession: string | null): string {
  const q = new URLSearchParams();
  const midnight = (daysAgo: number) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - daysAgo).getTime();
  const range = params.get("range") ?? DEFAULT_RANGE;
  if (range === "session" && currentSession) q.set("session", currentSession);
  if (range === "today") q.set("from", String(midnight(0)));
  if (range === "7d") q.set("from", String(midnight(6)));
  if (range === "30d") q.set("from", String(midnight(29)));
  if (range === "custom") {
    const from = params.get("from"), to = params.get("to");
    if (from) q.set("from", String(parseDay(from).getTime()));
    if (to) {
      const d = parseDay(to);
      q.set("to", String(new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1).getTime() - 1));
    }
  }
  for (const k of ["project", "model", "agent"]) {
    const v = params.get(k);
    if (v) q.set(k, v);
  }
  const s = q.toString();
  return s ? "?" + s : "";
}
