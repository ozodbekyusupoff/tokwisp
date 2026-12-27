# Other agents: Cursor, Gemini CLI, OpenCode, VS Code / Copilot

Researched 2026-12-27 from official docs and source. Bracketed keys such as [CUR-HOOKS] are sources; the URLs are listed in section 7.
"UNCONFIRMED" means no primary source was found. Lines starting with "TokWisp:" are our inference or design advice, not vendor facts.
The TokWisp commands in snippets (`tw mcp`, `tw hook <agent> <event>`, `tw run -- ...`) are placeholders for whatever the CLI ends up exposing. Nothing here was run against a live agent.
## 0. Summary matrix

| Agent | Rewrite command before run | Replace output after run | MCP config file, root key | Hook timeout unit |
|---|---|---|---|---|
| Cursor (desktop, "Agents Window") | YES: `preToolUse` -> `updated_input` | MCP tools only: `postToolUse` -> `updated_mcp_tool_output`. Shell/Read/Grep: NO | `.cursor/mcp.json`, `mcpServers` | seconds |
| Grok Build TUI (reads `.cursor/*` too) | Not documented (allow/deny only) | NO (stdout ignored) | `~/.grok/config.toml`, `[mcp_servers.x]` | seconds |
| Gemini CLI 0.74.1 | YES: `BeforeTool` -> `hookSpecificOutput.tool_input` | Only via `decision:"deny"` + `reason` (marked as error) | `.gemini/settings.json`, `mcpServers` | **milliseconds** |
| OpenCode V2 (2.6.7, current) | YES: `ctx.tool.hook("execute.before")` mutate `event.input` | YES: `execute.after`, set `event.result` | `opencode.json(c)`, `mcp.servers` | n/a (in process) |
| OpenCode V1 (1.19.6, old npm name) | YES: `tool.execute.before` mutate `output.args` | YES: `tool.execute.after` mutate `output.output` | `opencode.json(c)`, `mcp` | n/a |
| VS Code, Copilot harness (= Copilot CLI) | YES: `preToolUse` -> `modifiedArgs` | YES: `postToolUse` -> `modifiedResult` | `.mcp.json` or `~/.copilot/mcp-config.json`, `mcpServers` | seconds (`timeoutSec`) |
| VS Code, Local harness (deprecated) | YES: `PreToolUse` -> `hookSpecificOutput.updatedInput` | NO (context or block only) | `.vscode/mcp.json`, **`servers`** | seconds (`timeout`) |

TokWisp: command rewriting is the one mechanism common to all of them except the Grok TUI. Build `rewrite(command) -> command` once, with one thin JSON adapter per agent.
## 1. Cursor
### 1.1 The docs have moved (important)
- `https://cursor.com/docs/hooks.md` now redirects to `https://docs.grok.com/build/agents-window/hooks.md` (checked with curl 2026-12-27). The docs call the product "Grok Build", but file paths, env vars and deeplinks are still `.cursor`, `CURSOR_*` and `cursor://`. [CUR-HOOKS]
- There are two surfaces: the **Agents Window** (desktop) and the **Terminal UI** (`grok`). "A hook written for one surface does not run on the other as-is", although the TUI also reads `.cursor/hooks.json`, including camelCase event names. [CUR-HOOKS] [GROK-HOOKS] The docs call `cursor-agent` the "legacy CLI". [CUR-PLUGINS]
- TokWisp: keep "Cursor" as the user-facing name and mention "Grok Build" in the README.
### 1.2 Rules (`.mdc`)
- Location: `.cursor/rules/**/*.mdc`, subfolders allowed. Plain `.md` there is ignored by the Agents Window but read by the TUI. The TUI does not read `.mdc` files in subfolders. [CUR-RULES]
- Frontmatter has three fields: `description` (string), `globs` (comma-separated string; the plugin reference says string or array), `alwaysApply` (bool). [CUR-RULES] [CUR-PLUGREF]
- `alwaysApply: true` -> always included. `false` + `globs` -> attached when a file matches. `false` + `description` -> the agent decides. `false` alone -> only when @-mentioned. [CUR-RULES]
- `AGENTS.md` is supported as the plain-markdown alternative. Keep rules under 500 lines. [CUR-RULES]

