# Claude Code integration notes for TokWisp

Researched 2026-12-27. Local CLI `claude --version` = 2.1.280; newest changelog entry = 2.1.358 (2026-12-24) [CL]. Source tags such as [H] are links, defined at the end. **LOCAL** = observed read-only on the 2.1.280 install, not documented. **INFERENCE** = my reasoning from cited facts. **UNCONFIRMED** = no source found.

## 1. Decisions this implies

1. **Two levers, both needed.** `PostToolUse.updatedToolOutput` replaces output of *successful* calls (all tools, >= 2.1.121). It cannot touch *failed* calls, and failing tests/builds are where big logs live. Those need a `PreToolUse` rewrite to a wrapper (`tw run ...`) that filters its own output and returns the original exit code.
2. **PreToolUse: return `updatedInput` with no `permissionDecision`.** Never auto-approve. The normal permission flow then judges the rewritten command.
3. **A wrapper prefix breaks users' allow rules** (`Bash(npm test *)` does not match `tw run -- npm test`), and hides the inner command from deny/ask rules. Prefer PostToolUse wherever it works; rewrite only an explicit list of noisy commands; make the rewrite opt-in or document the rule to add. See 2.3.
4. **Hook must fail open**: any error, unknown shape or unknown version -> exit 0 with empty stdout. Clone `tool_response`, change only the text field. Nothing to change -> also empty stdout, never an identical copy (2.4).
5. **Only one rewriting hook per tool.** Several `updatedInput` rewrites are not merged and the winner is undefined. Combine all TokWisp logic for a tool in one `tw hook <event>` handler; detect and report other rewriting plugins in `tw doctor`.
6. **Keep the cached prefix stable.** Rewrite results only before first send. Never change MCP tool list, instructions or descriptions during a session; no timestamps or counters in them.
7. **SessionStart context: tiny and deterministic** (hard cap 10,000 chars; aim for a few hundred). Every token there is re-sent every turn.
8. **MCP server: few tools, deferred by default, no `alwaysLoad`**, search keywords at the start of each description, output under 10,000 tokens.
9. **Skills: one or two**, short `description`; use `disable-model-invocation: true` for user-only commands (zero listing cost).
10. **A plugin cannot install a status line.** `tw` must offer an explicit, reversible `tw statusline install` that edits user settings with consent (and wraps an existing one), or print the snippet.
11. **Usage meter**: read transcripts defensively, dedupe by `message.id`, include `subagents/*.jsonl`. For benchmarks use the result message's `modelUsage`/`total_cost_usd`, not transcripts.
12. **Benchmarks: not `--bare`** (it skips hooks). Use `--setting-sources project --strict-mcp-config --plugin-dir`, baseline arm without the plugin. See section 9.
13. **Plugin floor**: `updatedToolOutput` needs 2.1.121. Check version at runtime in `tw`; do not put `engines` in the marketplace entry (versions 2.0.15-2.1.75 reject the whole file; in `plugin.json` they reject the plugin [PM]).

## 2. Hooks

### 2.1 Configuration

Locations: `~/.claude/settings.json`, `.claude/settings.json`, `.claude/settings.local.json`, managed settings, plugin `hooks/hooks.json`, skill/agent frontmatter; all merge [H].

```json
{ "hooks": { "PostToolUse": [ {
  "matcher": "Bash|Read",
  "hooks": [ { "type": "command",
    "command": "${CLAUDE_PLUGIN_ROOT}/bin/tw", "args": ["hook", "post-tool-use"],
    "timeout": 10, "statusMessage": "tokwisp" } ] } ] } }
```

- Handler types: `command`, `http`, `mcp_tool`, `prompt`, `agent` (experimental). Command fields: `command`, `args`, `if`, `timeout` (seconds), `statusMessage`, `async`, `asyncRewake`, `shell` (`bash`|`powershell`), `onFailure` (`continue`|`block`, >= 2.1.295) [H].
- With `args` = exec form: no shell, no quoting problems; on Windows must be a real `.exe`. Without = `sh -c` [H].
- Matching hooks run in **parallel**. Identical handlers in several settings files run once; a plugin copy counts separately [H]. So a user with both settings hooks and the plugin gets TokWisp twice.
- Hooks also run in subagents; stdin then has `agent_id`, `agent_type` [H].
- `disableAllHooks: true` turns off hooks **and** the custom status line [SR]. Managed `allowManagedHooksOnly` blocks plugin and user hooks [H].
- No controlling terminal (`/dev/tty`) [H].

**Matchers** [H]
- `"*"`, `""` or omitted = all. Only letters, digits, `_`, `-`, space, `,`, `|` = exact name or list. Any other character = unanchored JavaScript regex.
- `mcp__memory` alone matches nothing; use `mcp__memory__.*`. Plugin MCP tools are `mcp__plugin_<plugin>_<server>__<tool>`.
- Tool events match the tool name; SessionStart: `startup|resume|clear|compact|fork`; SessionEnd: `clear|resume|logout|prompt_input_exit|other`; PreCompact/PostCompact: `manual|auto`; SubagentStart/Stop: agent type. No matcher support: UserPromptSubmit, PostToolBatch, Stop, TeammateIdle, TaskCreated, TaskCompleted, WorktreeCreate/Remove, MessageDisplay, CwdChanged.

**`if` filter** [H]: one permission rule, e.g. `"Bash(git *)"`; no `&&`/`||`. Only on PreToolUse, PostToolUse, PostToolUseFailure, PermissionRequest, PermissionDenied, PreSkillShellCommand; on any other event the hook never runs. Leading `VAR=x` is stripped, each subcommand is checked, and an unparseable command runs the hook anyway. Best effort: `tw` must re-check the command itself.

