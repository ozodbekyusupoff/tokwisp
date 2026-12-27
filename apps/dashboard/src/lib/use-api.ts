import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { request } from "./api";

/** False when the reader paused live updates. */
export const LiveUpdates = createContext(true);
export const POLL_MS = 3000;

export interface Loaded<T> {
  data: T | null;
  error: Error | null;
  /** True while `data` still belongs to the previous path. */
  stale: boolean;
  /** When `data` was last confirmed by the server. */
  at: number | null;
  reload: () => void;
}

/** GETs a JSON path and, with `poll`, repeats every 3 s while the tab is visible. Without `poll` it repeats only until it has an answer. A null path waits. */
export function useApi<T>(path: string | null, poll = true): Loaded<T> {
  const live = useContext(LiveUpdates) && poll;
  const [state, set] = useState<{ path: string | null; data: T | null; error: Error | null; at: number | null }>(
    { path: null, data: null, error: null, at: null });
  const [nonce, setNonce] = useState(0);
  const last = useRef({ path: "", text: "" });
  const mode = useRef({ live, poll });
  mode.current = { live, poll };

  useEffect(() => {
    if (!path) return;
    const ctl = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let busy = false, failed = false;
    const run = async () => {
      clearTimeout(timer);
      if (busy) return;
      busy = true;
      try {
        const text = await (await request(path, { signal: ctl.signal })).text();
        const same = last.current.path === path && last.current.text === text;
        const parsed = same ? null : (JSON.parse(text) as T);
        last.current = { path, text };
        failed = false;
        // Unchanged answers keep the old object, so memoised charts do not redraw.
        set((s) => ({ path, data: same ? s.data : parsed, error: null, at: Date.now() }));
      } catch (e) {
        if (ctl.signal.aborted) return;
        failed = true;
        // Numbers of another range or filter must not stand in for the ones that failed to load.
        if (last.current.path !== path) last.current = { path: "", text: "" };
        set((s) => (s.path === path ? { ...s, error: e as Error } : { path, data: null, error: e as Error, at: null }));
      } finally {
        busy = false;
        if (!ctl.signal.aborted && !document.hidden) timer = setTimeout(tick, POLL_MS);
      }
    };
    const tick = () => {
      if (mode.current.live || (failed && !mode.current.poll)) void run();
      else timer = setTimeout(tick, POLL_MS);
    };
    const onVisible = () => {
      clearTimeout(timer);
      if (!document.hidden) tick();
    };
    void run();
    document.addEventListener("visibilitychange", onVisible);
    return () => { ctl.abort(); clearTimeout(timer); document.removeEventListener("visibilitychange", onVisible); };
  }, [path, nonce]);

  return {
    data: state.data, error: state.error, at: state.at, stale: state.data !== null && state.path !== path,
    reload: useCallback(() => setNonce((n) => n + 1), []),
  };
}
