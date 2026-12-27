const KEY = "tokwisp-token";
let memory = "";

/** Blocked storage must not leave a blank page: the token then lives in memory until the tab closes. */
function token(): string {
  try { return sessionStorage.getItem(KEY) ?? memory; } catch { return memory; }
}

/** Moves the token from "#t=..." to sessionStorage and removes it from the address bar and history entry. */
export function takeToken(): void {
  const found = /^#t=([^&]+)/.exec(location.hash)?.[1];
  if (!found) return;
  memory = found;
  try { sessionStorage.setItem(KEY, found); } catch { /* kept in memory */ }
  history.replaceState(null, "", location.pathname + location.search + "#/overview");
}

export class ApiError extends Error {
  constructor(message: string, readonly kind: "auth" | "offline" | "server") { super(message); }
}

export async function request(path: string, init: RequestInit = {}): Promise<Response> {
  const timeout = AbortSignal.timeout(15_000);
  let res: Response;
  try {
    res = await fetch(path, {
      ...init,
      cache: "no-store",
      signal: init.signal ? AbortSignal.any([init.signal, timeout]) : timeout,
      headers: { "X-TokWisp-Token": token(), ...init.headers },
    });
  } catch (e) {
    if (init.signal?.aborted) throw e;
    throw new ApiError("The TokWisp process is not answering. If you closed it, run tokwisp dashboard again.", "offline");
  }
  if (res.status === 401 || res.status === 403)
    throw new ApiError("This page has no valid access token. Run tokwisp dashboard to open a fresh link.", "auth");
  if (!res.ok) {
    const detail = (await res.text().catch(() => "")).trim().slice(0, 200);
    throw new ApiError(`TokWisp answered with error ${res.status}${detail ? `: ${detail}` : "."}`, "server");
  }
  return res;
}

export const send = async (method: "PUT" | "POST", path: string, body: unknown) =>
  request(path, { method, body: JSON.stringify(body), headers: { "Content-Type": "application/json" } });

export function save(name: string, blob: Blob): void {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
