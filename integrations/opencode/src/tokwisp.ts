// TokWisp for OpenCode 2 and OpenCode 1 (1.18.29 or newer). One file, no dependencies: it can be copied into a plugins folder.
import { spawn } from "node:child_process";
import { accessSync, constants } from "node:fs";
import { homedir } from "node:os";
import { delimiter, isAbsolute, join } from "node:path";
import type { Hooks, PluginInput } from "@opencode-ai/plugin";
import type { Plugin } from "@opencode/plugin";

const TOOLS = new Set(["bash", "shell", "grep", "webfetch", "task"]);
const LIMIT_MS = 5000;

function find(env = process.env) {
  const exe = process.platform === "win32" ? "tokwisp.exe" : "tokwisp";
  const folders = [...(env.PATH ?? env.Path ?? "").split(delimiter), join(homedir(), ".local", "bin"), join(homedir(), ".tokwisp", "bin")];
  return [env.TOKWISP_BIN ?? "", ...folders.filter(isAbsolute).map((dir) => join(dir, exe))].filter(Boolean).find((path) => {
    try {
      accessSync(path, constants.X_OK);
      return true;
    } catch {
      return false;
    }
  });
}

/** Resolves to undefined on any problem: the tool call then goes on unchanged. */
function ask(event: string, payload: Record<string, unknown>): Promise<Record<string, unknown> | undefined> {
  const program = find();
  if (!program) return Promise.resolve(undefined);
  return new Promise((resolve) => {
    const child = spawn(program, ["hook", "opencode", event], { stdio: ["pipe", "pipe", "ignore"], timeout: LIMIT_MS, windowsHide: true });
    let out = "";
    child.stdout.setEncoding("utf8").on("data", (part) => (out += part));
    child.on("error", () => resolve(undefined));
    child.on("close", (code) => {
      try {
        resolve(code === 0 && out ? JSON.parse(out) : undefined);
      } catch {
        resolve(undefined);
      }
    });
    child.stdin.on("error", () => {});
    child.stdin.end(JSON.stringify(payload));
  });
}

const isShell = (tool: string) => tool === "bash" || tool === "shell";

async function rewritten(tool: string, args: any, sessionID: string, cwd: string) {
  if (!isShell(tool) || typeof args?.command !== "string") return undefined;
  const command = (await ask("tool.execute.before", { tool, args, sessionID, cwd }))?.command;
  return typeof command === "string" && command ? command : undefined;
}

async function shortened(tool: string, args: any, sessionID: string, cwd: string, output: unknown) {
  if (!TOOLS.has(tool) || typeof output !== "string" || !output) return undefined;
  const text = (await ask("tool.execute.after", { tool, args, sessionID, cwd, output }))?.output;
  return typeof text === "string" && text ? text : undefined;
}

export default {
  id: "tokwisp",

  async setup(ctx) {
    const cwd = ctx.location.directory;
    // In code mode a script reads the result, so it must stay as it is.
    await ctx.tool.hook("execute.before", async (event) => {
      if (event.codemode) return;
      const command = await rewritten(event.tool, event.input, event.sessionID, cwd);
      if (command) event.input = { ...(event.input as object), command };
    });
    await ctx.tool.hook("execute.after", async (event) => {
      if (event.status !== "completed" || event.codemode) return;
      const { content = typeof event.result.output === "string" ? event.result.output : undefined } = event.result;
      if (typeof content === "string") {
        const text = await shortened(event.tool, event.input, event.sessionID, cwd, content);
        if (text) event.result = { ...event.result, content: text };
      } else if (Array.isArray(content)) {
        const only = content.filter((part) => part.type === "text");
        if (only.length !== 1) return;
        const text = await shortened(event.tool, event.input, event.sessionID, cwd, only[0].text);
        if (text) event.result = { ...event.result, content: content.map((part) => (part === only[0] ? { ...part, text } : part)) };
      }
    });
  },

  async server(input: PluginInput): Promise<Hooks> {
    const cwd = input.directory;
    return {
      "tool.execute.before": async ({ tool, sessionID }, output) => {
        const command = await rewritten(tool, output.args, sessionID, cwd);
        if (command) output.args.command = command; // the host keeps its own reference: change the object, do not replace it
      },
      "tool.execute.after": async ({ tool, sessionID, args }, output) => {
        const text = await shortened(tool, args, sessionID, cwd, output.output);
        if (text) output.output = text;
      },
    };
  },
} satisfies Plugin.Plugin & { server(input: PluginInput): Promise<Hooks> };