**Timeouts** [H]

| Handler / event | Default |
|---|---|
| command, http, mcp_tool | 600 s |
| prompt / agent | 30 s / 60 s |
| UserPromptSubmit, Interrupt, Pre/PostModelSwitch | 30 s |
| MessageDisplay | 10 s |
| SessionEnd | 1.5 s **shared**; a plugin's `timeout` does NOT raise it; settings-file `timeout` can (max 60 s), or env `CLAUDE_CODE_SESSIONEND_HOOKS_TIMEOUT_MS` |

A timed-out hook's output is dropped; a PreToolUse timeout does not block unless `onFailure: "block"`. A background child that keeps stdout open delays the hook up to 10 s more [H]. So TokWisp must finish SessionEnd in well under 1.5 s or detach with redirected stdio.

### 2.2 Common stdin, exit codes, output

Stdin fields [H]: `session_id`, `prompt_id`, `transcript_path` (written asynchronously, may lag), `cwd`, `scratchpad_dir` (>= 2.1.257), `permission_mode` (`default|plan|acceptEdits|auto|dontAsk|bypassPermissions`, not on all events), `effort.level`, `model` and `context_window.context_window_size` (>= 2.1.345; Pre/PostToolUse, PermissionRequest, Stop, SubagentStop), `hook_event_name`, `agent_id`, `agent_type`.
Env: `CLAUDE_PROJECT_DIR`, `CLAUDE_PLUGIN_ROOT`, `CLAUDE_PLUGIN_DATA`, `CLAUDE_PLUGIN_OPTION_<KEY>`, `CLAUDE_EFFORT`, `CLAUDE_CODE_REMOTE` [H].

| Exit | Meaning [H] |
|---|---|
| 0 | stdout parsed as JSON; it must be a single JSON object and nothing else |
| 2 | block; stderr is the reason |
| other | non-blocking error (valid JSON on stdout still applies) |

Universal output keys: `continue`, `stopReason`, `suppressOutput` (no effect), `systemMessage`, `terminalSequence`. Plain stdout becomes context on UserPromptSubmit, UserPromptExpansion, SessionStart, PostModelSwitch, and compaction instructions on PreCompact [H].
`additionalContext`, `systemMessage`, `initialUserMessage` and plain stdout are each capped at **10,000 characters**; above that the text is saved to a file and replaced by a path plus a preview of up to 2,000 characters. Exception: PreCompact stdout is cut at the cap with a marker, no file. Write context as facts, not as commands that look like system instructions [H].

### 2.3 PreToolUse

```json
{ "session_id":"...", "cwd":"/repo", "permission_mode":"default", "hook_event_name":"PreToolUse",
  "tool_name":"Bash", "tool_use_id":"toolu_...",
  "tool_input":{ "command":"npm test", "description":"Run tests", "timeout":120000, "run_in_background":false } }
```

`tool_input` per tool [H]: Read `{file_path, offset?, limit?}`; Write `{file_path, content}`; Edit `{file_path, old_string, new_string, replace_all}`; Glob `{pattern, path?}`; Grep `{pattern, path?, glob?, output_mode?, "-i", multiline}`; WebFetch `{url, prompt, offset?}`; Agent `{prompt, description, subagent_type, model?}`. MCP calls add `mcp_server {name, source}` (>= 2.1.274). Does not fire for `@file` mentions or skill-injected commands.

Output TokWisp should use (no decision):

```json
{ "hookSpecificOutput": { "hookEventName":"PreToolUse",
  "updatedInput": { "command":"tw run -- npm test", "description":"Run tests", "timeout":120000 } } }
```

- Fields: `permissionDecision` (`allow|deny|ask|defer`; `defer` only with `-p`), `permissionDecisionReason`, `updatedInput`, `additionalContext` [H].
- `updatedInput` **replaces the whole input**: copy every unchanged field [H][SH]. It must sit inside `hookSpecificOutput`, not at top level [SH].
- No `permissionDecision`: "the modified input still applies" and goes through normal permission evaluation [SH]. With `allow` it auto-approves, with `ask` the user sees the modified input, with `defer` it is dropped [H][SH].
- Deny and ask rules are evaluated whatever the hook returns; `allow` cannot bypass them [P]. Rules are evaluated against the input the hook returned [H].
- Since 2.1.300 `updatedInput` is validated like model input: unknown keys dropped, invalid input denies the call [CL].
- Multiple decisions: `deny > defer > ask > allow` [H]. Multiple `updatedInput`: not merged, winner not guaranteed [HG]; 2.1.326 only made it more likely that a rewrite survives when several hooks answer [CL].
- Plan mode still applies `updatedInput` but ignores `allow` for non-read-only calls [P].
- Auto mode can deny a call whose input a hook changed after review; `command` hooks in settings or plugin hooks files on Bash/PowerShell/Monitor/Edit/Write/NotebookEdit in terminal and VS Code sessions on the direct Anthropic API are normally exempt [H].
- `Bash` matcher also fires for Monitor commands (>= 2.1.314), but `updatedInput` has no effect there unless the matcher includes Monitor. A `Bash` PostToolUse hook does not run for Monitor [H].
- First version: 2.0.10 ("PreToolUse hooks can now modify tool inputs") [CL], so the 2.1.121 floor covers it.

