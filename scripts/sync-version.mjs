#!/usr/bin/env node
// One version everywhere. The workspace Cargo.toml is the source.
//   node scripts/sync-version.mjs          write it into every other file
//   node scripts/sync-version.mjs 0.2.0    set a new version, then write it everywhere
//   node scripts/sync-version.mjs --check  fail when a file differs (CI; the release also passes the tag: --check v0.2.0)
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = process.env.TOKWISP_ROOT || join(dirname(fileURLToPath(import.meta.url)), "..");
const at = (file) => join(root, file);
const CARGO = /^(\[workspace\.package\]\s[^[]*?^version = ")([^"]+)/m;
const JSON_VERSION = /^(\s*"version": ")([^"]+)/gm;
const LOCK_VERSION = /^(  "version": "|    "": \{\r?\n      "name": "[^"]+",\r?\n      "version": ")([^"]+)/gm;
const files = [
  ["Cargo.lock", /^(name = "tokwisp[\w-]*"\r?\nversion = ")([^"]+)/gm],
  ["skills/tokwisp/SKILL.md", /^(  version: ")([^"]+)/m],
  ...[
    "package.json", "packages/installer/package.json", "packages/mcp-server/server.json",
    "apps/dashboard/package.json", "apps/website/package.json",
    "integrations/vscode/package.json", "integrations/opencode/package.json",
    "integrations/claude-code/.claude-plugin/plugin.json", "integrations/codex/.codex-plugin/plugin.json", "integrations/claude-code/.codex-plugin/plugin.json",
    "integrations/cursor/.cursor-plugin/plugin.json", "integrations/gemini-cli/gemini-extension.json",
  ].map((file) => [file, JSON_VERSION]),
  ...["apps/dashboard", "apps/website", "integrations/vscode", "integrations/opencode"].map((folder) => [`${folder}/package-lock.json`, LOCK_VERSION]),
];

const args = process.argv.slice(2);
const check = args.includes("--check");
const given = args.find((arg) => arg !== "--check")?.replace(/^v/, "");
if (given && !/^\d+\.\d+\.\d+$/.test(given)) {
  console.error(`not a version: ${given}`);
  process.exit(2);
}
const cargo = readFileSync(at("Cargo.toml"), "utf8");
const current = CARGO.exec(cargo)?.[2];
if (!current) throw new Error("no version under [workspace.package] in Cargo.toml");
const version = given ?? current;
const problems = [];
if (version !== current) {
  if (check) problems.push(`Cargo.toml has ${current}, expected ${version}`);
  else writeFileSync(at("Cargo.toml"), cargo.replace(CARGO, `$1${version}`));
}
for (const [file, pattern] of files) {
  if (!existsSync(at(file))) {
    problems.push(`${file} is missing`);
    continue;
  }
  const text = readFileSync(at(file), "utf8");
  let found = 0;
  const next = text.replace(pattern, (_, before) => (found++, before + version));
  if (!found) problems.push(`${file} has no version`);
  else if (next !== text) {
    if (check) problems.push(`${file} does not have version ${version}`);
    else {
      writeFileSync(at(file), next);
      console.log(`updated ${file}`);
    }
  }
}
for (const problem of problems) console.error(problem);
if (check && !problems.length) console.log(`version ${version} everywhere`);
process.exit(problems.length ? 1 : 0);
