import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const scripts = dirname(fileURLToPath(import.meta.url));
const run = (name, args = [], env = {}) =>
  spawnSync(process.execPath, [join(scripts, name), ...args], { encoding: "utf8", env: { ...process.env, ...env } });

test("sync-version changes every file and check mode sees one that was missed", () => {
  const root = mkdtempSync(join(tmpdir(), "tokwisp-version-"));
  const skip = new Set(["node_modules", "target", ".git", "dist", "out", "release", "docs", "benchmarks", "crates"]);
  cpSync(join(scripts, ".."), root, { recursive: true, filter: (path) => !skip.has(basename(path)) });
  const env = { TOKWISP_ROOT: root };
  assert.equal(run("sync-version.mjs", ["9.8.7"], env).status, 0);
  assert.equal(run("sync-version.mjs", ["--check", "v9.8.7"], env).status, 0);
  assert.match(readFileSync(join(root, "Cargo.toml"), "utf8"), /^version = "9\.8\.7"/m);
  const server = JSON.parse(readFileSync(join(root, "packages/mcp-server/server.json"), "utf8"));
  assert.deepEqual([server.version, server.packages[0].version], ["9.8.7", "9.8.7"]);
  assert.match(server.$schema, /2025-12-11/);
  const lock = JSON.parse(readFileSync(join(root, "integrations/vscode/package-lock.json"), "utf8"));
  assert.deepEqual([lock.version, lock.packages[""].version, Object.values(lock.packages).filter((entry) => entry.version === "9.8.7").length], ["9.8.7", "9.8.7", 1]);
  const file = join(root, "packages/installer/package.json");
  writeFileSync(file, readFileSync(file, "utf8").replace("9.8.7", "9.8.6"));
  const check = run("sync-version.mjs", ["--check"], env);
  assert.equal(check.status, 1);
  assert.match(check.stderr, /packages\/installer\/package\.json/);
  assert.equal(run("sync-version.mjs", ["one"], env).status, 2);
});

test("the copies inside the plugins are current", () => {
  const { status, stderr } = run("sync-copies.mjs", ["--check"]);
  assert.equal(status, 0, stderr);
});
