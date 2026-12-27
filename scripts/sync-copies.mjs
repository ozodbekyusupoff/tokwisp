#!/usr/bin/env node
// Plugins are installed as separate folders, so each carries a real copy of the skill and the launcher.
// `node scripts/sync-copies.mjs` writes the copies, `--check` fails when one differs from its source.
import { cpSync, existsSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const copies = [
  ["skills/tokwisp", "integrations/claude-code/skills/tokwisp"],
  ["skills/tokwisp", "integrations/codex/skills/tokwisp"],
  ...["claude-code", "codex", "cursor", "gemini-cli"].map((name) => ["integrations/shared/tokwisp.sh", `integrations/${name}/hooks/tokwisp.sh`]),
  // Codex reads this repository's Claude Code catalog and prefers a .codex-plugin manifest in the folder it finds there.
  ...[".codex-plugin", "codex"].map((name) => [`integrations/codex/${name}`, `integrations/claude-code/${name}`]),
  ...["integrations/vscode", "packages/installer"].map((folder) => ["LICENSE", `${folder}/LICENSE`]),
];
const snapshot = (path) => {
  if (!existsSync(path)) return "missing";
  try {
    return JSON.stringify(readdirSync(path, { recursive: true, withFileTypes: true })
      .filter((entry) => entry.isFile())
      .map((entry) => join(entry.parentPath, entry.name))
      .sort()
      .map((file) => [file.slice(path.length), readFileSync(file, "utf8")]));
  } catch (error) {
    if (error.code !== "ENOTDIR") throw error;
    return readFileSync(path, "utf8");
  }
};
const stale = copies.filter(([from, to]) => snapshot(join(root, from)) !== snapshot(join(root, to)));
if (process.argv.includes("--check")) {
  for (const [from, to] of stale) console.error(`${to} differs from ${from}: run node scripts/sync-copies.mjs`);
  process.exit(stale.length ? 1 : 0);
}
for (const [from, to] of stale) {
  rmSync(join(root, to), { recursive: true, force: true });
  cpSync(join(root, from), join(root, to), { recursive: true });
  console.log(`updated ${to}`);
}
