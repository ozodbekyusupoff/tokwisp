import * as vscode from "vscode";
import { MODES, count, findBinary, findReference, parseCompressed, parseToday, run } from "./core.ts";

const INSTALL = "https://github.com/ozodbekyusupoff/tokwisp#install";
const REFRESH_MS = 60_000;
const setting = <T>(key: string, fallback: T) => vscode.workspace.getConfiguration("tokwisp").get(key, fallback);
const binary = () => findBinary(setting("path", ""));

async function needBinary() {
  const found = binary();
  if (found) return found;
  const wrong = setting("path", "");
  const text = wrong ? `TokWisp: no program at the path in "tokwisp.path" (${wrong}).` : "TokWisp: the tokwisp program is not installed.";
  const pick = await vscode.window.showWarningMessage(text, wrong ? "Open Settings" : "How to Install");
  if (pick === "Open Settings") await vscode.commands.executeCommand("workbench.action.openSettings", "tokwisp.path");
  else if (pick) await vscode.env.openExternal(vscode.Uri.parse(INSTALL));
  return undefined;
}

export function activate(context: vscode.ExtensionContext) {
  const status = vscode.window.createStatusBarItem("tokwisp.savings", vscode.StatusBarAlignment.Right, 90);
  status.name = "TokWisp";
  status.command = "tokwisp.openDashboard";
  const output = vscode.window.createOutputChannel("TokWisp");
  const mcpChanged = new vscode.EventEmitter<void>();
  let busy = false;

  async function refresh() {
    const program = binary();
    if (!program || !setting("statusBar.enabled", true)) return status.hide();
    if (busy) return;
    busy = true;
    try {
      const { net, percent, events } = parseToday(await run(program, ["stats", "--today", "--json"]));
      status.text = `$(zap) ${count(net)}`;
      status.accessibilityInformation = { label: `TokWisp: ${count(net)} tokens saved today` };
      status.tooltip = events
        ? `TokWisp: ${net.toLocaleString("en")} tokens saved today (${percent.toFixed(1)}% net, ${events} outputs). Estimated on this machine.`
        : "TokWisp: no agent output handled today.";
    } catch (error) {
      status.text = "$(zap) -";
      status.tooltip = `TokWisp: ${(error as Error).message}`;
    } finally {
      busy = false;
    }
    status.show();
  }

  const command = (name: string, action: (program: string) => Promise<unknown>) =>
    vscode.commands.registerCommand(`tokwisp.${name}`, async () => {
      const program = await needBinary();
      if (!program) return;
      try {
        await action(program);
      } catch (error) {
        void vscode.window.showErrorMessage(`TokWisp: ${(error as Error).message}`);
      }
    });

  async function compressToClipboard(program: string, text: string) {
    if (!text.trim()) return void vscode.window.showInformationMessage("TokWisp: there is no text to compress.");
    const result = parseCompressed(await run(program, ["compress", "--json"], text));
    await vscode.env.clipboard.writeText(result.text);
    void vscode.window.showInformationMessage(
      `TokWisp: copied. ${count(result.original_tokens)} to ${count(result.optimized_tokens)} tokens (estimate).`);
  }

  context.subscriptions.push(
    status, output, mcpChanged,

    // A terminal keeps the server visible, ends it when closed, and forwards the port in remote windows.
    command("openDashboard", async (program) => {
      vscode.window.terminals.find((terminal) => terminal.name === "TokWisp Dashboard" && !terminal.exitStatus)?.dispose();
      vscode.window.createTerminal({ name: "TokWisp Dashboard", shellPath: program, shellArgs: ["dashboard"], isTransient: true }).show(true);
    }),
    command("changeMode", async (program) => {
      const pick = await vscode.window.showQuickPick(MODES.map(([label, description]) => ({ label, description })), { title: "TokWisp mode" });
      if (!pick) return;
      await run(program, ["mode", pick.label]);
      void vscode.window.showInformationMessage(`TokWisp mode: ${pick.label}.`);
    }),
    command("compressSelection", async (program) => {
      const editor = vscode.window.activeTextEditor;
      await compressToClipboard(program, editor ? editor.document.getText(editor.selection) : "");
    }),
    command("compressClipboard", async (program) => compressToClipboard(program, await vscode.env.clipboard.readText())),
    command("expandReference", async (program) => {
      const editor = vscode.window.activeTextEditor;
      const near = editor && (editor.selection.isEmpty ? editor.document.lineAt(editor.selection.active.line).text : editor.document.getText(editor.selection));
      const typed = await vscode.window.showInputBox({
        title: "Expand a TokWisp reference", placeHolder: "tw_7k2m9qx4ab", value: findReference(near ?? "") ?? "",
        validateInput: (value) => (findReference(value) ? undefined : "A reference looks like tw_7k2m9qx4ab"),
      });
      const reference = typed && findReference(typed);
      if (!reference) return;
      const content = await run(program, ["expand", reference]);
      await vscode.window.showTextDocument(await vscode.workspace.openTextDocument({ content }));
    }),
    command("doctor", async (program) => {
      output.clear();
      output.show(true);
      // doctor exits non-zero when it finds a problem: its text is the result either way
      output.append(await run(program, ["doctor"]).catch((error: Error) => error.message));
    }),

    vscode.window.onDidChangeWindowState((state) => { if (state.focused) void refresh(); }),
    vscode.workspace.onDidGrantWorkspaceTrust(() => mcpChanged.fire()),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (!event.affectsConfiguration("tokwisp")) return;
      void refresh();
      mcpChanged.fire();
    }),
  );

  const servers = () => {
    const program = binary();
    const folder = vscode.workspace.workspaceFolders?.find((item) => item.uri.scheme === "file");
    return program && folder && vscode.workspace.isTrusted && setting("mcp.enabled", true) ? { program, folder } : undefined;
  };
  if (vscode.lm?.registerMcpServerDefinitionProvider)
    context.subscriptions.push(vscode.lm.registerMcpServerDefinitionProvider("tokwisp.mcp", {
      onDidChangeMcpServerDefinitions: mcpChanged.event,
      provideMcpServerDefinitions: () => {
        const found = servers();
        if (!found) return [];
        const server = new vscode.McpStdioServerDefinition("TokWisp", found.program, ["mcp"], {}, context.extension.packageJSON.version);
        server.cwd = found.folder.uri;
        return [server];
      },
    }));

  const timer = setInterval(() => { if (vscode.window.state.focused) void refresh(); }, REFRESH_MS);
  context.subscriptions.push({ dispose: () => clearInterval(timer) });
  void refresh();
}