**Permission interplay of a wrapper.** Before matching, Claude Code strips only `timeout`, `time`, `nice`, `nohup`, `stdbuf`, `command`, `builtin`, `noglob`, known-safe env assignments, and flagless `xargs`. Runners such as `npx`, `docker exec`, `mise exec` are not stripped; a rule for the runner matches whatever follows it [P]. INFERENCE:
- `tw run -- git status` is no longer in the built-in read-only set, so it starts prompting. Do not wrap read-only commands (`ls`, `cat`, `grep`, `find`, `git status`...); let PostToolUse shorten them.
- `Bash(tw run *)` as an allow rule would approve *any* command. Never tell users to add it; suggest exact inner forms, e.g. `Bash(tw run -- npm test *)`.
- `Bash(rm *)` deny does not see `tw run -- rm -rf x`. The hook must skip compound, unparseable or unlisted commands and must not wrap anything outside its known-safe list.
- Commands over 10,000 characters always prompt [P]; keep the rewrite short.

Alternative considered: env `CLAUDE_CODE_SHELL_PREFIX` runs each spawned command as `<prefix> '<command>'`, but it also wraps shell-form hooks (not exec-form ones), status line and stdio MCP startup commands [EV]. Global and invasive; not recommended.

### 2.4 PostToolUse: replacing output

Stdin adds `tool_name`, `tool_input`, `tool_response` (structured object), `tool_use_id`, `duration_ms?`, `mcp_server?` [H].

```json
{ "hookSpecificOutput": { "hookEventName":"PostToolUse",
  "updatedToolOutput": { "stdout":"filtered text", "stderr":"", "interrupted":false, "isImage":false } } }
```

