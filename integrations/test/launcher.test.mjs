// Runs the exact command strings of every hooks.json, the way each agent runs them.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = join(dirname(fileURLToPath(import.meta.url)), "..");
const windows = process.platform === "win32";
const base = mkdtempSync(join(tmpdir(), "tokwisp it's "));
const commands = (agent) =>
  Object.values(JSON.parse(readFileSync(join(here, agent, agent === "codex" ? "codex/hooks.json" : "hooks/hooks.json"), "utf8")).hooks)
    .flat().flatMap((group) => group.hooks ?? [group]);

function program(dir) {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "tokwisp"), '#!/bin/sh\nprintf "%s|" "$@"; cat\n');
  chmodSync(join(dir, "tokwisp"), 0o755);
  return dir;
}
const plugin = (agent) => {
  const dir = join(base, "plug in", agent);
  cpSync(join(here, agent), dir, { recursive: true, filter: (path) => !path.includes("node_modules") });
  return dir;
};
function call(shell, agent, hook, { env = {}, root = plugin(agent), home = join(base, "empty") } = {}) {
  const command = hook.command.replaceAll("${extensionPath}", root).replaceAll("${PLUGIN_ROOT}", root);
  return spawnSync(shell, ["-c", command], {
    input: "{}", encoding: "utf8", cwd: agent === "cursor" ? root : base,
    env: { PATH: "/usr/bin:/bin", HOME: home, CLAUDE_PLUGIN_ROOT: root, ...env },
  });
}

const shells = ["sh", "bash", "dash", "zsh"].filter((shell) => !windows && spawnSync(shell, ["-c", "exit 0"]).status === 0);
const agents = ["claude-code", "codex", "cursor", "gemini-cli"];

for (const shell of shells) for (const agent of agents) {
  test(`${agent} in ${shell}: found on PATH, in ~/.local/bin, in ~/.tokwisp/bin and through TOKWISP_BIN`, () => {
    for (const hook of commands(agent)) {
      const event = new RegExp(`${agent} ([a-z-]+)`).exec(hook.command)[1];
      const wanted = `hook|${agent}|${event}|{}`;
      const home = join(base, `home-${agent}-${shell}`);
      const places = [
        { env: { PATH: `${program(join(base, "on path"))}:/usr/bin:/bin` } },
        { env: { TOKWISP_BIN: join(program(join(base, "named")), "tokwisp") } },
        { home: dirname(dirname(program(join(home, "a/.local/bin")))) },
        { home: dirname(dirname(program(join(home, "b/.tokwisp/bin")))) },
      ];
      for (const place of places) {
        const result = call(shell, agent, hook, place);
        assert.deepEqual([result.stdout, result.stderr, result.status], [wanted, "", 0], hook.command);
      }
    }
  });
  test(`${agent} in ${shell}: silent when the program or the plugin folder is missing`, () => {
    for (const hook of commands(agent)) {
      const missing = call(shell, agent, hook);
      assert.deepEqual([missing.stdout, missing.stderr, missing.status], [agent === "cursor" ? "{}\n" : "", "", 0]);
      if (agent === "cursor") continue; // Cursor starts the hook inside the folder
      const gone = call(shell, agent, hook, { root: join(base, "gone") });
      assert.equal(gone.stdout, "");
      assert.equal(gone.status, 0, "exit code 2 would block the tool");
    }
  });
}

test("Claude Code: tells once how to get the program, and puts tw within reach", { skip: windows }, () => {
  const hook = commands("claude-code").find(({ command }) => command.includes("session-start"));
  const data = join(base, "data");
  const first = call("sh", "claude-code", hook, { env: { CLAUDE_PLUGIN_DATA: data } });
  assert.match(JSON.parse(first.stdout).systemMessage, /npx -y github:ozodbekyusupoff\/tokwisp --version/);
  assert.equal(call("sh", "claude-code", hook, { env: { CLAUDE_PLUGIN_DATA: data } }).stdout, "");

  const home = join(base, "plain home");
  const bin = program(join(home, ".tokwisp/bin"));
  const envFile = join(base, "env");
  // The apostrophe in the test folder cannot be quoted simply, so that case must write nothing.
  call("sh", "claude-code", hook, { home, env: { CLAUDE_ENV_FILE: envFile } });
  assert.equal(existsSync(envFile), false);
  const simple = mkdtempSync(join(tmpdir(), "tokwisp home "));
  program(join(simple, ".tokwisp/bin"));
  call("sh", "claude-code", hook, { home: simple, env: { CLAUDE_ENV_FILE: envFile } });
  const found = spawnSync("sh", ["-c", `. "$1"; command -v tokwisp`, "sh", envFile], { encoding: "utf8", env: { PATH: "/usr/bin:/bin" } });
  assert.equal(found.stdout.trim(), join(simple, ".tokwisp/bin/tokwisp"));
  assert.ok(bin);
});

test("the MCP entry of the plugin reports a missing program", { skip: windows }, () => {
  const { command, args } = JSON.parse(readFileSync(join(here, "claude-code/.mcp.json"), "utf8")).mcpServers.tokwisp;
  const start = (env) => spawnSync(command, args.map((arg) => arg.replace("${CLAUDE_PLUGIN_ROOT}", join(here, "claude-code"))), { encoding: "utf8", input: "", env });
  const missing = start({ PATH: "/usr/bin:/bin", HOME: join(base, "empty") });
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, /not installed/);
  assert.equal(start({ PATH: `${program(join(base, "on path"))}:/usr/bin:/bin`, HOME: base }).stdout, "mcp|");
});

// Codex starts hooks from cmd or from PowerShell, and `&`, `2>nul`, `;` and quotes differ between them.
test("Codex on Windows gets a command without shell syntax", () => {
  for (const hook of commands("codex")) {
    const [, event] = /codex ([a-z-]+)/.exec(hook.command);
    assert.equal(hook.commandWindows, `tokwisp hook codex ${event}`);
  }
});

test("Windows without Git Bash: PowerShell and cmd find the program, and never block without it", { skip: !windows }, () => {
  const bin = join(base, "windows");
  mkdirSync(bin, { recursive: true });
  writeFileSync(join(bin, "tokwisp.cmd"), "@echo %*\r\n");
  const powershell = (command, env) => spawnSync("powershell.exe", ["-NoProfile", "-Command", command], { input: "{}", encoding: "utf8", env });
  const cmd = (command, env) => spawnSync("cmd.exe", ["/d", "/s", "/c", command], { input: "{}", encoding: "utf8", env, windowsVerbatimArguments: true });
  const found = { ...process.env, PATH: `${bin};${process.env.PATH}` };
  const cases = [
    ...["claude-code", "gemini-cli"].flatMap((agent) => commands(agent).map((hook) => [powershell, agent, hook.command])),
    ...commands("codex").flatMap((hook) => [[powershell, "codex", hook.commandWindows], [cmd, "codex", hook.commandWindows]]),
  ];
  for (const [shell, agent, command] of cases) {
    assert.match(shell(command, found).stdout, new RegExp(`^hook ${agent} [a-z-]+\\s*$`), command);
    const missing = shell(command, process.env);
    assert.equal(missing.stdout.trim(), "", command);
    // Codex reports a hook that could not start and goes on; only 2 blocks the tool.
    if (agent === "codex") assert.notEqual(missing.status, 2, command);
    else assert.equal(missing.status, 0, command);
  }
});
