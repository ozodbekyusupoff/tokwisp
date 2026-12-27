import { execFile } from "node:child_process";
import { accessSync, constants, statSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, isAbsolute, join } from "node:path";

export const MODES = [
  ["auto", "Pick the level for each output"],
  ["safe", "Only repeated, empty and progress lines"],
  ["balanced", "Default: also passed tests and routine steps"],
  ["aggressive", "Also long bodies; errors stay complete"],
  ["extreme", "Shortest view; expand references when needed"],
] as const;

export type Compressed = { text: string; original_tokens: number; optimized_tokens: number };
export type Today = { net: number; percent: number; events: number };

const executable = (path: string) => {
  try {
    accessSync(path, constants.X_OK);
    return statSync(path).isFile();
  } catch {
    return false;
  }
};

/** A path from the user's own settings wins; a wrong one is an error, not a reason to run another binary. */
export function findBinary(setting: string, env: NodeJS.ProcessEnv = process.env, home = homedir()): string | undefined {
  const exe = process.platform === "win32" ? "tokwisp.exe" : "tokwisp";
  if (setting) return isAbsolute(setting) && executable(setting) ? setting : undefined;
  return [
    env.TOKWISP_BIN ?? "",
    ...(env.PATH ?? env.Path ?? "").split(delimiter).filter(isAbsolute).map((dir) => join(dir, exe)),
    join(home, ".local", "bin", exe),
    join(home, ".tokwisp", "bin", exe),
  ].find((path) => isAbsolute(path) && executable(path));
}

export function run(binary: string, args: string[], input = "", cwd = homedir()): Promise<string> {
  return new Promise((resolve, reject) => {
    const child = execFile(binary, args, { cwd, timeout: 30_000, maxBuffer: 64 * 1024 * 1024, windowsHide: true }, (error, stdout, stderr) =>
      error ? reject(new Error((stderr || stdout).trim() || error.message)) : resolve(stdout));
    child.stdin?.on("error", () => {}); // the process may exit without reading its input
    child.stdin?.end(input);
  });
}

export function parseToday(json: string): Today {
  const { net, percent, events } = JSON.parse(json).totals;
  if (![net, percent, events].every(Number.isFinite)) throw new Error("unexpected output of tokwisp stats");
  return { net, percent, events };
}

export function parseCompressed(json: string): Compressed {
  const value = JSON.parse(json);
  if (typeof value.text !== "string" || !Number.isFinite(value.original_tokens) || !Number.isFinite(value.optimized_tokens))
    throw new Error("unexpected output of tokwisp compress");
  return value;
}

export const count = (n: number) =>
  new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 }).format(n);

export const findReference = (text: string) => /\btw_[a-z0-9]{4,32}\b/.exec(text)?.[0];