- **Yes, built-in output can be replaced.** Field: `updatedToolOutput`. All tools since **2.1.121** (before: MCP only) [CL]. `updatedMCPToolOutput` is the older MCP-only field [H].
- The value must match the tool's output shape; on mismatch Claude can get the original [H]. LOCAL (2.1.280 binary): the debug log then says `PostToolUse hook returned updatedToolOutput that does not match ...'s output shape; using original output`; grep for it in the smoke test. For MCP: a string or content blocks `[{"type":"text","text":"..."}]` [H].
- Other outputs: `additionalContext`, `classifierContext` (>= 2.1.236, 2,000 chars), top-level `decision:"block"` + `reason` (adds text; does NOT hide the original) [H].
- Runs after **success** only (managed-settings hooks also see some failures) [H].
- Telemetry and analytics keep the original output [H]. In Cowork cloud sessions the field is ignored for some tools [H]. Async hooks cannot rewrite [H].
- If two hooks rewrite the same output, one replaces the other [H]. LOCAL (schema text in the 2.1.280 binary): all hooks get the ORIGINAL output in parallel and rewrites are last-write-wins, so **never return an unchanged copy**: it can overwrite another plugin's real redaction. No change = no `updatedToolOutput`.

Shapes [TS] (change only the bold field):

| Tool | Shape |
|---|---|
| Bash | `{`**`stdout`**`, stderr, interrupted, isImage?, rawOutputPath?, backgroundTaskId?, timedOutAfterMs?, returnCodeInterpretation?, noOutputExpected?, persistedOutputPath?, persistedOutputSize?, ...}`; `stdout` already has stderr merged, `stderr` holds tool notices |
| Read (text) | `{type:"text", file:{filePath, `**`content`**`, numLines, startLine, totalLines, truncatedByTokenCap?}}`; also `image`, `notebook`, `pdf`, `parts` variants: pass through |
| Grep | `{mode?, numFiles, filenames[], `**`content?`**`, numLines?, numMatches?, appliedLimit?, ...}` |
| Glob | `{durationMs, numFiles, `**`filenames[]`**`, truncated, ...}` |
| WebFetch | `{bytes, code, codeText, `**`result`**`, durationMs, url}` |
| Edit / Write | `{filePath, oldString, newString, originalFile, structuredPatch[], ...}` / `{type, filePath, content, structuredPatch, originalFile}`: do not touch |
| Agent | `{status, agentId, `**`content[{type,text}]`**`, totalToolUseCount, totalTokens, usage, ...}` |

Caution for Read: Claude edits by exact string. Removing lines without a visible marker causes failed or wrong edits (INFERENCE). Default: leave Read alone, or only replace exact repeats of an unchanged file and say so. If `persistedOutputPath` is set, keep it so the full text stays reachable.

### 2.5 PostToolUseFailure

Stdin: `tool_name`, `tool_input`, `tool_use_id`, `error` (string; for Bash the first line is `Exit code N`, then output, truncated in the middle), `is_interrupt?`, `duration_ms?`. Output: `additionalContext`; the general table also lists top-level `decision:"block"` + `reason`, and exit 2 shows stderr to Claude. All of these only ADD text. No replacement [H].

What counts as failure: exit code 1 is treated as a valid result only for `grep/rg/egrep/fgrep/find/diff/test/[/git diff/git grep` [T]. Everything else nonzero (pytest, cargo, tsc, eslint) goes to PostToolUseFailure. Failed output is already limited to ~10,000 chars (head and tail, no file path) [T], so the wrapper's gain is at most about that per failing call, plus *better* content than a blind middle cut. Outside cloud sessions that excerpt is taken from only the **first 30,000 characters** of the output (`BASH_MAX_OUTPUT_LENGTH`) [T]: on a longer failing log the real end, usually the test summary, never reaches Claude. The wrapper must therefore keep the true tail, and stay under ~10,000 characters itself. The wrapper should save the full log itself and print its path.

### 2.6 Other events

| Event | Extra stdin | Useful output [H] |
|---|---|---|
| SessionStart | `source`, `model?`, `agent_type?`, `session_title?`; on resume/fork (>= 2.1.251) `seconds_since_last_response`, `context_tokens`, `prompt_cache_likely_expired`, `estimated_cache_write_usd` | `additionalContext`, `initialUserMessage`, `sessionTitle`, `watchPaths`, `reloadSkills`. `CLAUDE_ENV_FILE`: append `export X=...` for later Bash calls |
| UserPromptSubmit | `prompt`, `session_title?`, `attachments` (>= 2.1.348) | `decision:"block"`, `reason`, `additionalContext`, `sessionTitle`, `suppressOriginalPrompt`. **Cannot rewrite the prompt** |
| UserPromptExpansion | `expansion_type`, `command_name`, `command_args`, `command_source`, `prompt` | block, `additionalContext` |
| PermissionRequest | `tool_name`, `tool_input`, `permission_suggestions` | `decision {behavior, updatedInput, updatedPermissions, message, interrupt}` |
| PermissionDenied | `tool_name`, `tool_input`, `tool_use_id`, `reason` | `retry: true` |
| PostToolBatch | `tool_calls[{tool_name, tool_input, tool_use_id, tool_response}]` | `additionalContext`, block; no rewriting |
| Stop | `stop_hook_active`, `last_assistant_message`, `background_tasks[]`, `session_crons[]` | block + reason (costs another turn; at most 8 in a row) |
| SubagentStart / Stop | `agent_id`, `agent_type`; Stop adds `agent_transcript_path` | Start: `additionalContext`; Stop: as Stop |
| StopFailure | `error`, `error_details`, `last_assistant_message` | ignored |
| PreCompact | `trigger` (`manual`/`auto`), `custom_instructions` (null if none) | exit 2 / block stops it; exit-0 stdout = extra summary instructions |
| PostCompact | `trigger`, `compact_summary` | none; SessionStart follows with `source:"compact"` |
| SessionEnd | `reason` | none |
| Notification | `message`, `title?`, `notification_type` | none for context |
| InstructionsLoaded | `file_path`, `memory_type`, `load_reason`, `globs?`, `trigger_file_path?`, `parent_file_path?` | none |
| ConfigChange / DirectoryAdded | `source`, `file_path` / `directory`, `source` | see [H] |
| CwdChanged / FileChanged | `old_cwd`, `new_cwd` / `file_path`, `event` (`change`, `add`, `unlink`) | `watchPaths` |
| WorktreeCreate / Remove | `name` / `worktree_path` | Create prints the path |
| TaskCreated / TaskCompleted / TeammateIdle | `task_id`, `task_subject`, `task_description?` / same / `teammate_name`, `team_name` | see [H] |
| MessageDisplay | `turn_id`, `message_id`, `index`, `final`, `delta` | `displayContent` (screen only, saves no tokens) |
| PreModelSwitch / PostModelSwitch (>= 2.1.251) | `from_model`, `to_model`, `source`, `context_tokens`, `prompt_cache_warm`, `cache_ttl`, `estimated_cache_write_usd`, `pricing` | Pre: `permissionDecision` |
| Elicitation / ElicitationResult | `mcp_server_name`, `message`, `mode`, `url`, `requested_schema` | `action`, `content` |
| Setup, PreSkillShellCommand (>= 2.1.332), Interrupt (>= 2.1.335) | see [H] | not needed by TokWisp |

- SessionStart text is stored in the transcript and replayed on resume; the hook then runs again with `source` `resume`/`fork` [H]. Emit nothing on `resume` to avoid a duplicate; re-emit on `compact` and `clear` (INFERENCE).
- A plugin that finishes loading late may miss the first prompt [H].
- An older version warns about an unknown event name in a *settings* file [H]; so register only events that exist since the version floor. Behaviour for plugin hooks files: UNCONFIRMED.
- Debug: `claude --debug-file <path>`; logs in `~/.claude/debug/<session-id>.txt` [H].
- **Code Mode** (experimental, off by default): Claude writes JavaScript that calls tools. PreToolUse applies under normal tool names; commands may arrive as `cd 'app' && git push`; the script tool itself is `REPL` with `tool_input.code` [CM]. To filter what the code returns, use PostToolUse `updatedToolOutput` (2.1.328 changelog) [CL].

## 3. Built-in output limits TokWisp competes with

| Limit | Value | Source |
|---|---|---|
| Bash success, inline | ~30,000 chars, then file path + <= 2,000-char preview | [T] |
| Bash failure | ~10,000 chars, head + tail of the first 30,000 only (local sessions) | [T] |
| `BASH_MAX_OUTPUT_LENGTH` | default 30000, max 150000; ignored if setting `bashOutputMaxChars` (<= 128K, >= 2.1.261) is set | [EV] |
| `CLAUDE_CODE_FILE_READ_MAX_OUTPUT_TOKENS` | default at least 25,000 tokens | [EV] |
| Read over limit | first page + PARTIAL notice; > 256 KB = error; `allow_large` >= 2.1.296 | [T] |
| MCP result | warning at 10,000 tokens; `MAX_MCP_OUTPUT_TOKENS` default 25000 | [M][EV] |
| MCP text > 50,000 chars | saved to file regardless; per-tool `_meta["anthropic/maxResultSizeChars"]` up to 500,000 | [M] |
| MCP `isError` text > ~11,000 chars | first and last 5,000 kept | [M] |

Results over ~30K are already replaced by a preview, so TokWisp's real target is the band **~2K-30K characters**, repeated each turn (INFERENCE). Do not claim savings against raw log size; measure against what Claude would have received.
On macOS, Linux and WSL **Glob and Grep are absent by default**; searches arrive as Bash `grep`/`find` [T]. They come back on Windows, when named in `--tools`/`--allowedTools`, when Bash is removed, in some subagents and in Code Mode. Filters must key on the Bash command, not on the Grep tool.
Spilled files live in `~/.claude/projects/<project>/<session>/tool-results/` [D].

## 4. Plugin packaging

```
plugins/tokwisp/
  .claude-plugin/plugin.json     hooks/hooks.json     .mcp.json
  skills/tokwisp/SKILL.md        bin/  scripts/
```

`plugin.json` (optional file; only `name` is required, kebab-case, not starting `claude-`/`anthropic-`/`cc-plugin-`) [PM]:

```json
{ "name":"tokwisp", "displayName":"TokWisp", "version":"0.1.0", "description":"...",
  "author":{"name":"..."}, "homepage":"...", "repository":"...", "license":"MIT", "keywords":["tokens"],
  "userConfig": { "mode": { "type":"string", "title":"Mode", "description":"off, safe or full", "default":"safe" } } }
```

- Other keys: `$schema`, `metadata`, `icon`, `defaultEnabled`, `engines{"claude-code"}` (>= 2.1.323), `dependencies`, `network{hosts}`, `skills` (adds to default folder), `commands`/`agents`/`outputStyles`/`workflows` (replace default), `hooks`/`mcpServers`/`lspServers` (merge), `experimental` [PM]. Paths start with `./`, no `..`. Unknown keys are ignored with a warning [PM].
- `version` pins users until it changes: bump it on every release [PM].
- `hooks/hooks.json` needs the top-level `"hooks"` wrapper; inline manifest hooks do not [PC].
- `.mcp.json`: `{"mcpServers":{"tokwisp":{"command":"${CLAUDE_PLUGIN_ROOT}/bin/tw","args":["mcp"]}}}`. Registers as `plugin:tokwisp:tokwisp`, so tools are `mcp__plugin_tokwisp_tokwisp__<tool>` [PC][H].
- `${CLAUDE_PLUGIN_ROOT}` changes on every update; persistent state goes to `${CLAUDE_PLUGIN_DATA}` = `~/.claude/plugins/data/<id>/` (deleted on uninstall unless `--keep-data`). Neither is set for normal Bash-tool commands [PC], so a rewritten command needs an absolute path or `tw` on PATH.
- `bin/` is put on the Bash PATH *after* the user's PATH, and makes the plugin non-installable on claude.ai/Cowork [PC].
- No install script runs when a plugin is installed (npm sources are unpacked without scripts [MR]). A native binary must be shipped per platform, found on PATH, or fetched with consent. If `tw` is missing the hook must exit 0 silently. Exec form cannot do that: an executable that fails to start is a non-blocking error, and PreToolUse shows a `hook failed` notice on each call [H]. Use a shipped launcher script or shell form: `command -v tw >/dev/null 2>&1 || exit 0; exec tw hook post-tool-use`.
- A plugin-root `CLAUDE.md` is not loaded [PC]. Skill command: `/tokwisp:<skill>`.
- Check with `claude plugin validate ./plugins/tokwisp --strict` [PC].

**Status line from a plugin: no.** `statusLine` is not in the manifest table [PM]. LOCAL: `claude plugin validate` on a probe manifest says "Unknown field 'statusLine'. Claude Code ignores it at load time." The changelog says plugins can ship a `settings.json` for default configuration (2.1.49), but the only status key ever mentioned for it, `subagentStatusLine`, was removed in 2.1.323 [CL]; current plugin docs do not list supported keys. Whether a plugin `settings.json` with `statusLine` is honoured: UNCONFIRMED (the validator printed nothing about it). Mods (in-process JS plugins) can draw their own UI [MO]; new API, out of scope for 0.1.

**`marketplace.json`** at `<repo root>/.claude-plugin/marketplace.json`; required `name`, `owner{name}`, `plugins[]`; each entry needs `name` and `source` [MR]:

```json
{ "name":"tokwisp", "owner":{"name":"..."}, "description":"...",
  "plugins":[ { "name":"tokwisp", "source":"./plugins/tokwisp", "description":"...", "category":"productivity" } ] }
```

- Relative sources resolve from the repo root, not from `.claude-plugin/`; no `..` [MR]. They fail when the marketplace is added by direct `marketplace.json` URL.
- Source objects: `{"source":"github","repo","ref?","sha?"}`, `{"source":"url","url",...}`, `{"source":"git-subdir","url","path",...}`, `{"source":"npm","package","version?","registry?"}`, `{"source":"archive","url","sha256"}`, `{"source":"command",...}` [MR].
- `plugin.json` version beats the entry's version; set it in one place. `strict` defaults to `true` [MR]. Avoid names resembling Anthropic marketplaces.

**Install commands** [PI]
```
claude plugin marketplace add <owner>/<repo>            # shell; --scope user|project|local
claude plugin install tokwisp@tokwisp [--scope user] [--config mode=safe]
/plugin marketplace add <owner>/<repo>                  # in a session
/plugin install tokwisp@tokwisp                         # installs directly on >= 2.1.339
/reload-plugins                                         # apply now
claude --plugin-dir ./plugins/tokwisp                   # one session, no install
claude plugin uninstall tokwisp@tokwisp ; claude plugin update tokwisp@tokwisp
```
`/reload-plugins` refuses to add/remove a plugin MCP server when that would break the prompt cache, unless `--force` [PI]. Project scope writes `.claude/settings.json`, but each clone must still install it [PI].

## 5. Status line

```json
{ "statusLine": { "type":"command", "command":"tw statusline", "padding":0, "refreshInterval":5 } }
```

Optional: `hideVimModeIndicator`. `refreshInterval` is seconds, minimum 1. Runs are debounced 300 ms and an in-flight run is cancelled, so target < 100 ms. Multi-line, ANSI and OSC 8 links allowed; env `COLUMNS`/`LINES`; uses no model tokens [S]. Only one status line exists, so installing must preserve the previous command.

Stdin JSON [S] (`?` = may be absent):

```
cwd, session_id, session_name?, prompt_id?, transcript_path, version
model{id, display_name}   output_style{name}   fast_mode   effort?{level}   thinking{enabled}
workspace{current_dir, project_dir, added_dirs[], git_worktree?, repo?{host, owner, name}}
cost{total_cost_usd, total_duration_ms, total_api_duration_ms, total_lines_added, total_lines_removed}
context_window{total_input_tokens, total_output_tokens, context_window_size,
  used_percentage|null, remaining_percentage|null,
  current_usage|null{input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens}}
exceeds_200k_tokens
prompt_cache?{warm, caching_observed, ttl, expires_at, requests, misses, expected_rebuilds, hit_ratio,
  cache_write_tokens, miss_recache_tokens, last_miss_at,
  last_miss_cause{causes[], tools_added, tools_removed}, miss_causes{}, recache_tokens_if_cold}   (>= 2.1.251)
rate_limits?{five_hour, seven_day, spend_limit{used_percentage, resets_at, ...}}
vim?  agent?  pr?  worktree?
```

`used_percentage` is relative to the auto-compact window since 2.1.336 [S]. `prompt_cache.last_miss_cause` (>= 2.1.260) names the *likely* cause (`tools_changed`, `system_prompt_changed`, `ttl_expired_5m`, ...) and is null when none was identified: good evidence that TokWisp does not break caching, not proof.

## 6. Transcripts and usage

- Path: `~/.claude/projects/<project>/<session-id>.jsonl`; `<project>` = working directory with non-alphanumerics replaced by `-`, over 200 chars cut plus hash [SS]. Honour `CLAUDE_CONFIG_DIR` and `CLAUDE_CODE_PROJECT_DIR_NAME` (>= 2.1.234, ignored unless `CLAUDE_CONFIG_DIR` is set) [SS]. Prefer the `transcript_path` given to hooks and the status line.
- Subagents: `<project>/<session>/subagents/agent-<id>.jsonl`, same format [D][H].
- Deleted after `cleanupPeriodDays` (default 30), except sessions started or last continued in Claude Desktop or Cowork, which are kept at any age since 2.1.248 [D], so TokWisp needs its own ledger for longer history. Absent with `--no-session-persistence` or `CLAUDE_CODE_SKIP_PROMPT_HISTORY` [SS].
- **The format is officially internal and may break in any release** [SS]. Parse line by line, skip unknown types, never panic.
- They hold plaintext prompts, file contents and possibly secrets [D]. TokWisp stores counts only, never content.

LOCAL (6 recent files, key names and counts only). Assistant line:

```
{ type:"assistant", uuid, parentUuid, sessionId, requestId, timestamp, cwd, version, isSidechain, isApiErrorMessage?,
  message:{ id, model, role, stop_reason, content[], usage:{ input_tokens, output_tokens,
    cache_creation_input_tokens, cache_read_input_tokens,
    cache_creation:{ephemeral_5m_input_tokens, ephemeral_1h_input_tokens},
    server_tool_use, service_tier, speed, iterations, output_tokens_details, ... } } }
```

User lines carrying tool results have `toolUseResult` (the structured output) and `sourceToolAssistantUUID`. Other line types to skip include `system`, `attachment`, `queue-operation`, `file-history-snapshot`, `api-request*`, `cost-state`.

**Duplicates.** One API response is written as several assistant lines (one per content block) sharing `message.id`; documented for the SDK stream: identical usage, dedupe by ID [CT]. LOCAL: 13,347 assistant lines = 4,091 unique ids; all 3,550 repeated ids had identical usage. Recount on 12 recent files: 16,116 lines = 5,187 ids; 4,383 of 4,384 repeated ids identical, one differed, and no id had two `requestId`s. Summing lines would overcount about 3x. Key = `message.id` (add `requestId` if present); keep the last line seen.

**Output tokens.** On the SDK *stream*, per-message `output_tokens` is a placeholder from the start of the response; real totals are on the result message [CT]. LOCAL: transcript values looked like real totals (about one token per 3 content characters in all 6 files). Treat transcript output counts as estimates; input and cache counts as reliable.

Context at a turn = `input_tokens + cache_creation_input_tokens + cache_read_input_tokens` of the latest main-chain message (INFERENCE from field meanings).

## 7. Skills, MCP tools and their standing cost

**SKILL.md** [K]
```
---
name: tokwisp
description: Find code, shrink noisy output and see where tokens go. Use when ...
disable-model-invocation: false
allowed-tools: Bash(tw *)
---
Body (keep under 500 lines)
```
- `---` must be line 1; all fields optional. Others: `when_to_use`, `argument-hint`, `arguments`, `user-invocable`, `disallowed-tools`, `model`, `effort`, `context: fork`, `agent`, `background`, `hooks`, `paths`, `shell`, `metadata`, `license`, `compatibility`. claude.ai uploads accept only `name`, `description`, `license`, `compatibility`, `metadata`, `allowed-tools`.
- **Standing cost**: name + description sit in context every turn. `description` + `when_to_use` cut at 1,536 chars (`skillListingMaxDescChars`). Whole listing budget = 1% of the context window (`skillListingBudgetFraction`, `SLASH_COMMAND_TOOL_CHAR_BUDGET`); on overflow the least-used skills lose descriptions first [K][SR]. A greedy TokWisp description therefore damages the user's other skills.
- `disable-model-invocation: true` removes the description from context entirely. An invoked body stays for the session; after compaction the first 5,000 tokens per skill (25,000 combined) are re-attached [K].

**MCP tool search** [M]
- On by default: MCP tools are deferred; only **tool names and server instructions** load at start. Claude calls `ToolSearch` to load schemas (an extra round trip).
- Limits: server instructions and upfront descriptions 4,096 chars; deferred descriptions 16,384 (the short limit was 2,048 before 2.1.296, and before 2.1.295 it applied to every description). Search matches only the shorter limit, so put keywords first. **Write to 2,048**: the local 2.1.280 and everything below 2.1.295 cut every description and the server instructions there. Override: `CLAUDE_CODE_MAX_MCP_DESCRIPTION_LENGTH` (>= 2.1.280).
- `ENABLE_TOOL_SEARCH`: unset/`true` = defer; `auto` = defer when definitions reach 10% of context; `auto:N`; `false` = all upfront. Falls back to upfront on models before Claude 4, on Foundry hosted on Azure, with `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS`, or if `ToolSearch` is denied.
- Load upfront: tool `_meta {"anthropic/alwaysLoad": true}` or server config `"alwaysLoad": true`. Skip this for TokWisp unless benchmarks show the search round trip costs more.
- INFERENCE: since a CLI call through Bash has no schema cost, hooks + CLI should be the core and MCP the optional surface for hosts without hooks.

## 8. Prompt caching rules

Prefix match is exact; order is system prompt + tool definitions -> project context (CLAUDE.md, memory) -> conversation [PCa].

| Breaks the cache | Keeps it [PCa] |
|---|---|
| model switch; effort change (most older models); fast mode | plugin skills, commands, agents, hooks (appended after the conversation) |
| adding/removing MCP servers or tools that are **not deferred** | deferred MCP tools connecting |
| bare-name deny rule without tool search | editing files, or CLAUDE.md mid-session |
| compaction (conversation layer); image purge; upgrade | permission mode, output style, invoking a skill, `/rewind` |

- TTL: main conversation 1 h on a subscription within plan, 5 min on API key, credits or cloud; subagents and side requests 5 min. Settings `promptCacheTtl`, `subagentPromptCacheTtl`; env `CLAUDE_CODE_PROMPT_CACHE_TTL`, `ENABLE_PROMPT_CACHING_1H`, `FORCE_PROMPT_CACHING_5M` [PCa]. Cache scope is per machine and directory [PCa].
- INFERENCE: `updatedToolOutput` is cache-safe because the shortened result is what gets sent the first time. No hook can edit older history, so "compress old turns" is impossible in Claude Code and would break caching anyway.
- INFERENCE: a removed token saves one cache write plus one cache read per later turn. Report savings with that weighting, not at full input price. If filtering makes Claude re-run a command, the extra turn re-reads the whole context and can cost more than was saved: always leave a marker with the path to the full output.

## 9. Headless benchmark recipe

Paid runs; for the project owner to start, never automated by these notes. Command per arm:

```
claude -p "$PROMPT" --output-format json --model <full-model-id> \
  --setting-sources project --strict-mcp-config --mcp-config '{"mcpServers":{}}' \
  --permission-mode acceptEdits --allowedTools "Bash,Read,Edit,Write" \
  --max-turns 40 --max-budget-usd 2 --session-id <uuid>  [--plugin-dir ./plugins/tokwisp]
```

| Flag | Note |
|---|---|
| `--plugin-dir <path>` | one path per flag, session only, shown as `tokwisp@inline`, overrides an installed copy of the same name [CLI][PI] |
| `--setting-sources` | list of `user,project,local`; leaving out `user` keeps personal settings and hooks out [CLI]. That user-enabled plugins are then off too is INFERENCE from `enabledPlugins` living in user settings [PL]; verify in `system/init` |
| `--strict-mcp-config` | ignores `.mcp.json`, `~/.claude.json` **and plugin MCP servers** [CLI]. To test TokWisp's MCP server, pass it explicitly via `--mcp-config`. The built-in `claude-artifacts` server can still load; set `CLAUDE_CODE_DISABLE_ARTIFACT=1` in both arms [CLI][EV] |
| `--bare` | skips hooks: **do not use**. Docs say it will become the default for `-p` in a future release [HL], so pin the CLI version |
| `--settings '{"disableAllHooks":true}'` | alternative baseline: plugin loaded, hooks off [H] |
| `--max-turns`, `--max-budget-usd` | print mode only; `--max-turns` is documented but missing from the 2.1.280 `--help`; budget uses the client-side estimate and can be overshot [CLI] |
| `--no-session-persistence` | no transcript; leave it off if the meter is under test [CLI] |
| `--exclude-dynamic-system-prompt-sections` | better cache reuse across machines [CLI] |
| `--permission-prompts none` | >= 2.1.259; denies instead of waiting [CLI] |
| `--output-format stream-json --verbose` | `system/init` lists `tools`, `mcp_servers`, `plugins`, `plugin_errors`; `--include-hook-events` adds hook events [HL][CLI] |

Result JSON [TS]: `type:"result"`, `subtype` (`success|error_max_turns|error_during_execution|error_max_budget_usd|error_max_structured_output_retries`), `is_error`, `num_turns`, `duration_ms`, `duration_api_ms`, `result`, `session_id`, `total_cost_usd`, `usage`, `modelUsage`, `permission_denials`.
`modelUsage[model]`: `inputTokens`, `outputTokens`, `thinkingTokens?`, `cacheReadInputTokens`, `cacheCreationInputTokens`, `cacheCreationEphemeral5mInputTokens?`, `cacheCreationEphemeral1hInputTokens?`, `webSearchRequests`, `costUSD`, `contextWindow`, `maxOutputTokens` [TS].

- Use `modelUsage` / `total_cost_usd`: they include subagents, `usage` does not [CT]. Cost is a client-side estimate [CT].
- Resumed sessions report cumulative totals (>= 2.1.277) [CT]: use a fresh session per run.
- `-p` runs project hooks without a trust dialog [HL]; benchmark only trusted repos.
- Also record task success, `num_turns` and `permission_denials`: a wrapper that triggers denials looks cheap but fails the task. Alternate arm order and repeat, since cache warmth differs between runs (INFERENCE). Set `DISABLE_AUTOUPDATER=1` [EV].

## 10. Limitations and open points

- Failed tool output cannot be replaced by a hook; prompts cannot be rewritten; old history cannot be edited.
- UNCONFIRMED: `statusLine` inside a plugin `settings.json`; how old versions treat unknown events in plugin `hooks.json`.
- Not executed: no model call was made, so hook behaviour is from docs, not from a live run. Smoke-test on 2.1.280 before release: (a) `updatedToolOutput` for Bash and Read, (b) `updatedInput` without a decision in default and auto mode, (c) exit-code preservation through `tw run`, (d) `updatedToolOutput` on a Bash result over 30,000 chars with `persistedOutputPath` set.
- LOCAL transcript facts come from one machine and one CLI version.
- Docs describe up to 2.1.358 while the local CLI is 2.1.280; features tagged with later versions are not available locally.

## Fact check

2026-12-27, second pass: official docs and changelog downloaded again, local 2.1.280 `--help`, `plugin validate` and binary strings read, transcripts recounted (counts only). No model calls, no hook run live, no user config touched.

Changed:
- `updatedInput` exists since 2.0.10 (was UNCONFIRMED).
- Two `updatedToolOutput` rewrites: last write wins, each hook sees the original (was UNCONFIRMED; local binary, not documented). New rule: never return an unchanged copy.
- PostToolUseFailure also takes `decision`/`reason` and exit-2 stderr; still nothing that replaces output.
- A failing command's excerpt comes from the first 30,000 characters only, so the end of long logs is lost.
- A missing `tw` in exec form is a visible hook error, not silent.
- MCP descriptions and instructions: write to 2,048 characters, the limit on 2.1.280.
- Desktop/Cowork transcripts are not deleted after 30 days; one repeated message id had differing usage.
- Smaller scope fixes: PreCompact cap, `CLAUDE_CODE_SHELL_PREFIX` and exec form, `CLAUDE_CODE_PROJECT_DIR_NAME`, `engines` in `plugin.json`, `claude-artifacts` under `--strict-mcp-config`, `last_miss_cause` is a likely cause, when Glob/Grep return, Monitor and PostToolUse.

Checked and not refuted: the hook output fields, matchers, timeouts, permission interplay, Bash and Read shapes, output limits, plugin and marketplace layout, install commands, status line fields, transcript paths, MCP and skill limits, cache rules and benchmark flags.
Not re-checked: the per-event table in 2.6, the Grep/Glob/WebFetch/Edit/Agent shapes, the result and `modelUsage` field lists in section 9, and claims about mods and Code Mode beyond the lines quoted above.

## Sources

[H]: https://code.claude.com/docs/en/hooks.md
[HG]: https://code.claude.com/docs/en/hooks-guide.md
[SH]: https://code.claude.com/docs/en/agent-sdk/hooks.md
[P]: https://code.claude.com/docs/en/permissions.md
[TS]: https://code.claude.com/docs/en/agent-sdk/typescript.md
[CT]: https://code.claude.com/docs/en/agent-sdk/cost-tracking.md
[T]: https://code.claude.com/docs/en/tools-reference.md
[EV]: https://code.claude.com/docs/en/env-vars.md
[SR]: https://code.claude.com/docs/en/settings-reference.md
[M]: https://code.claude.com/docs/en/mcp.md
[K]: https://code.claude.com/docs/en/skills.md
[PM]: https://code.claude.com/docs/en/plugins/manifest-reference.md
[PC]: https://code.claude.com/docs/en/plugins/components.md
[MR]: https://code.claude.com/docs/en/plugins/marketplace-reference.md
[PI]: https://code.claude.com/docs/en/plugins/cli-reference.md
[PL]: https://code.claude.com/docs/en/plugins/loading.md
[MO]: https://code.claude.com/docs/en/plugins/mods/overview.md
[S]: https://code.claude.com/docs/en/statusline.md
[SS]: https://code.claude.com/docs/en/sessions.md
[D]: https://code.claude.com/docs/en/claude-directory.md
[PCa]: https://code.claude.com/docs/en/prompt-caching.md
[HL]: https://code.claude.com/docs/en/headless.md
[CLI]: https://code.claude.com/docs/en/cli-reference.md
[CM]: https://code.claude.com/docs/en/code-mode.md
[CL]: https://code.claude.com/docs/en/changelog.md

H hooks, HG hooks-guide, SH agent-sdk/hooks, P permissions, TS agent-sdk/typescript, CT agent-sdk/cost-tracking, T tools-reference, EV env-vars, SR settings-reference, M mcp, K skills, PM/PC/MR/PI/PL/MO plugins (manifest-reference, components, marketplace-reference, cli-reference, loading, mods/overview), S statusline, SS sessions, D claude-directory, PCa prompt-caching, HL headless, CLI cli-reference, CM code-mode, CL changelog.
