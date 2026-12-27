# OpenAI Codex CLI: integration notes for TokWisp

Researched 2026-12-27. Latest stable release: **0.180.0** (2026-12-23). Locally installed: **codex-cli 0.147.0**. Both source trees were read; differences are marked.

Evidence labels:
- **[doc]** official docs page. **[src]** openai/codex source at a release tag. **[run]** observed on local 0.147.0.
- **[run]** used throwaway `CODEX_HOME` folders and a local mock Responses API server: no paid model call, no change to `~/.codex`. Nothing was run on 0.180.0; its behaviour is from source and docs.

Source URL prefixes (append the path given in the text):
- `S180` = https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/
- `S147` = https://github.com/openai/codex/blob/rust-v0.147.0/codex-rs/

Docs (append `.md` for raw Markdown): [hooks] https://learn.chatgpt.com/docs/hooks ;
[plugins] https://developers.openai.com/plugins/build/plugins ; [skills] https://learn.chatgpt.com/docs/build-skills ;
[config reference] https://learn.chatgpt.com/docs/config-file/config-reference ;
[advanced config] https://learn.chatgpt.com/docs/config-file/config-advanced ;
[AGENTS.md] https://learn.chatgpt.com/docs/agent-configuration/agents-md ;
[non-interactive] https://learn.chatgpt.com/docs/non-interactive-mode ;
[releases] https://github.com/openai/codex/releases

## 0. Answers first

| Question | Answer |
| --- | --- |
| Can PreToolUse rewrite the shell command? | **Yes.** `permissionDecision:"allow"` + `updatedInput:{"command":"..."}`. Works for direct calls and code mode [run][doc] |
| Can PostToolUse replace output? | **Partly.** `decision:"block"` + `reason`, or `continue:false`, replaces the result for direct calls. In code mode `block` becomes a thrown JS error and `continue:false` does **not** change what the script sees [run][doc] |
| Is `updatedMCPToolOutput` usable? | **No.** Parsed, then the hook run is marked failed [src][doc] |
| Feature flag needed? | No. `features.hooks` and `features.plugins` are stable and on in both versions [run][src] |
| Do installed hooks run at once? | **No.** The user must trust each one in `/hooks`. Until then it is skipped, with no message in `codex exec` [run] |
| Script-based status line? | No command hook. 0.180.0 supports an MCP-provided footer; 0.147.0 has built-in items only [src] |
| Per-request usage on disk? | Yes: `event_msg` / `token_count` in the rollout JSONL [run] |

**Safety limit: a rewrite hides the inner command from Codex's own command policy.** `tw run -- rm -f x` ran where plain `rm -f x` was rejected, and a user's `forbidden` prefix rule stopped matching [run]. Wrap only an allow list of known commands; see 1.5.

**Main design consequence: compress by rewriting the command in PreToolUse. Do not rely on PostToolUse.** Every model listed in 0.180.0's bundled catalog except `gpt-5.5` has `tool_mode: "code_mode_only"` (S180`models-manager/models.json`). In 0.147.0 the `gpt-5.6-*` models have it; `gpt-5.5`, `gpt-5.4*` and `gpt-5.2` do not (S147`models-manager/models.json`).

## 1. Hooks

### 1.1 Where they live

| Scope | JSON file | TOML form |
| --- | --- | --- |
| User | `$CODEX_HOME/hooks.json` (default `~/.codex/hooks.json`) | `[[hooks.<Event>]]` in `~/.codex/config.toml` |
| Project (trusted only) | `.codex/hooks.json`, each dir from project root to cwd | `.codex/config.toml` |
| System | `/etc/codex/hooks.json`; `%ProgramData%\OpenAI\Codex\hooks.json` | `/etc/codex/config.toml` |
| Plugin | `hooks/hooks.json` in the plugin root, or manifest `hooks` | none |
| Managed | none | `[hooks]` in `requirements.toml` |

- All matching hooks from all sources run, concurrently. The same command registered twice runs twice. [doc: hooks]
- `hooks.json` and `[hooks]` in the same layer both load, with a startup warning. [doc: hooks]
- `requirements.toml` can set `allow_managed_hooks_only = true`, which skips user, project and plugin hooks. [doc: hooks]

### 1.2 Config schema

```json
{
  "description": "optional",
  "hooks": {
    "PreToolUse": [
      { "matcher": "Bash",
        "hooks": [ { "type": "command", "command": "tokwisp hook codex pre-tool-use", "timeout": 5 } ] }
    ]
  }
}
```

(`tokwisp hook codex ...` is a proposed command name, not an existing one.)

TOML form: `[[hooks.PreToolUse]]` with `matcher`, then `[[hooks.PreToolUse.hooks]]` with the same handler keys.

Handler fields, `type = "command"` (S147`config/src/hook_config.rs`, S180`protocol/src/hooks.rs`):

| Field | Type | Since | Notes |
| --- | --- | --- | --- |
| `command` | string, required | 0.147 | Empty command is skipped with a warning |
| `commandWindows` (alias `command_windows`) | string | 0.147 | Windows override |
| `timeout` | seconds | 0.147 | Default 600. `SessionEnd`: default 1, max 3. Same for `Interrupt` in 0.180 |
| `async` | bool | 0.147 | Background; cannot block or rewrite. `SessionEnd` always sync |
| `statusMessage` | string | 0.147 | Shown while running |
| `additionalContextLimit` | integer tokens | 0.147 | Default 2500; `0` disables spilling |
| `onFailure` | `"continue"` or `"block"` | 0.180 src | Default continue. Not in the hooks guide |
| `includeWorkspaceRoots` | bool | 0.180 src | Adds `workspace_roots` to some inputs. Not in the hooks guide |

Other types: `prompt` and `agent` are parsed but skipped. `mcp_tool` (`server`, `tool`, `input`, `timeout`, `statusMessage`) is supported in 0.180 only.

Parser tolerance on 0.147.0 [run]:
- Unknown **event** names and unknown **handler fields** are ignored without a warning.
- An unknown **top-level** key (even `$schema`) makes the **whole file** fail: ``unknown field `$schema`, expected `description` or `hooks` ``.
- `"type":"mcp_tool"` makes the **whole file** fail: ``unknown variant `mcp_tool` ``.
- So TokWisp must ship only `type:"command"` and only `description` + `hooks` at the top level.

### 1.3 Events

| Event | Matcher filters | 0.147 | 0.180 |
| --- | --- | --- | --- |
| `SessionStart` | source: `startup`, `resume`, `clear`, `compact`, `fork` | yes | yes |
| `SessionEnd` | reason: only `other` | yes | yes |
| `PreToolUse`, `PermissionRequest`, `PostToolUse` | tool name | yes | yes |
| `PreCompact`, `PostCompact` | `manual` or `auto` | yes | yes |
| `SubagentStart`, `SubagentStop` | agent type | yes | yes |
| `UserPromptSubmit`, `Stop` | ignored | yes | yes |
| `Interrupt`, `PreModelRequest`, `PostModelRequest` | ignored | no | yes |

Sources: S147`config/src/hook_config.rs`, S180`protocol/src/hooks.rs`, [doc: hooks]. `SessionStart` source `fork` exists only in 0.180 (`hooks/src/events/session_start.rs`).

Matcher rules (S180`hooks/src/engine/matcher.rs`): empty, `*` or missing matches all. Only `[A-Za-z0-9_|]` means exact match, split on `|`. Anything else is an unanchored regex.

Tool names in hooks (S180`core/src/tools/hook_names.rs`, [doc: hooks]):
- Shell (`exec_command`) is reported as **`Bash`**.
- File edits are reported as `apply_patch`; matchers `Edit` and `Write` also select it.
- MCP tools are `mcp__<server>__<tool>`. `spawn_agent` also matches `Agent`.
- `write_stdin` does not fire PreToolUse again. Hosted tools such as web search fire no hooks.

### 1.4 stdin

One JSON object. Real `PreToolUse` payload [run, 0.147.0]:

```json
{"session_id":"01a2...","turn_id":"01a2...","transcript_path":"/.../sessions/2026/12/27/rollout-2026-12-27T15-31-31-01a2....jsonl",
 "cwd":"/path","hook_event_name":"PreToolUse","model":"gpt-5.5","permission_mode":"bypassPermissions",
 "tool_name":"Bash","tool_input":{"command":"echo ORIGINAL"},"tool_use_id":"c0"}
```

Fields per event (S180`hooks/src/schema.rs`; JSON Schemas in https://github.com/openai/codex/tree/rust-v0.180.0/codex-rs/hooks/schema/generated):

| Event | Fields beyond `session_id`, `transcript_path` (nullable), `cwd`, `hook_event_name` |
| --- | --- |
| `SessionStart` | `model`, `permission_mode`, `source` |
| `SessionEnd` | `reason` (no `model`, no `permission_mode`) |
| `UserPromptSubmit` | `turn_id`, `model`, `permission_mode`, `prompt`, `agent_id?`, `agent_type?` |
| `PreToolUse` | `turn_id`, `model`, `permission_mode`, `tool_name`, `tool_input`, `tool_use_id`, `agent_id?`, `agent_type?` |
| `PostToolUse` | the PreToolUse fields plus `tool_response` |
| `PermissionRequest` | `turn_id`, `model`, `permission_mode`, `tool_name`, `tool_input`, `agent_id?`, `agent_type?` |
| `PreCompact`, `PostCompact` | `turn_id`, `model`, `trigger`, `agent_id?`, `agent_type?` |
| `SubagentStart` | `turn_id`, `model`, `permission_mode`, `agent_id`, `agent_type` |
| `SubagentStop` | the SubagentStart fields plus `agent_transcript_path`, `stop_hook_active`, `last_assistant_message` |
| `Stop` | `turn_id`, `model`, `permission_mode`, `stop_hook_active`, `last_assistant_message` |
| `PostModelRequest` (0.180) | `turn_id`, `model`, `status`, `error`, `token_usage`, `response_id`, agent fields |

- 0.180 may add to tool events: `workspace_roots`, `parent_tool_use_id`, `workspace_cwd`, `tool_target_is_remote`, and `review_only` (PreToolUse). **Ignore unknown fields when parsing.**
- **`cwd` differs by version.** 0.147: always the session cwd, even when the call has a `workdir` [run]. 0.180: the command's own working directory for local commands; the hook process itself still starts in the session cwd (`pre_tool_use_cwd` in exec_command.rs, `command_input_cwd` in S180`hooks/src/events/common.rs`). On 0.147 a hook cannot learn the `workdir`.
- For Bash, `tool_input` holds only `command`. Codex's `workdir`, `yield_time_ms` and `max_output_tokens` arguments are not shown (S180`core/src/tools/handlers/unified_exec/exec_command.rs`).
- For Bash, `tool_response` is a plain **string**, with no exit code, and is already cut to the model's output budget. PostToolUse therefore cannot see full long output (S180`core/src/tools/context.rs`, `post_tool_use_response`).
- PostToolUse also fires when a command exits non-zero [run][doc]. It does not fire while the process is still running; a later `write_stdin` poll can deliver it [doc].
- After a rewrite, PostToolUse receives the **rewritten** command [run].
- `transcript_path` is documented as convenient but not a stable format. [doc: hooks]

### 1.5 stdout and exit codes

Rewrite a command. This is the exact shape that worked [run]:

```json
{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"allow","updatedInput":{"command":"tw run -- cargo test"}}}
```

- No change needed: exit 0 with **empty stdout**.
- `updatedInput` for Bash must contain string `command`. Other call arguments are kept (`rewrite_function_string_argument`, exec_command.rs).
- `permissionDecision:"allow"` **without** `updatedInput` is an error; so is `updatedInput` without `allow`. `"ask"` is unsupported (S180`hooks/src/engine/output_parser.rs`).
- Deny: `permissionDecision:"deny"` + non-empty `permissionDecisionReason`; or `{"decision":"block","reason":"..."}`; or exit 2 with the reason on stderr.
- In PreToolUse never send `continue:false`, `stopReason` or `suppressOutput:true`: the run is marked failed and the original command runs.
- **Output objects reject unknown fields** (`deny_unknown_fields`). An extra key fails the whole hook output. `hookEventName` is required inside `hookSpecificOutput`.
- Several hooks rewriting the same call: the one that **finishes last** wins (S180`hooks/src/events/pre_tool_use.rs`). They do not chain, so another rewriting plugin can silently cancel TokWisp's rewrite.
- Any other exit code, a timeout, or stdout that starts with `{` or `[` but does not parse: the hook is reported failed and the tool call continues (fail-open), unless `onFailure:"block"` (0.180).
- Stdout that starts with **any other text** is ignored without a failure, even if valid JSON follows. One stray line before the JSON silently disables the rewrite [run].
- In `codex exec --json` none of these failures produced an event or a stderr line [run]. `doctor` must test the hook command itself.

**`allow` + `updatedInput` can defeat command policy.** It does not skip the sandbox or the approval code, but those checks see only the **rewritten** command (`apply_pre_tool_use`, S180`core/src/tools/registry.rs`). Observed on 0.147.0 with approval policy `never` [run]:

| Command | Plain | Wrapped by the hook |
| --- | --- | --- |
| `rm -f nofile` | Rejected: "rm -f style commands are not permitted" | **Ran** |
| `printf hello` with `prefix_rule(pattern=["printf"], decision="forbidden")` | Rejected by policy | **Ran** |

0.180 source has the same gap: its dangerous-command check looks through `sudo`, `env`, `trap` and shell scripts, not through other wrappers (S180`shell-command/src/command_safety/is_dangerous_command.rs`). An `allow` rule for the inner command should likewise stop applying (inference). So TokWisp must:
- wrap only an **allow list** of known, noisy, non-destructive commands (tests, builds, searches, logs), never `rm`, `sudo` or unknown commands;
- tell users that `rules` for a wrapped command no longer apply, and offer a per-command off switch.

On 0.180 a rewrite also forces a **synchronous** auto-review where Guardian review applies (`hook_rewrote_input`, S180`core/src/guardian/decision.rs`), so those calls may be slower.

PostToolUse:

```json
{"decision":"block","reason":"replacement text","hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext":"optional"}}
```

| Output | Direct call (`exec_command`) | Code mode (`tools.exec_command` in JS) |
| --- | --- | --- |
| `decision:"block"` + `reason` | Model sees only `reason` [run] | Promise **rejects** with `reason` [run] |
| `continue:false` + `stopReason` | Model sees only `stopReason` [run] | Script still receives the **original** output [run] |
| `updatedMCPToolOutput` | Error, original kept [src] | Same |

`block` also logs an error (`codex_core::tools::router: error=...`) on stderr [run]. It is recorded as a failed tool call, so it is a poor compression channel.

Context injection, `hookSpecificOutput.additionalContext`: `SessionStart`, `SubagentStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`.

- Plain stdout also becomes developer context for `SessionStart`, `SubagentStart` and `UserPromptSubmit`. Seen for SessionStart as a `role:"developer"` message [run].
- `Stop` and `SubagentStop` require JSON or empty stdout. [doc: hooks]
- Above about 2500 tokens, text is saved to `<temp_dir>/hook_outputs/<session_id>/<uuid>.txt` and the model gets a preview. [doc: hooks]
- `PreCompact` can stop compaction with `continue:false`, but has no context field. To restore context after compaction use `SessionStart` with matcher `compact`. [doc: hooks]

### 1.6 Execution environment

- Runs in the session's detected shell, **non-login**: `/bin/zsh -c "<command>"` observed on 0.147.0 [run]. Both versions build it with `use_login_shell = false` (`build_hooks_for_config` in S147`core/src/session/mod.rs`, `build_hooks_config` in S180). `$SHELL -lc` (Unix) and `%COMSPEC% /C` (Windows) are only the fallback when no session shell is known.
- Windows: a PowerShell session gives `-NoProfile -Command`, a cmd session `/c` (S180`core/src/shell.rs`). Hook commands must work in both; use `commandWindows`.
- `~/.zprofile` and `~/.zshrc` are not read, so PATH is whatever Codex inherited. **Use an absolute binary path.** zsh still reads `~/.zshenv`; text it prints would break the output (see 1.5). The rewritten command itself did run under `/bin/zsh -lc` [run].
- Working directory is the session cwd.
- Plugin hooks get `PLUGIN_ROOT`, `PLUGIN_DATA`, `CLAUDE_PLUGIN_ROOT`, `CLAUDE_PLUGIN_DATA`. `${PLUGIN_ROOT}` is also substituted in the command text (S180`hooks/src/engine/discovery.rs`, [run]).
- On 0.180 the plugin's file contents are fingerprinted again on **every** hook run, inside the hook timeout (`run_command` in command_runner.rs, `plugin_trust.rs`). Never write into `PLUGIN_ROOT`: it would break trust. Use `PLUGIN_DATA`, and keep the plugin folder small.
- No `CLAUDE_`-named *project* variable was found in the hook environment code: use the stdin `cwd`.
- The runner spawns the hook without a sandbox wrapper [src reading]. The **rewritten command runs inside the sandbox**; see 8.

### 1.7 Trust

- Non-managed hooks, plugin hooks included, are skipped until the user approves them in `/hooks`. [doc: hooks]
- In `codex exec` untrusted hooks were skipped with **no warning in the JSON stream or on stderr** [run]. Interactive Codex prints a startup warning. [doc: hooks]
- State lives in the user's `config.toml` (format accepted by 0.147.0 [run]):

```toml
[hooks.state."/abs/path/hooks.json:pre_tool_use:0:0"]
trusted_hash = "sha256:<64 hex>"
# enabled = false       # user turned it off
# trusted_content_hash  # 0.180, plugin hooks only
```

- Key = `<source>:<event_snake_case>:<group index>:<handler index>`. For plugins the source is `<plugin>@<marketplace>:hooks/hooks.json` [run]. Reordering hooks changes keys.
- The hash covers event, matcher and normalized handler, so any change to command, timeout or matcher needs new approval.
- In 0.180 plugin trust also covers the **plugin's file contents**: each plugin update needs re-approval. [doc: hooks][src]
- One-run bypass: `--dangerously-bypass-hook-trust`, which adds an `error` item to `--json` output [run]. For CI only.
- TokWisp must **not** write `trusted_hash` itself: that defeats the user's review. Print "open /hooks and trust TokWisp".

Detecting trust for `tokwisp doctor` without a model call [run]: start `codex app-server` (JSON lines on stdio).

```json
{"id":1,"method":"initialize","params":{"clientInfo":{"name":"tokwisp","version":"0"}}}
{"method":"initialized"}
{"id":2,"method":"hooks/list","params":{"cwds":["/abs/project"]}}
```

Reply: `result.data[].hooks[]` with `key`, `eventName` (`"preToolUse"`), `handlerType`, `matcher`, `command`, `timeoutSec`, `sourcePath`, `source`, `pluginId`, `enabled`, `isManaged`, `currentHash`, `trustStatus` (`untrusted`, `trusted`, `modified`, `managed`), plus `warnings[]` and `errors[]`. A `hooks.json` that fails to parse shows up in **`warnings`** with empty `hooks` and `errors` [run], so `doctor` must read both. 0.180 keeps these names and adds `async` and `environmentId`; `mcp_tool` entries have `server` and `tool` instead of `command` (S180`app-server-protocol/src/protocol/v2/plugin.rs`). Reference: S147`app-server/README.md`.

## 2. Plugins

### 2.1 Manifest

Lookup list (S180`exec-server-protocol/src/protocol.rs`, same in 0.147): `.codex-plugin/plugin.json`, `.claude-plugin/plugin.json`, `.cursor-plugin/plugin.json`. A root `plugin.json` in Agent Plugins format is also supported and is now the documented default for new packages. [doc: plugins]

Compatibility manifest, installed successfully on 0.147.0 [run]:

```json
{
  "name": "tokwisp", "version": "0.1.0", "description": "Local-first token optimization",
  "skills": "./skills/", "hooks": "./hooks/hooks.json", "mcpServers": "./.mcp.json",
  "interface": { "displayName": "TokWisp", "shortDescription": "Fewer tokens, same work", "category": "Productivity" }
}
```

- Fields read by the parser: `name`, `version`, `description`, `keywords`, `skills`, `mcpServers`, `apps`, `hooks`, `interface`, `commands`; 0.180 adds `extensions` (S180`plugin-materialization/src/manifest.rs`, S147`core-plugins/src/manifest.rs`).
- `interface`: `displayName`, `shortDescription`, `longDescription`, `developerName`, `category`, `capabilities[]`, `websiteURL`, `privacyPolicyURL`, `termsOfServiceURL`, `defaultPrompt`, `brandColor`, `composerIcon`, `logo`, `logoDark`, `screenshots[]`.
- Paths start with `./` and stay inside the plugin root. An explicit `hooks` value replaces the default `hooks/hooks.json`. It can be a path, an array of paths, an inline object, or an array of objects. [doc: plugins]
- Default MCP file is `.mcp.json` (S180`core-plugins/src/loader.rs`):

```json
{ "mcpServers": { "tokwisp": { "command": "tokwisp", "args": ["mcp"] } } }
```

Portable form: root `plugin.json` with `"$schema":"https://agent-plugins.org/schemas/1.0.0/plugin.schema.json"`, root `mcp.json` whose servers each declare a transport `type`, and Codex-specific settings under `extensions["com.openai"]` (`hooks`, `interface`, `apps`, `onboardingSkill`). [doc: plugins] The `extensions` field is absent from the 0.147 legacy parser struct; whether 0.147 reads hooks from a portable manifest is UNCONFIRMED. **Use `.codex-plugin/plugin.json`: it works on both.**

Public directory: plugins that contain lifecycle hooks are **not eligible**. Ship TokWisp through its own GitHub marketplace. [doc: plugins]

### 2.2 Marketplace

Catalog paths inside a marketplace root (S180`core-plugins/src/marketplace.rs`): `.agents/plugins/marketplace.json`, `.agents/plugins/api_marketplace.json`, `.claude-plugin/marketplace.json`, `.cursor-plugin/marketplace.json`, in that order. Personal catalog: `~/.agents/plugins/marketplace.json`.

```json
{ "name": "tokwisp", "interface": { "displayName": "TokWisp" },
  "plugins": [ { "name": "tokwisp", "category": "Productivity",
      "source": { "source": "local", "path": "./plugins/codex" },
      "policy": { "installation": "AVAILABLE", "authentication": "ON_INSTALL" } } ] }
```

- `source.path` is relative to the **marketplace root**, not to `.agents/plugins/`.
- Other sources: `{"source":"url",...}`, `{"source":"git-subdir","url":...,"path":...,"ref":...}`, `{"source":"npm","package":...,"version":...}`. [doc: plugins]
- Because `.agents/plugins/` is looked up before `.claude-plugin/`, one repository can hold separate Codex and Claude Code catalogs.

### 2.3 Commands (0.147.0 `--help` and [run])

```bash
codex plugin marketplace add owner/repo [--ref REF] [--sparse PATH] [--json]   # or ./local/dir
codex plugin add tokwisp@tokwisp [--json]        # PLUGIN@MARKETPLACE; same form for `remove`
codex plugin list [--available] [--marketplace NAME] [--json]
codex plugin marketplace list | upgrade [NAME] | remove NAME
```

Installed copy: `$CODEX_HOME/plugins/cache/<marketplace>/<plugin>/<version>/`. Config written by those commands [run]:

```toml
[marketplaces.tokwisp]
last_updated = "2026-12-27T10:31:07Z"
source_type = "local"            # or "git"
source = "/abs/path"
[plugins."tokwisp@tokwisp"]
enabled = true
```

The docs say local plugins are cached under version `local`; the 0.147.0 CLI used the manifest version `0.1.0`. Read `installedPath` from the `--json` output instead of building the path.

## 3. Skills

| Scope | Path |
| --- | --- |
| Repo | `.agents/skills/<name>/SKILL.md`, every directory from cwd up to the repo root |
| Repo (source only) | `.codex/skills/` in a project config layer |
| User | `~/.agents/skills/<name>/SKILL.md` |
| User, **deprecated** | `$CODEX_HOME/skills` (`~/.codex/skills`), kept for compatibility |
| Admin | `/etc/codex/skills` |
| Plugin | `<plugin>/skills/<name>/SKILL.md` |

Sources: [doc: skills]; deprecation comment in S147`ext/skills/src/host_roots.rs`. Symlinked skill folders are followed. Same-name skills are not merged, so installing both the plugin and a user skill shows it twice.

Required front matter: `name` and `description`.

- **Since 0.176.0 the model's initial list omits descriptions** and shows only names and locations (`features.omit_skill_descriptions`, default true). Implicit use depends on the **name**, so make names say what they do. [doc: skills]
- The list is limited to 2% of the context window (`skills.max_context_tokens`, max 10000). [doc: skills]
- Optional `agents/openai.yaml`: `policy.allow_implicit_invocation: false` limits it to explicit `$name` use.
- Turn one off: `[[skills.config]]` with `path` or `name`, and `enabled = false`.

## 4. MCP in `config.toml`

`codex mcp add tokwisp --env TW_X=1 -- tokwisp mcp` wrote exactly [run]:

```toml
[mcp_servers.tokwisp]
command = "tokwisp"
args = ["mcp"]
[mcp_servers.tokwisp.env]
TW_X = "1"
```

Keys useful for a stdio server (config reference; S180`config/src/mcp_types.rs`):

| Key | Meaning |
| --- | --- |
| `command`, `args`, `env`, `env_vars`, `cwd` | launch |
| `enabled`, `required` | with `required = true`, `codex exec` fails if the server fails |
| `startup_timeout_sec`, `tool_timeout_sec` | docs: 10 s and 60 s; source constants in **both** versions: 30 s and 300 s. Set them if it matters |
| `enabled_tools`, `disabled_tools` | allow list, then deny list |
| `default_tools_approval_mode` | `auto`, `prompt`, `writes`, `approve` |
| `[mcp_servers.<id>.tools.<tool>] approval_mode` | per tool |
| `[mcp_servers.<id>.tools.<tool>] output_token_limit` | per-tool output budget; **absent in 0.147** (`McpServerToolConfig` has only `approval_mode`) |
| `supports_parallel_tool_calls` | default false |
| `omit_tools_from` | any of `direct`, `deferred`, `code_mode`; keeps tools off that surface |
| `tool_input_schema_max_bytes` | 0.180; larger schemas are compacted, default 5000 bytes |

- HTTP servers: `url`, `bearer_token_env_var`, `http_headers`, `env_http_headers`.
- Plugin server policy goes under `[plugins."tokwisp@tokwisp".mcp_servers.tokwisp]` with the same `enabled`, `enabled_tools` and approval keys. The docs example uses the short key `"my-plugin"`; the config reference uses `plugin@marketplace`.
- MCP results shown to the model start with `Wall time: N seconds\nOutput:` (S180`core/src/tools/context.rs`).
- Keep the tool count and schemas small. How each surface counts them in tokens was not measured.

## 5. AGENTS.md

- Global: first non-empty of `~/.codex/AGENTS.override.md`, `~/.codex/AGENTS.md`.
- Project: from project root down to cwd, at most one file per directory: `AGENTS.override.md`, then `AGENTS.md`, then `project_doc_fallback_filenames`.
- Joined root-first; later files take priority. Total cap `project_doc_max_bytes`, 32 KiB by default. Read once per run or session. [doc: AGENTS.md]
- An existing `AGENTS.override.md` hides an edited `AGENTS.md` in the same directory: `doctor` should check for it.

## 6. Status line

Both versions, built-in items only (`status_line` in `config/src/types.rs`; IDs in S180`tui/src/bottom_pane/status_line_setup.rs`):

```toml
[tui]
status_line = ["model-with-reasoning", "current-dir", "context-used", "used-tokens", "total-input-tokens", "total-output-tokens"]
```

Other token-related IDs: `context-remaining`, `context-window-size`, `five-hour-limit`, `weekly-limit`; `thread-credits` and `estimated-thread-cost` are for Enterprise workspaces (0.180). There is no shell-command status line like Claude Code's.

0.180.0 adds an MCP provider, feature `tui_extensions_statusline`, stable and on by default. It is absent from the 0.147 feature list and from the config reference page. The contract is in the bundled skill S180`skills/src/assets/samples/create-statusline/SKILL.md`:
1. One tool in `tools/list` carries exactly one entry: `"_meta":{"openai/ui":{"entrypoints":[{"type":"statusline","resourceUri":"ui://tokwisp/footer"}]}}`.
2. Codex calls `resources/read` on that URI. The snapshot is in `params._meta["com.openai/codex-statusline-state"]`: `thread.id`, `thread.model`, `thread.workspace.cwd`, `thread.usage.context.{context_window_size,used_tokens,used_percentage}`, `thread.usage.total.{total_input_tokens,cache_read_input_tokens,cache_write_input_tokens,other_input_tokens,output_tokens}`, `account.rate_limits[]`.
3. Reply with one text resource, MIME `application/json`, whose text is a JSON UI tree. A plain JSON string is valid: `"tw saved 12k"`. `null` clears the footer.
4. Limits: 64 KiB JSON, 16 KiB leaf text, 256 nodes, depth 16, 5 s deadline, refresh about every second. An unsupported element or property rejects the whole response; an invalid response stops the reader until the user reselects the provider.
5. The user selects it in `/statusline`, saved as (key names from S180`config/src/types.rs`):

```toml
[tui]
status_line_provider = { server = "tokwisp", tool = "savings" }
```

## 7. Rollout files and `token_count`

- Path: `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-YYYY-MM-DDThh-mm-ss-<thread-uuid>.jsonl`, **local** time [run]; S147`rollout/src/recorder.rs`.
- 0.180: reverted threads add `_<rollout-id>` after the thread ID (S180`rollout/src/rollout_file_name.rs`).
- `.jsonl.zst` files may exist: compression of rollouts older than 7 days sits behind `local_thread_store_compression`, off by default in both versions. Skip or support them, but do not crash.
- `codex exec --ephemeral` writes no rollout (flag shown in docs). Archived threads: `$CODEX_HOME/archived_sessions` (constant in S147`rollout/src/lib.rs`).

Each line: `{"timestamp","type","payload"}`, with optional `ordinal`. `type` values in 0.147: `session_meta`, `response_item`, `inter_agent_communication`, `inter_agent_communication_metadata`, `compacted`, `turn_context`, `world_state`, `event_msg`. 0.180 adds `token_usage_record`, `dynamic_tools_updated`, `retained_context`, `security_risk_score`, `realtime_item` (S180`history/src/rollout_payload.rs`).

`token_count` [run, 0.147.0]:

```json
{"timestamp":"2026-12-27T10:31:32.330Z","type":"event_msg","payload":{"type":"token_count",
 "info":{"total_token_usage":{"input_tokens":200,"cached_input_tokens":80,"cache_write_input_tokens":0,"output_tokens":20,"reasoning_output_tokens":6,"total_tokens":220},
         "last_token_usage":{"input_tokens":100,"cached_input_tokens":40,"cache_write_input_tokens":0,"output_tokens":10,"reasoning_output_tokens":3,"total_tokens":110},
         "model_context_window":258400},
 "rate_limits":{"limit_id":"codex","primary":null,"secondary":null,"credits":null,"plan_type":null}}}
```

Rules for the parser:
- `total_token_usage` is cumulative for the thread, `last_token_usage` is the latest request. Sum the **per-field increases** between totals, with a negative difference counted as 0 (what 0.180 `codex exec` does). The last total alone is right only if no reset happened. Do not blindly sum `last_token_usage`.
- `info` may be `null`. `rate_limits` may be `null`. `primary`/`secondary` = `{used_percent, window_minutes, resets_at}` (unix seconds).
- `cached_input_tokens` is part of `input_tokens`, and `reasoning_output_tokens` part of `output_tokens`: in the run the mock returned total 110 = 100 + 10. Whether real `cache_write_input_tokens` is also inside `input_tokens` is UNCONFIRMED.
- Some entries are **synthetic**: `fill_to_context_window` writes an event with every field 0 except `total_tokens` (S180`protocol/src/protocol.rs`). `input_tokens` and the other parts drop to 0 while `total_tokens` **jumps up** to the context window, so never compute usage from `total_tokens`: add the parts. Treat a decrease in a part as a reset.
- `cache_write_input_tokens` is missing in older files: default 0.
- The event has no model name. Take it from the latest `turn_context.payload.model`.
- `session_meta.payload`: `id`, `session_id`, `cwd`, `originator` (`codex_exec`), `cli_version`, `source`, `model_provider`, and `parent_thread_id` / `forked_from_id` when set. How much parent history a forked file repeats was not tested, so guard against double counting.

0.180 `token_usage_record.payload` is cleaner, one per completed response: `thread_id`, `turn_id`, `session_id`, `root_turn_id`, `response_id`, `model`, `usage`, `turn_token_usage`, `thread_token_usage`. `model` can be missing. **Prefer it and deduplicate by `response_id`; fall back to `token_count`. Never add the two for the same request.** The source calls it best-effort, and a thread started on an older version and resumed later may hold older turns with `token_count` only (inference), so choose per turn, not per file.

## 8. Output truncation and the sandbox

- Every model in both bundled catalogs has a 10,000 limit in tokens, except 0.147 `gpt-5.2` (10,000 bytes) (`models-manager/models.json`).
- Override: top-level `tool_output_token_limit = 6000`. It replaces the model's limit (S180`models-manager/src/model_info.rs`). TokWisp may suggest it but should not write it silently.
- The model can pass a smaller `max_output_tokens` per call (default 10,000). Raw collection is capped at 1 MiB (S180`core/src/unified_exec/mod.rs`).
- Token counts here are estimates of about 4 bytes per token (constants in the same file).
- Truncated text begins `Warning: truncated output (original token count: N)`, then `Total output lines: N`, then head and tail with `…N tokens truncated…` in the middle (S180`utils/output-truncation/src/lib.rs`) [run]. When the 1 MiB capture cap was also hit, an omission marker replaces the `Total output lines` line (S180`core/src/unified_exec/output.rs`). Match only the first line.
- Direct call result format: `Chunk ID`, `Wall time`, `Process exited with code N`, `Original token count`, `Output:` lines [run].
- Code mode: `tools.exec_command` returns `{chunk_id, wall_time_seconds, exit_code, original_token_count, output}`. With no `max_output_tokens`, `output` is **not** cut to 10,000 tokens; the outer `exec` result is, by default. The script may filter it before the model sees anything, so compressed output must stay readable to JS that expects normal text, and "tokens saved" is an upper estimate.

Sandbox, which matters for TokWisp's storage:
- In `workspace-write` the default writable places are the workspace, `/tmp` and `$TMPDIR`; more come from `sandbox_workspace_write.writable_roots`. Network is off by default. [doc: advanced config]
- `.git/`, `.agents/`, `.codex/`, `.aws/` can stay read-only inside the workspace. [doc: advanced config]
- So a rewritten `tw run -- ...` **cannot write to `~/.tokwisp` or similar**. Confirmed on macOS, 0.147.0 [run]: writing in `$HOME` and `.git/` gave `Operation not permitted`; workspace, `/tmp` and `$TMPDIR` worked. The command sees `CODEX_SANDBOX=seatbelt` and `CODEX_SANDBOX_NETWORK_DISABLED=1`. `tw` must treat storage failure as non-fatal and still print output and keep the exit code. Options: write recovery files under `$TMPDIR`; record stats from hooks, which run outside the command sandbox; or offer an opt-in `writable_roots` entry.

## 9. `codex exec --json`

`codex exec --json "task"` prints JSON lines. Events: `thread.started` (`thread_id`), `turn.started`, `item.started`, `item.updated`, `item.completed`, `turn.completed` (`usage`), `turn.failed` (`error.message`), `error` (`message`). (S147`exec/src/exec_events.rs`)

```json
{"type":"item.completed","item":{"id":"item_3","type":"command_execution","command":"/bin/zsh -lc 'echo REWRITTEN'","aggregated_output":"REWRITTEN\n","exit_code":0,"status":"completed"}}
{"type":"turn.completed","usage":{"input_tokens":400,"cached_input_tokens":160,"cache_write_input_tokens":0,"output_tokens":40,"reasoning_output_tokens":12}}
```

- `usage` covered all 4 requests of the run (4 x 100 input) [run]. There is no `total_tokens` and no cost or model field.
- **Semantics differ by version.** 0.147 prints the thread's cumulative total (`usage_from_last_total`); 0.180 adds up increases during the run, so a reset at compaction is not lost (S180`exec/src/event_processor_with_jsonl_output.rs`). Benchmark with fresh threads, one turn each; resumed threads were not tested.
- `command` shows the rewritten command; `aggregated_output` shows real output even when PostToolUse replaced it for the model [run]. Do not measure savings from `aggregated_output`.
- Item types: `agent_message`, `reasoning`, `command_execution`, `file_change`, `mcp_tool_call`, `collab_tool_call`, `web_search`, `todo_list`, `error`; 0.180 adds `tool_call`, `function_call_output`, `hook_prompt`, `sub_agent_activity`.
- Non-fatal warnings arrive as `item.completed` with `item.type:"error"`; they do not mean the turn failed [run].

## 10. Decisions for TokWisp

1. **PreToolUse on `Bash` rewrites to `tw run -- ...`.** No PostToolUse compression by default.
2. Hook program: ignore unknown stdin fields, print nothing when unchanged, print only the keys in 1.5, exit 0 on internal errors. Use `timeout: 5` and an absolute binary path (or `${PLUGIN_ROOT}`): the hook shell is non-login.
3. **Rewrite only allow-listed commands** (1.5: wrapping bypasses `rm -f` and `rules` checks). Also skip when the command already starts with `tw`/`tokwisp`, and when safe quoting is not certain (pipes, heredocs, compound commands).
4. Ship `.codex-plugin/plugin.json` + `hooks/hooks.json` + `.mcp.json` + `skills/` with an own marketplace at `.agents/plugins/marketplace.json`.
5. Install the plugin **or** user hooks, never both: duplicate hooks run twice.
6. Installer ends with "open `/hooks` and trust TokWisp"; `doctor` reads `trustStatus` through `codex app-server` `hooks/list`. Never write trust hashes.
7. Keep hook definitions fixed across releases to limit re-approval. On 0.180 plugin content changes still require it.
8. User skills go to `~/.agents/skills`, not `~/.codex/skills`, with task-describing names.
9. Usage reader: `token_usage_record` first, else `token_count`; handle null, resets, `.zst`, and `CODEX_HOME`.
10. Status line: built-in items on older versions; optional MCP footer when the server sees Codex 0.180 or later. The first version that shipped it was not determined.
11. Storage inside the sandbox must fail softly.

## 11. UNCONFIRMED or not tested

- No behaviour was run on 0.180.0.
- The interactive `/hooks` screen, and approval prompts for rewritten commands were not exercised. `rules` matching was tested on 0.147.0 only (1.5).
- `additionalContext`, spilling, `PreCompact`, MCP hooks and the MCP footer were not run; they come from docs and source.
- Bundled model catalogs can be refreshed from the server, so the live `tool_mode` or limits may differ.
- Windows behaviour is from source only.
- First release that added `Interrupt`, `PreModelRequest`, `mcp_tool` hooks, `token_usage_record` and the MCP footer: somewhere after 0.147.0 and by 0.180.0.

## 12. Fact check

2026-12-27, independent second pass. Both source trees were compared file by file with GitHub's tag trees (identical), the official docs were fetched again, and new tests ran on local 0.147.0 with a mock server and throwaway `CODEX_HOME` folders (no paid calls).

Changed:
- **Hook shell**: non-login `<shell> -c`, not `$SHELL -lc` (1.6).
- **Policy bypass**: "no evidence" was wrong. Wrapping got past the `rm -f` check and a `forbidden` rule; allow list now required (0, 1.5, 10).
- **`cwd` on stdin** differs between 0.147 and 0.180 (1.4).
- **Bad hook output**: non-JSON text is ignored silently; only malformed JSON counts as a failure (1.5).
- **Usage maths**: the last total is wrong after a reset, and `total_tokens` can jump without real usage (7).
- **Sandbox**: home folder write denial is now confirmed on macOS (8).
- Added: plugin fingerprint on each run, parse errors in `warnings`, forced review after a rewrite on 0.180, truncation header variant, footer limits.

Confirmed again by a test: rewrite in direct and code mode, last finisher wins, fail-open cases, silent skip of untrusted hooks in `codex exec`, whole-file failure for `$schema` and `mcp_tool`, `hooks/list`, plugin and marketplace install, truncation header. PostToolUse replacement was confirmed from docs and source, not run again. Nothing was run on 0.180.0 or on Windows.
