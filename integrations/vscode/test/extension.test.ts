// Loads the built bundle with a fake `vscode` module: checks what is registered and what reaches the user.
import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import Module, { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const require = createRequire(import.meta.url);
const manifest = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const fake = join(mkdtempSync(join(tmpdir(), "tokwisp-ext-")), "tokwisp");
writeFileSync(fake, `#!/bin/sh
case "$1" in
stats) echo '{"totals":{"net":12345,"percent":61.2,"events":7}}';;
compress) cat >/dev/null; echo '{"text":"short","original_tokens":100,"optimized_tokens":4}';;
expand) echo "full text of $2";;
doctor) echo "PATH: problem"; exit 1;;
esac
`);
chmodSync(fake, 0o755);

function host(trusted: boolean) {
  const commands = new Map<string, () => Promise<void>>();
  const seen = { clipboard: "long text", shown: [] as string[], output: "", terminal: undefined as any, provider: undefined as any, opened: "" };
  const item = { text: "", tooltip: "", show() {}, hide() {}, dispose() {} } as any;
  const event = () => ({ dispose() {} });
  const say = async (text: string) => void seen.shown.push(text);
  const vscode = {
    StatusBarAlignment: { Right: 2 },
    EventEmitter: class { event = event; fire() {} dispose() {} },
    McpStdioServerDefinition: class { cwd: any; label: any; command: any; args: any; constructor(label: any, command: any, args: any) { Object.assign(this, { label, command, args }); } },
    Uri: { parse: (value: string) => value },
    window: {
      state: { focused: true }, terminals: [], activeTextEditor: undefined,
      createStatusBarItem: () => item,
      createOutputChannel: () => ({ append: (text: string) => (seen.output += text), clear() {}, show() {}, dispose() {} }),
      createTerminal: (options: any) => ((seen.terminal = options), { show() {} }),
      showInformationMessage: say, showErrorMessage: say, showWarningMessage: say,
      showInputBox: async () => "tw_7k2m9qx4ab", showQuickPick: async (items: any[]) => items[1],
      showTextDocument: async () => {}, onDidChangeWindowState: event,
    },
    workspace: {
      isTrusted: trusted, workspaceFolders: [{ uri: { scheme: "file", path: "/project" } }],
      getConfiguration: () => ({ get: (key: string, fallback: unknown) => (key === "path" ? fake : fallback) }),
      openTextDocument: async ({ content }: any) => ((seen.opened = content), {}),
      onDidGrantWorkspaceTrust: event, onDidChangeConfiguration: event,
    },
    env: { clipboard: { readText: async () => seen.clipboard, writeText: async (text: string) => void (seen.clipboard = text) } },
    commands: { registerCommand: (name: string, action: () => Promise<void>) => (commands.set(name, action), { dispose() {} }) },
    lm: { registerMcpServerDefinitionProvider: (_id: string, provider: any) => ((seen.provider = provider), { dispose() {} }) },
  };
  const load = (Module as any)._load;
  (Module as any)._load = (name: string, ...rest: unknown[]) => (name === "vscode" ? vscode : load(name, ...rest));
  const bundle = require.resolve("../dist/extension.js");
  delete require.cache[bundle];
  const subscriptions: { dispose(): void }[] = [];
  require(bundle).activate({ subscriptions, extension: { packageJSON: manifest } });
  (Module as any)._load = load;
  return { commands, seen, item, stop: () => subscriptions.forEach((entry) => entry.dispose()) };
}

test("every command in the manifest works against the CLI", { skip: process.platform === "win32" }, async () => {
  const { commands, seen, item, stop } = host(true);
  assert.deepEqual([...commands.keys()].sort(), manifest.contributes.commands.map((entry: any) => entry.command).sort());
  for (let wait = 0; !item.text && wait < 200; wait++) await new Promise((done) => setTimeout(done, 25));
  assert.equal(item.text, "$(zap) 12.3K");
  await commands.get("tokwisp.compressClipboard")!();
  assert.equal(seen.clipboard, "short");
  await commands.get("tokwisp.expandReference")!();
  assert.equal(seen.opened, "full text of tw_7k2m9qx4ab\n");
  await commands.get("tokwisp.doctor")!();
  assert.match(seen.output, /PATH: problem/);
  await commands.get("tokwisp.changeMode")!();
  assert.match(seen.shown.at(-1)!, /safe/);
  await commands.get("tokwisp.openDashboard")!();
  assert.deepEqual(seen.terminal.shellArgs, ["dashboard"]);
  const [server] = seen.provider.provideMcpServerDefinitions();
  assert.deepEqual([server.command, server.args, server.cwd.path], [fake, ["mcp"], "/project"]);
  stop();
});

test("no MCP server in an untrusted workspace", () => {
  const { seen, stop } = host(false);
  assert.deepEqual(seen.provider.provideMcpServerDefinitions(), []);
  stop();
});