`.cursor/rules/tokwisp.mdc`
```text
---
description: Use TokWisp for noisy commands and large files
alwaysApply: true
---
Prefer the tokwisp MCP tools for large files and long logs.
```
TokWisp: an always-on rule costs tokens on every turn, so keep it to 2-3 lines.
### 1.3 MCP (`mcp.json`)
- Project: `.cursor/mcp.json`. Global: `~/.cursor/mcp.json`. Hosted Cloud Agents do not read the global file. [CUR-MCP]
- stdio fields: `type` ("stdio"; the table marks it required, but the page's own examples omit it), `command` (required), `args`, `env`, `envFile`. [CUR-MCP]
- Interpolation works in `command`, `args`, `env`, `url`, `headers`: `${env:NAME}`, `${userHome}`, `${workspaceFolder}`, `${workspaceFolderBasename}`, `${pathSeparator}`, `${/}`. [CUR-MCP]
```json
{
  "mcpServers": {
    "tokwisp": { "type": "stdio", "command": "tw", "args": ["mcp"], "env": {} }
  }
}
```
- One-click link: `cursor://anysphere.cursor-deeplink/mcp/install?name=tokwisp&config=<urlencode(base64(JSON.stringify(config)))>`. In the docs' working link, `config` decodes to the inner object (`{"command":...,"args":[...]}`), without the server name. [CUR-LINK]
- From an extension: `vscode.cursor.mcp.registerServer({ name, server: { command, args, env } })` and `unregisterServer(name)`. In the type definition `args` and `env` are not optional. [CUR-EXT]
### 1.4 Hooks (`hooks.json`)
Locations, highest priority first: enterprise (macOS `/Library/Application Support/Cursor/hooks.json`, Linux `/etc/cursor/hooks.json`, Windows `C:\ProgramData\Cursor\hooks.json`), team, project `.cursor/hooks.json`, user `~/.cursor/hooks.json`, then plugins. All matching hooks run and are merged: deny > ask > allow; for other fields the last response wins. [CUR-HOOKS]

Working directory: project hooks run in the project root, user hooks in `~/.cursor/`, plugin hooks in the plugin directory (`CURSOR_PLUGIN_ROOT`). [CUR-HOOKS]

Events [CUR-HOOKS]:
- Agent: `sessionStart`, `sessionEnd`, `preToolUse`, `postToolUse`, `postToolUseFailure`, `subagentStart`, `subagentStop`, `beforeShellExecution`, `afterShellExecution`, `beforeMCPExecution`, `afterMCPExecution`, `beforeReadFile`, `afterFileEdit`, `beforeSubmitPrompt`, `preCompact`, `stop`, `afterAgentResponse`, `afterAgentThought`
- Tab: `beforeTabFileRead`, `afterTabFileEdit`
- App: `workspaceOpen` (may return `{"pluginPaths": ["<abs>"]}`)

Entry options: `command` (required), `type` ("command" default, or "prompt"), `timeout` (seconds), `matcher` (regex), `failClosed` (default false), `loop_limit` (stop hooks, default 5). Top level needs `"version": 1`. [CUR-HOOKS]

What each event can change [CUR-HOOKS]:

| Event | Useful output fields | Rewrite? |
|---|---|---|
| `preToolUse` | `permission` (`allow`/`deny`; `ask` accepted but not enforced), `user_message`, `agent_message`, `updated_input` | **input: yes** |
| `beforeShellExecution`, `beforeMCPExecution` | `permission` (`allow`/`deny`/`ask`), `user_message`, `agent_message` | no |
| `postToolUse` | `updated_mcp_tool_output` (**MCP only**), `additional_context` | MCP output only |
| `afterShellExecution`, `afterMCPExecution` | none documented | no |
| `beforeReadFile` | `permission`, `user_message` | no (cannot replace content) |
| `sessionStart` | `env`, `additional_context` | adds context; fire-and-forget |
| `preCompact` | `user_message` | observe only |

Every input also has: `conversation_id`, `generation_id`, `model`, `hook_event_name`, `cursor_version`, `workspace_roots`, `user_email`, `transcript_path`. [CUR-HOOKS]
TokWisp: `user_email` is personal data. Never log or store the raw payload.

`preToolUse` stdin (extra fields) and stdout [CUR-HOOKS]:
```json
{ "tool_name": "Shell", "tool_input": { "command": "npm install", "working_directory": "/project" }, "tool_use_id": "abc123", "cwd": "/project" }
```
```json
{ "permission": "allow", "updated_input": { "command": "tw run -- npm install", "working_directory": "/project" } }
```
- `updated_input` is described as "Modified tool input to use instead". Whether it merges or replaces is UNCONFIRMED. TokWisp: always echo every original field, changed or not.
- `postToolUse.tool_output` is a JSON **string** such as `"{\"exitCode\":0,\"stdout\":\"...\"}"`, not raw text. [CUR-HOOKS]
- `afterShellExecution` input: `command`, `output`, `duration` (ms), `sandbox`. Good for measuring savings without changing anything. [CUR-HOOKS]
- `preCompact` input: `context_usage_percent`, `context_tokens`, `context_window_size`, `message_count`, `messages_to_compact`. [CUR-HOOKS]
- `preToolUse`/`postToolUse` matcher values: `Shell`, `Read`, `Write`, `Grep`, `Delete`, `Task`, `MCP:<tool_name>`. [CUR-HOOKS]

Failure behaviour: exit 0 -> JSON is used; **invalid JSON or a schema mismatch on a permission hook blocks the action**; exit 2 -> deny; other exits, crash, timeout -> action proceeds unless `failClosed`. [CUR-HOOKS]
TokWisp: on any internal error print `{"permission":"allow"}` and exit 0. Never print a partial line.
Whether an explicit `allow` skips the user's normal approval prompt is UNCONFIRMED. Whether `updated_input` works with `permission` omitted is also UNCONFIRMED. Test both before release: a rewriter must not auto-approve commands.

`.cursor/hooks.json`
```json
{
  "version": 1,
  "hooks": {
    "preToolUse": [{ "command": "tw hook cursor pre-tool-use", "matcher": "Shell", "timeout": 5 }],
    "postToolUse": [{ "command": "tw hook cursor post-tool-use", "matcher": "MCP:.*", "timeout": 10 }]
  }
}
```
### 1.5 Cursor also loads Claude Code hooks (double-wrap risk)
- `.claude/settings.local.json`, `.claude/settings.json` and `~/.claude/settings.json` hooks are loaded by default (setting "Include Third-Party Plugins, Skills, and Other Configs"). `PreToolUse` maps to `preToolUse`, and nested `hookSpecificOutput.updatedInput` maps to `updated_input`. [CUR-THIRD]
- TokWisp: a user with TokWisp in both Claude settings and Cursor gets two rewriters. The rewrite MUST be idempotent (leave a command that already starts with `tw`/`tokwisp` alone), and the Claude-format handler must accept a Cursor payload (`tool_name: "Shell"`).
- Whether hooks from an installed Claude Code *plugin* (not settings.json) are also loaded is UNCONFIRMED.
### 1.6 Plugins
- Two formats: Agent Plugins (root `plugin.json`: skills + MCP only) and the native one, `.cursor-plugin/plugin.json` (skills, MCP, rules, agents, commands, hooks, variables). [CUR-PLUGREF]
- Only `name` is required (lowercase kebab-case). Optional: `description`, `version`, `author{name,email}`, `homepage`, `repository`, `license`, `keywords`, `logo`, `rules`, `agents`, `skills`, `commands`, `hooks`, `mcpServers`, `variables`. [CUR-PLUGREF]
- Auto-discovery: `rules/`, `skills/*/SKILL.md`, `agents/`, `commands/`, `hooks/hooks.json`, `mcp.json`. A path in the manifest replaces the default folder. [CUR-PLUGREF]
- `${CURSOR_PLUGIN_ROOT}` and `${CLAUDE_PLUGIN_ROOT}` expand in MCP `command`, `args`, `env`, `cwd`. `${PLUGIN_ROOT}` does not. [CUR-PLUGREF]
- Local install: copy (not symlink out of the folder) to `~/.cursor/plugins/local/tokwisp`, then "Developer: Reload Window". Enterprise admins may have this off. [CUR-PLUGINS]
- Publish: submit the repo at https://cursor.com/marketplace/publish; plugins are reviewed. Multi-plugin repos use `.cursor-plugin/marketplace.json`. [CUR-PLUGREF]
```json
{ "name": "tokwisp", "version": "0.1.0", "description": "Local-first token optimizer", "license": "MIT", "author": { "name": "TokWisp" } }
```
### 1.7 Grok Build TUI
- `grok mcp add tokwisp -- tw mcp` (`--scope project` writes `.grok/config.toml`). It also loads `~/.claude.json`, `.cursor/mcp.json` and project `.mcp.json`. [GROK-MCP]
- Hooks live in `~/.grok/hooks/*.json`; `PreToolUse` output is `{"decision":"deny","reason":"..."}`. For passive events stdout is ignored. No input-rewrite field is documented, so treat rewriting as unsupported. [GROK-HOOKS]
## 2. Gemini CLI

Latest release v0.74.1, 2026-12-17 (npm `@google/gemini-cli` 0.74.1). [GEM-REL] The hook source quoted below is identical on `main` and on tag v0.74.1 (diffed).
### 2.1 MCP
- Files: project `.gemini/settings.json`, user `~/.gemini/settings.json`, system `/etc/gemini-cli/settings.json`. [GEM-HOOKS-IDX]
- Server keys: `command` or `url` (SSE) or `httpUrl` (HTTP); `args`, `env`, `cwd`, `timeout` (ms, tool execution default 600000), `trust` (default false), `includeTools`, `excludeTools`. [GEM-MCP]
- CLI: `gemini mcp add [options] <name> <commandOrUrl> [args...]`; `-s/--scope user|project` (default project), `-t/--transport stdio|sse|http`, `-e KEY=VAL`, `--trust`. Also `gemini mcp list|remove|enable|disable`. [GEM-MCP]
```bash
gemini mcp add -s user tokwisp tw mcp
```
```json
{ "mcpServers": { "tokwisp": { "command": "tw", "args": ["mcp"], "timeout": 30000 } } }
```
- Env vars matching `*TOKEN*`, `*KEY*`, `*SECRET*`, `*AUTH*`, `*PASSWORD*`, `*CREDENTIAL*` are stripped from the inherited MCP environment unless listed in `env`. [GEM-MCP]
  TokWisp: a variable like `TOKWISP_MAX_TOKENS` contains "TOKEN" and would be dropped. Avoid such names (`TOKWISP_BUDGET` is fine; note `TOKWISP` itself does not contain `TOKEN`).
- Tool names appear as `mcp_<server>_<tool>`. TokWisp: use a server name without underscores. [GEM-HOOKS-REF]
### 2.2 Hooks
Events: `SessionStart`, `SessionEnd`, `BeforeAgent`, `AfterAgent`, `BeforeModel`, `AfterModel`, `BeforeToolSelection`, `BeforeTool`, `AfterTool`, `PreCompress`, `Notification`. [GEM-HOOKS-REF]
Schema: `hooks.<Event>[] = { matcher?, sequential?, hooks: [{ type: "command", command, name?, timeout? (ms, default 60000), description? }] }`. Tool matchers are regexes; lifecycle matchers are exact strings. [GEM-HOOKS-REF]
Base stdin: `session_id`, `transcript_path`, `cwd`, `hook_event_name`, `timestamp`. [GEM-HOOKS-REF]

**BeforeTool can rewrite input.** Stdin adds `tool_name`, `tool_input`, `mcp_context?`, `original_request_name?`. Output `hookSpecificOutput.tool_input` "merges with and overrides" the arguments. [GEM-HOOKS-REF]
- Source: `Object.assign(invocation.params, modifiedInput)`, then the tool is rebuilt and revalidated; invalid params return an error result. So returning only `command` is enough. [GEM-TRIGGER]
- After a rewrite the CLI **appends to the model-visible result**: `[System] Tool input parameters (command) were modified by a hook before execution.` It costs roughly 20 tokens per call and cannot be turned off from the hook. [GEM-TRIGGER]
- Shell tool: `run_shell_command`, args `command` (required), `description`, `dir_path`, `is_background`. Runs `bash -c`, or `powershell.exe -NoProfile -Command` on Windows. [GEM-SHELL]
```json
{ "hookSpecificOutput": { "hookEventName": "BeforeTool", "tool_input": { "command": "tw run -- cargo test" } } }
```
(`hookEventName` is not required by the parser, which checks only for `tool_input`. [GEM-TYPES])

**AfterTool has no real "replace output" field.** Stdin adds `tool_response: { llmContent, returnDisplay, error? }`. [GEM-HOOKS-REF] Options:
1. `{"decision":"deny","reason":"<new text>"}` replaces the result, but the source produces `llmContent: "Tool result blocked: <reason>"` plus `error.type = EXECUTION_FAILED`. The model sees a failed tool. [GEM-TRIGGER]
2. `hookSpecificOutput.additionalContext` only **appends**, wrapped in `<hook_context>`, with `<` and `>` escaped. [GEM-TRIGGER] [GEM-TYPES]
3. `hookSpecificOutput.tailToolCallRequest: { name, args }` runs another tool whose result replaces the original. [GEM-HOOKS-REF]

TokWisp: use BeforeTool. Do not use deny for compression: it tells the model a good command failed. Option 3 could give a clean replacement through a TokWisp MCP tool, but that is untested.

`BeforeModel` can override `hookSpecificOutput.llm_request`, and `BeforeToolSelection` can narrow tools with `toolConfig.allowedFunctionNames`. [GEM-HOOKS-REF] Non-text parts are filtered out of `messages` for hooks. [GEM-HOOKS-REF] TokWisp: too risky for v0.1.

Exit codes: 0 parse JSON; 2 block (stderr is the reason); other -> warning, original parameters are used. Non-JSON stdout -> allowed, and the whole text is shown as `systemMessage`. [GEM-HOOKS-IDX]
Env for hooks: `GEMINI_PROJECT_DIR`, `GEMINI_SESSION_ID`, `GEMINI_CWD`, `GEMINI_PLANS_DIR`, `CLAUDE_PROJECT_DIR`. The environment is sanitized. [GEM-HOOKS-IDX]
Switches: `hooksConfig.enabled` (default true), `hooksConfig.disabled` (names), `hooksConfig.notifications`. [GEM-CONF]
Built-in truncation: `tools.truncateToolOutputThreshold`, default 40000 characters. [GEM-CONF]
Whether BeforeTool runs before or after the user confirmation prompt is UNCONFIRMED.

`.gemini/settings.json`
```json
{
  "hooks": {
    "BeforeTool": [
      { "matcher": "run_shell_command",
        "hooks": [{ "name": "tokwisp-rewrite", "type": "command", "command": "tw hook gemini before-tool", "timeout": 5000 }] }
    ]
  }
}
```
Matcher anchoring for tool regexes is UNCONFIRMED. The handler must check `tool_name` itself.
### 2.3 Extension
- Installed at `~/.gemini/extensions/<name>/`, with `gemini-extension.json` in its root. [GEM-EXT]
- Manifest keys: `name` (lowercase, dashes, should match the directory), `version`, `description`, `mcpServers` (every option except `trust`), `contextFileName` (default `GEMINI.md` if present), `excludeTools`, `settings[] {name, description, envVar, sensitive}`, `themes`, `plan.directory`, `migratedTo`. [GEM-EXT]
- **Hooks are not in the manifest.** They go in `hooks/hooks.json`, and the file must have a top-level `"hooks"` object or it is ignored with a debug warning. [GEM-EXT] [GEM-EXTMGR]
- Other folders: `commands/*.toml`, `skills/<n>/SKILL.md`, `agents/*.md`, `policies/*.toml` (extension `allow` rules are ignored). [GEM-EXT]
- Variables in both files: `${extensionPath}`, `${workspacePath}`, `${/}`. [GEM-EXT]
- Extensions do not inherit the full shell environment. Only safe variables (`HOME`, `PATH`, `TMPDIR`...) and declared `settings` are passed. [GEM-EXT]

`gemini-extension.json`
```json
{
  "name": "tokwisp",
  "version": "0.1.0",
  "description": "Local-first token optimizer",
  "mcpServers": { "tokwisp": { "command": "tw", "args": ["mcp"] } },
  "contextFileName": "GEMINI.md"
}
```
`hooks/hooks.json`: exactly the `{ "hooks": { "BeforeTool": [...] } }` object from 2.2.
```bash
gemini extensions install https://github.com/<owner>/<repo> [--ref <ref>] [--auto-update] [--consent]
gemini extensions link ./plugins/gemini     # development symlink
gemini extensions update tokwisp            # list / disable / uninstall also exist
```
- `install` takes a GitHub URL or local path; no subdirectory option is documented. For the gallery the manifest must be at the absolute root of the repo or release archive, and the repo needs the topic `gemini-cli-extension`. [GEM-EXT] [GEM-EXTREL]
- Release assets can be per platform: `{platform}.{arch}.{name}.tar.gz`, platform `darwin|linux|win32`, arch `x64|arm64`. So the Rust binary can ship inside the extension and be called as `${extensionPath}/tw`. [GEM-EXTREL]
- Updates that change hooks, MCP entries or any other file ask for consent again. [GEM-EXT]
## 3. OpenCode
### 3.1 Two major versions are in use
- The repo moved from `sst/opencode` to `anomalyco/opencode`. Latest GitHub release: v2.6.7 (2026-12-22). [OC-REL]
- **V2**: packages `@opencode/cli` and `@opencode/plugin`, both 2.6.7. The official install script's update endpoint returns `@opencode/cli` 2.6.7. [OC-NPM2] [OC-LATEST]
- **V1**: npm `opencode-ai` and `@opencode-ai/plugin`, latest 1.19.6 (2026-11-17). [OC-NPM1]
- V1 plugins do NOT run in V2. V1 *config* still loads in V2 (normalized in memory). [OC2-MIG-PLUG] [OC2-MIG]
- One package can serve both: default-export an object with V2 `id` + `setup(ctx)` and V1 `server()`. V1 needs >= 1.18.29 for this. [OC2-MIG-PLUG]
### 3.2 MCP
Config files: global `~/.config/opencode/opencode.json(c)`; project `opencode.json(c)` or `.opencode/opencode.json(c)`. `.opencode` files override direct ones. [OC2-CONF]

V2 (native): servers under `mcp.servers`; `disabled`, not `enabled`. [OC2-MCP]
```jsonc
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "servers": {
      "tokwisp": { "type": "local", "command": ["tw", "mcp"], "environment": {}, "codemode": false }
    }
  }
}
```
V1 (also accepted by V2): servers directly under `mcp`. [OC1-MCP] [OC2-MIG]
```jsonc
{ "$schema": "https://opencode.ai/config.json",
  "mcp": { "tokwisp": { "type": "local", "command": ["tw", "mcp"], "enabled": true } } }
```
- `command` is one **array** (executable + args), and the env key is **`environment`**. [OC2-MCP]
- V2 local fields: `type`, `command`, `cwd`, `environment`, `disabled`, `codemode` (default **true**: tools are reached through Code Mode, not directly), `timeout`, `protocol` (`auto`|`legacy`|`2026-07-28`), `pool`. [OC2-MCP]
- V1 local fields: `type`, `command`, `cwd`, `environment`, `enabled`, `timeout` (ms, default 5000, for fetching tools). [OC1-MCP]
- V2 `timeout` is an object `{ "catalog": ms, "execution": ms }`. [OC2-MIG]
- Substitution: `{env:NAME}`. `$NAME` is not expanded. [OC2-MCP]
- CLI (V2): `opencode mcp add tokwisp --global -- tw mcp`; `opencode mcp list`. (The docs show `--global` with `--url` and `--` with a local command; the combination is UNCONFIRMED.) [OC2-MCP]

TokWisp: the installer should write the V1 shape when the file already uses it or when V1 is detected, because V1 cannot read V2-only shapes and both versions share the same path. V2 reads both.
### 3.3 Plugin locations
- Auto-loaded: `.opencode/plugins/` and `~/.config/opencode/plugins/`; direct `.ts`/`.js` files, and in V2 also package directories. [OC2-PLUG] [OC1-PLUG]
- V2 config key: **`plugins`** (npm spec, directory path, or `{ package, options }`). A configured path to a single file is skipped. [OC2-PLUG]
- V1 config key: **`plugin`** (npm names, or `[name, options]`). [OC1-PLUG] [OC1-TYPES]
- V2 CLI: `opencode plugin add <npm-spec | github:owner/repo>`; also `list|check|update|remove`. [OC2-PLUG]
### 3.4 V1 hook signatures (exact, tag v1.19.6) [OC1-TYPES]
```ts
"tool.execute.before"?: (input: { tool: string; sessionID: string; callID: string }, output: { args: any }) => Promise<void>
"tool.execute.after"?: (input: { tool: string; sessionID: string; callID: string; args: any },
                        output: { title: string; output: string; metadata: any }) => Promise<void>
"shell.env"?: (input: { cwd: string; sessionID?: string; callID?: string }, output: { env: Record<string, string> }) => Promise<void>
```
- Mutate in place; the return value is unused. Shell tool name is `bash`, arg `command`. Throwing in `before` blocks the call. [OC1-PLUG]
- **Mutate `output.args.command`; do not assign a new `output.args`.** The caller passes `{ args }` and then runs the tool with its own `args` variable, so a replaced object is lost. [OC1-CALL]
- Built-in tools: mutating `output.output` changes what the model gets. [OC1-CALL]
- **MCP tools: `output` is the raw MCP result**, so `output.output` is undefined. Edit `output.content[i].text`. Truncation runs after the hook here. [OC1-CALL]
- Built-in tools are already truncated before `after` fires (`metadata.truncated`, `metadata.outputPath`). [OC1-TOOL]
  TokWisp: compressing only in `after` therefore works on cut text; `before` wrapping sees everything.
### 3.5 V2 hook API (exact) [OC2-TOOL]
```ts
"execute.before": { tool: string; readonly info?; readonly codemode: boolean; readonly sessionID; readonly agent; readonly messageID; readonly id; input: unknown }
"execute.after":  { readonly tool; readonly info?; readonly codemode; readonly sessionID; readonly agent; readonly messageID; readonly id; readonly input: unknown }
                  & ({ readonly status: "completed"; result: Tool.Result } | { readonly status: "error"; error: Tool.Error })
// Tool.Result = { output?: unknown; content?: string | Array<{type:"text",text} | {type:"file",uri,mime,name?}>; metadata?: Record<string, any> }
```
- Fields of `Tool.Result` are readonly: assign a new `event.result`. [OC2-SCHEMA]
- The shell tool is **`shell`** (V1: `bash`), input `{ command, workdir?, timeout?, background? }`. [OC2-SHELL]
- `content` is what a direct call shows the model; when `content` is missing it is derived from `output`. Code Mode consumers use `output`. (The first half is read from `normalizeContent(result.content, result.output)`; the Code Mode half is our reading of the source, UNCONFIRMED.) [OC2-CORE]
- Alternative for commands only: `ctx.shell.hook("create.before", e => { e.command = ... })`, event `{ command, cwd, timeout, shell, env }`. [OC2-SERVER]
- Plugins can add the MCP server themselves: `await ctx.mcp.transform(e => e.set("tokwisp", { type: "local", command: ["tw", "mcp"] }))`. [OC2-SERVER]
- Hooks run in plugin order and later hooks see earlier changes. [OC2-SERVER]

Dual V1/V2 plugin, `index.ts` in a package directory. A plain object with `id` + `setup` matches what `Plugin.define` returns (it is an identity function [OC2-PLUGIN-TS]), so no dependency is needed; loading without the SDK import is untested.
```ts
import { execFile } from "node:child_process"

// Resolves to the original command on any failure: the hook must never break a call.
const rewrite = (command: string) =>
  new Promise<string>((resolve) =>
    execFile("tw", ["hook", "rewrite", "--", command], { timeout: 3000 }, (error, stdout) =>
      resolve(error || !stdout.trim() ? command : stdout.trimEnd())))

export default {
  id: "tokwisp",
  async setup(ctx: any) {                                   // V2
    await ctx.tool.hook("execute.before", async (event: any) => {
      if (event.tool !== "shell" || typeof event.input?.command !== "string") return
      event.input = { ...event.input, command: await rewrite(event.input.command) }
    })
  },
  async server() {                                          // V1 >= 1.18.29
    return {
      "tool.execute.before": async (input: any, output: any) => {
        if (input.tool !== "bash" || typeof output.args?.command !== "string") return
        output.args.command = await rewrite(output.args.command)
      },
    }
  },
}
```
Permission rules match the command (`"shell"`, `"git push *"`). Whether the check runs on the rewritten command in V2 is UNCONFIRMED. If it does, `tw run -- git push` escapes a `git push *` rule. TokWisp: never wrap anything outside a fixed list of read-only or build/test commands.
### 3.6 Instructions
`AGENTS.md` (project tree) and `~/.config/opencode/AGENTS.md` (global), with a `CLAUDE.md` fallback. [OC2-INSTR]
Built-in output limit: `tool_output: { max_lines: 2000, max_bytes: 51200 }`. [OC2-CONF]
## 4. VS Code and Copilot

Latest stable 1.151.1 (update API); 1.150.0 is installed on this Mac. [VS-UPD]
### 4.1 Do Copilot agent hooks exist? Yes
- The **Copilot** harness is shared by VS Code, Copilot CLI and the Copilot app, and uses the Copilot hooks format. The older **Local** harness is deprecated and has its own format. **Claude** and **Codex** session targets use their own tools' hooks. [VS-HOOKS] [VS-LOCAL]
- Files: repo `.github/hooks/*.json`; user `~/.copilot/hooks/*.json` (or `$COPILOT_HOME/hooks/`); inline `hooks` in `.github/copilot/settings.json`, `settings.local.json` or `~/.copilot/settings.json`; plugins. The repo's `.claude/settings.json` and `.claude/settings.local.json` are also read (same double-wrap risk as Cursor). [GH-HOOKS]
- Repo hooks need a trusted folder. `chat.useHooks` = false turns off repo hooks but not user or plugin hooks. [VS-HOOKS]
- Events: `sessionStart`, `sessionEnd`, `userPromptSubmitted`, `userPromptTransformed`, `preToolUse`, `postToolUse`, `postToolUseFailure`, `agentStop`, `subagentStart`, `subagentStop`, `errorOccurred`, `preCompact`, `permissionRequest`, `notification`. [GH-HOOKS]
- Event-name case selects the payload: camelCase -> `toolName`, `toolArgs`, `toolResult`; PascalCase -> `tool_name`, `tool_input`, `tool_result`, with Claude tool names. [GH-HOOKS]
- Entry: `type`, one of `command` | `bash` | `powershell` (or `exec` + `args`, CLI only), `cwd`, `env`, `timeoutSec` (default 30), `matcher` (anchored `^(?:...)$`). [GH-HOOKS]

`preToolUse` stdin, then stdout [GH-HOOKS] [GH-USEHOOKS]:
```json
{ "sessionId": "...", "timestamp": 1704614400000, "cwd": "/tmp", "toolName": "bash", "toolArgs": { "command": "ls" } }
```
```json
{ "modifiedArgs": { "command": "tw run -- ls" } }
```
- Outputs: `permissionDecision` (`allow`|`deny`|`ask`), `permissionDecisionReason`, `modifiedArgs` ("Substitute tool arguments to use instead of the originals"). Echo all original args. Empty decision = default permission flow. [GH-HOOKS]
- **Command `preToolUse` is fail-closed**: any non-zero exit or crash denies the tool call; a timeout does not. TokWisp: catch panics, always exit 0 and print `{}` on error. [GH-HOOKS]

`postToolUse` stdin has `toolResult: { resultType: "success", textResultForLlm }`. Output [GH-HOOKS]:
```json
{ "modifiedResult": { "resultType": "success", "textResultForLlm": "<compressed>" } }
```
- `modifiedResult` is honored for command hooks from config files, explicitly. [GH-HOOKS] It fires on success only; failures go to `postToolUseFailure`, which can only add context. [GH-HOOKS]
- Tool names: `bash`, `powershell`, `view`, `grep`, `glob`, `edit`, `create`, `web_fetch`, `task`, `ask_user`, `run_program`. Name format for MCP tools in `matcher` is UNCONFIRMED. [GH-HOOKS]

`.github/hooks/tokwisp.json` or `~/.copilot/hooks/tokwisp.json`
```json
{
  "version": 1,
  "hooks": {
    "preToolUse": [{ "type": "command", "matcher": "bash|powershell", "command": "tw hook copilot pre-tool-use", "timeoutSec": 5 }],
    "postToolUse": [{ "type": "command", "matcher": "view|grep|web_fetch", "command": "tw hook copilot post-tool-use", "timeoutSec": 10 }]
  }
}
```
TokWisp: do not commit this file to a repo by default. For a teammate without `tw`, the missing command exits non-zero and every matching tool call is denied. Prefer the user folder.

Legacy Local harness: event `PreToolUse`, stdin `tool_name`, `tool_input`, `tool_use_id`; stdout `{"hookSpecificOutput":{"hookEventName":"PreToolUse","updatedInput":{...}}}`; **matcher values are ignored**; `PostToolUse` cannot replace output. [VS-LOCAL] TokWisp: do not target it.
### 4.2 MCP config
Current, for the Copilot harness: `.mcp.json` at the workspace root, or `~/.copilot/mcp-config.json` (`$COPILOT_HOME/mcp-config.json`). Root key `mcpServers`; env references `${NAME}` or `${NAME:-default}`. [VS-MCPREF]
```json
{ "mcpServers": { "tokwisp": { "type": "stdio", "command": "tw", "args": ["mcp"], "tools": ["*"] } } }
```
`copilot mcp add tokwisp -- tw mcp` writes the user file. [GH-MCP]

Editor-managed `.vscode/mcp.json` (or profile `mcp.json`), now labelled for the deprecated Local harness: root key **`servers`**, plus `inputs[]` and `sandbox{}`. Fields: `type`, `command`, `args`, `cwd`, `env`, `envFile`, `dev`, `sandboxEnabled`, `sandbox`. Eligible entries are forwarded to Copilot sessions; entries needing `${input:...}` or `${command:...}` are not. [VS-MCPREF]
```json
{ "servers": { "tokwisp": { "type": "stdio", "command": "tw", "args": ["mcp"] } } }
```
```bash
code --add-mcp '{"name":"tokwisp","type":"stdio","command":"tw","args":["mcp"]}'
```
Install link: `vscode:mcp/install?${encodeURIComponent(JSON.stringify({name,command,args}))}`. [VS-APIMCP]
A workspace `.mcp.json` is also read by Grok TUI ([GROK-MCP]), so one file covers several agents.
### 4.3 Agent plugin (alternative to loose files)
Root `plugin.json` with `"$schema": "https://agent-plugins.org/schemas/1.0.0/plugin.schema.json"` and `name`; `skills/`; `mcp.json`; Copilot hooks in `com.github.copilot/hooks/hooks.json`. Claude-format plugins (`.claude-plugin/plugin.json`, `hooks/hooks.json`, `.mcp.json`) are also detected. Root token: `${PLUGIN_ROOT}` (Agent Plugins, Copilot) or `${CLAUDE_PLUGIN_ROOT}` (Claude). [VS-PLUGREF]
TokWisp: this format is also accepted by Cursor (skills + MCP only), so one Agent Plugin covers both. But Cursor does not expand `${PLUGIN_ROOT}`, so call `tw` from PATH.
### 4.4 Extension manifest, status bar, MCP provider
Required manifest fields: `name` (lowercase, no spaces), `version`, `publisher`, `engines.vscode` (not `*`). `icon` must be PNG-like (no SVG), at least 128x128. [VS-MANIFEST] [VS-PUB]
```json
{
  "name": "tokwisp", "displayName": "TokWisp", "description": "Local-first token savings for AI coding agents",
  "version": "0.1.0", "publisher": "<publisher-id>", "license": "MIT",
  "engines": { "vscode": "^1.101.0" },
  "categories": ["Machine Learning", "Other"],
  "main": "./out/extension.js",
  "activationEvents": ["onStartupFinished"],
  "contributes": {
    "commands": [{ "command": "tokwisp.showStats", "title": "TokWisp: Show Savings" }],
    "mcpServerDefinitionProviders": [{ "id": "tokwisp.mcp", "label": "TokWisp" }]
  },
  "scripts": { "vscode:prepublish": "tsc -p ./", "package": "vsce package" }
}
```
`^1.101.0` is the oldest version whose published typings were checked to contain `registerMcpServerDefinitionProvider` (see section 6).
```ts
import * as vscode from "vscode"

export function activate(context: vscode.ExtensionContext) {
  const item = vscode.window.createStatusBarItem("tokwisp.savings", vscode.StatusBarAlignment.Right, 100)
  item.name = "TokWisp"
  item.text = "$(zap) TokWisp"
  item.tooltip = "Tokens saved in this workspace"
  item.command = "tokwisp.showStats"
  item.show()

  context.subscriptions.push(
    item,
    vscode.commands.registerCommand("tokwisp.showStats", () => { /* execFile("tw", ["stats", "--json"]) */ }),
    vscode.lm.registerMcpServerDefinitionProvider("tokwisp.mcp", {
      provideMcpServerDefinitions: () => [new vscode.McpStdioServerDefinition("TokWisp", "tw", ["mcp"], {}, "0.1.0")],
    }),
  )
}
```
- `createStatusBarItem(id, alignment?, priority?)`; higher priority = further left. `backgroundColor` supports only `statusBarItem.errorBackground` and `statusBarItem.warningBackground`. [VS-DTS]
- `new McpStdioServerDefinition(label, command, args?, env?, version?)`, plus settable `cwd?: Uri`. Not run in a shell. `provideMcpServerDefinitions` is called eagerly, so it must not prompt. The provider id must match the manifest. [VS-DTS]
- Eligible extension definitions are forwarded to Copilot sessions; they do not exist in standalone Copilot CLI. [VS-APIMCP]
- In Cursor use `vscode.cursor?.mcp?.registerServer(...)` instead (1.3); whether Cursor supports the VS Code provider API is UNCONFIRMED.
- TokWisp: `tw` may not be on PATH for a GUI-launched editor on macOS. Add a `tokwisp.path` setting.
### 4.5 Packaging
```bash
npx @vscode/vsce package                         # tokwisp-0.1.0.vsix
npx @vscode/vsce package --target darwin-arm64   # only if a native binary is bundled
code --install-extension tokwisp-0.1.0.vsix
npx @vscode/vsce publish --oidc                  # GitHub Actions, permissions: id-token: write
```
- `@vscode/vsce` 4.1.1 needs Node >= 22. Exclude files with `.vscodeignore`. [VSCE] [VS-PUB]
- Azure DevOps **global PATs are retired on 2027-01-27**; use Trusted Publishing (`--oidc`, vsce >= 4.0.0). Do not build a PAT-based release flow. [VS-PUB]
- README images must be https, and no SVG except from trusted badge providers. [VS-PUB]
## 5. Decisions for TokWisp

1. Core = one pure function `rewrite(command) -> Option<command>`: idempotent, fixed allowlist, never wraps destructive or interactive commands.
2. `tw hook <agent> <event>` adapters differ only in field names: Cursor `updated_input`, Gemini `hookSpecificOutput.tool_input`, Copilot `modifiedArgs`, Local `hookSpecificOutput.updatedInput`.
3. Fail open everywhere: exit 0 + neutral JSON (`{"permission":"allow"}` Cursor, `{}` Gemini and Copilot). Cursor blocks on bad JSON; Copilot blocks on a non-zero exit.
4. Never return an explicit allow where silence works (Copilot, Gemini), so the user's approval flow is untouched. Cursor needs the test in 1.4 first.
5. Output replacement: enable for Copilot (`modifiedResult`), OpenCode (both versions) and Cursor MCP tools. Not for Gemini, nor for Cursor Shell/Read; there, offer MCP tools instead.
6. Timeouts: Cursor and Copilot in seconds, Gemini in milliseconds. Keep them as separate constants.
7. MCP writer needs four shapes: `mcpServers` (Cursor, Gemini, Copilot), `servers` (`.vscode/mcp.json`), `mcp.<name>` (OpenCode V1, readable by V2), `mcp.servers.<name>` (V2 only). OpenCode files may be JSONC: preserve comments.
8. Prefer user-level install. Repo-level hooks only with an explicit flag, because of teammates without `tw`.
9. Order of work: Copilot/VS Code (full support), OpenCode, Gemini, Cursor (partial), Grok TUI (MCP only).
## 6. Limits of this research
- No agent was run. Gemini CLI, OpenCode, Cursor and Copilot CLI are not on this Mac's PATH; VS Code is installed but was not launched.
- Cursor and Copilot behaviour is from docs only; their source was not read. Gemini and OpenCode claims marked with a source link were read in code.
- `vscode.d.ts` was read from `main`; the 1.101.0 check is on the npm `@types/vscode` package. [VS-TYPES]
- Test before release: Cursor `updated_input` merge vs replace and approval effect; Gemini prompt order; OpenCode V2 permission check on the rewritten command; Copilot MCP matcher names.
## 7. Sources (all returned HTTP 200 on 2026-12-27)
**Cursor / Grok Build**
- [CUR-HOOKS] https://docs.grok.com/build/agents-window/hooks.md ; [CUR-RULES] https://docs.grok.com/build/agents-window/rules.md ; [CUR-MCP] https://docs.grok.com/build/agents-window/mcp.md ; [CUR-LINK] https://docs.grok.com/build/agents-window/mcp/install-links.md ; [CUR-EXT] https://docs.grok.com/build/agents-window/extension-api.md ; [CUR-THIRD] https://docs.grok.com/build/agents-window/reference/third-party-hooks.md
- [CUR-PLUGINS] https://docs.grok.com/build/agents-window/plugins.md ; [CUR-PLUGREF] https://docs.grok.com/build/agents-window/reference/plugins.md ; [GROK-HOOKS] https://docs.grok.com/build/features/hooks.md ; [GROK-MCP] https://docs.grok.com/build/features/mcp-servers.md
**Gemini CLI**
- [GEM-REL] https://github.com/google-gemini/gemini-cli/releases/tag/v0.74.1 ; [GEM-HOOKS-REF] https://github.com/google-gemini/gemini-cli/blob/main/docs/hooks/reference.md ; [GEM-HOOKS-IDX] https://github.com/google-gemini/gemini-cli/blob/main/docs/hooks/index.md ; [GEM-TRIGGER] https://github.com/google-gemini/gemini-cli/blob/v0.74.1/packages/core/src/core/coreToolHookTriggers.ts ; [GEM-TYPES] https://github.com/google-gemini/gemini-cli/blob/v0.74.1/packages/core/src/hooks/types.ts ; [GEM-EXTMGR] https://github.com/google-gemini/gemini-cli/blob/main/packages/cli/src/config/extension-manager.ts
- [GEM-MCP] https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md ; [GEM-SHELL] https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/shell.md ; [GEM-CONF] https://github.com/google-gemini/gemini-cli/blob/main/docs/reference/configuration.md ; [GEM-EXT] https://github.com/google-gemini/gemini-cli/blob/main/docs/extensions/reference.md ; [GEM-EXTREL] https://github.com/google-gemini/gemini-cli/blob/main/docs/extensions/releasing.md
**OpenCode**
- [OC-REL] https://github.com/anomalyco/opencode/releases/tag/v2.6.7 ; [OC-LATEST] https://opencode.ai/update/api/latest/cli/npm ; [OC-NPM2] https://registry.npmjs.org/@opencode/plugin ; [OC-NPM1] https://registry.npmjs.org/opencode-ai ; [OC2-MCP] https://opencode.ai/docs/mcp-servers.md ; [OC2-CONF] https://opencode.ai/docs/config.md
- [OC2-PLUG] https://opencode.ai/docs/plugins.md ; [OC2-MIG] https://github.com/anomalyco/opencode/blob/dev/services/site/src/docs/content/migrate-v1.mdx ; [OC2-MIG-PLUG] https://github.com/anomalyco/opencode/blob/dev/services/site/src/docs/content/build/plugins/migrate-v1.mdx ; [OC2-SERVER] https://github.com/anomalyco/opencode/blob/dev/services/site/src/docs/content/build/plugins/server.mdx ; [OC2-INSTR] https://github.com/anomalyco/opencode/blob/dev/services/site/src/docs/content/instructions.mdx ; [OC2-TOOL] https://github.com/anomalyco/opencode/blob/dev/packages/plugin/src/promise/tool.ts
- [OC2-PLUGIN-TS] https://github.com/anomalyco/opencode/blob/dev/packages/plugin/src/promise/plugin.ts ; [OC2-SCHEMA] https://github.com/anomalyco/opencode/blob/dev/packages/schema/src/tool.ts ; [OC2-CORE] https://github.com/anomalyco/opencode/blob/dev/packages/core/src/tool.ts ; [OC2-SHELL] https://github.com/anomalyco/opencode/blob/dev/packages/core/src/tool/plugin/shell.ts ; [OC1-TYPES] https://github.com/anomalyco/opencode/blob/v1.19.6/packages/plugin/src/index.ts ; [OC1-PLUG] https://github.com/anomalyco/opencode/blob/v1.19.6/packages/web/src/content/docs/plugins.mdx
- [OC1-MCP] https://github.com/anomalyco/opencode/blob/v1.19.6/packages/web/src/content/docs/mcp-servers.mdx ; [OC1-CALL] https://github.com/anomalyco/opencode/blob/v1.19.6/packages/opencode/src/session/tools.ts ; [OC1-TOOL] https://github.com/anomalyco/opencode/blob/v1.19.6/packages/opencode/src/tool/tool.ts
**VS Code / Copilot**
- [VS-UPD] https://update.code.visualstudio.com/api/releases/stable ; [VS-HOOKS] https://code.visualstudio.com/docs/agent-customization/hooks ; [VS-LOCAL] https://github.com/microsoft/vscode-docs/blob/main/docs/agents/reference/hooks-reference.md ; [VS-MCPREF] https://github.com/microsoft/vscode-docs/blob/main/docs/agents/reference/mcp-configuration.md ; [VS-PLUGREF] https://github.com/microsoft/vscode-docs/blob/main/docs/agents/reference/agent-plugin-reference.md ; [VS-APIMCP] https://github.com/microsoft/vscode-docs/blob/main/api/extension-guides/ai/mcp.md
- [VS-MANIFEST] https://github.com/microsoft/vscode-docs/blob/main/api/references/extension-manifest.md ; [VS-PUB] https://github.com/microsoft/vscode-docs/blob/main/api/working-with-extensions/publishing-extension.md ; [VS-DTS] https://github.com/microsoft/vscode/blob/main/src/vscode-dts/vscode.d.ts ; [VS-TYPES] https://unpkg.com/@types/vscode@1.101.0/index.d.ts ; [VSCE] https://github.com/microsoft/vscode-vsce/blob/main/README.md ; [GH-HOOKS] https://docs.github.com/en/copilot/reference/hooks-reference
- [GH-USEHOOKS] https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/use-hooks ; [GH-MCP] https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers
