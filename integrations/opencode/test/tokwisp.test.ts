import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { before, test } from "node:test";
import plugin from "../src/tokwisp.ts";

const options = { skip: process.platform === "win32" };
const dir = mkdtempSync(join(tmpdir(), "tokwisp-opencode-"));
const program = join(dir, "tokwisp");
const answer = (body: string) => {
  writeFileSync(program, `#!${process.execPath}\nconst v = JSON.parse(require("fs").readFileSync(0, "utf8")); const event = process.argv[4];\n${body}\n`);
  chmodSync(program, 0o755);
};
const REAL = `console.log(JSON.stringify(event === "tool.execute.before" ? { command: "tokwisp run -- " + v.args.command } : { output: v.tool + ":" + v.cwd + ":" + v.output.length }));`;
before(() => (process.env.TOKWISP_BIN = program));

/** The part of each host that calls the hooks, as described in docs/research/other-agents.md. */
async function v2() {
  const hooks: Record<string, (event: any) => Promise<void>> = {};
  await plugin.setup({ location: { directory: "/work" }, tool: { hook: async (name: string, run: any) => void (hooks[name] = run) } } as any);
  return hooks;
}
const v1 = () => plugin.server({ directory: "/work" } as any) as Promise<any>;

test("version 2: command and every shape of content", options, async () => {
  answer(REAL);
  const hooks = await v2();
  const call = { tool: "shell", sessionID: "s", codemode: false, input: { command: "npm test", timeout: 5 } as any };
  await hooks["execute.before"](call);
  assert.deepEqual(call.input, { command: "tokwisp run -- npm test", timeout: 5 });

  const inScript = { ...call, codemode: true, input: { command: "npm test" } };
  await hooks["execute.before"](inScript);
  assert.deepEqual(inScript.input, { command: "npm test" });

  const after = async (result: any, extra = {}) => {
    const event = { ...call, status: "completed", result: Object.freeze(result), ...extra } as any;
    await hooks["execute.after"](event);
    return event.result;
  };
  assert.deepEqual(await after({ content: "12345", metadata: { exit: 0 } }), { content: "shell:/work:5", metadata: { exit: 0 } });
  assert.deepEqual(await after({ output: "123" }), { output: "123", content: "shell:/work:3" });
  const file = { type: "file", uri: "file:///x", mime: "image/png" };
  assert.deepEqual(await after({ content: [{ type: "text", text: "1234" }, file] }), { content: [{ type: "text", text: "shell:/work:4" }, file] });
  for (const same of [{ output: { a: 1 } }, { output: [null] }, { content: [file] }]) assert.equal(await after(same), same);
  const script = { content: "12345" };
  assert.equal(await after(script, { codemode: true }), script);
  assert.equal(await after(script, { tool: "read" }), script);
});

test("version 1: the host's own objects are changed in place", options, async () => {
  answer(REAL);
  const hooks = await v1();
  const args = { command: "npm test" };
  await hooks["tool.execute.before"]({ tool: "bash", sessionID: "s", callID: "c" }, { args });
  assert.equal(args.command, "tokwisp run -- npm test");
  const output = { title: "t", output: "12345", metadata: {} };
  await hooks["tool.execute.after"]({ tool: "bash", sessionID: "s", callID: "c", args }, output);
  assert.equal(output.output, "bash:/work:5");
  const mcp: any = { content: [{ type: "text", text: "x" }] };
  await hooks["tool.execute.after"]({ tool: "server_tool", sessionID: "s", callID: "c", args: {} }, mcp);
  assert.deepEqual(mcp, { content: [{ type: "text", text: "x" }] });
});

test("any failure leaves the call as it was", options, async () => {
  const hooks = await v1();
  for (const body of ["process.exit(3)", 'console.log("not json")', "", "console.log(JSON.stringify({ output: 5, command: 5 }))"]) {
    answer(body);
    const args = { command: "ls" };
    const output = { title: "", output: "text", metadata: {} };
    await hooks["tool.execute.before"]({ tool: "bash", sessionID: "s", callID: "c" }, { args });
    await hooks["tool.execute.after"]({ tool: "bash", sessionID: "s", callID: "c", args }, output);
    assert.deepEqual([args.command, output.output], ["ls", "text"]);
  }
});
