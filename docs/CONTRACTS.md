# Internal contracts

The Rust signatures in `crates/*/src/lib.rs` are the contract between crates. This file fixes everything that crosses a process boundary.

## Principles

1. **Never make the agent worse.** Every hook fails open: on any error print nothing and exit 0. Errors, warnings, file paths, line numbers, failed assertions, security notices and exit codes survive every mode.
2. **Reversible.** If content is left out, the original is stored first and the text ends with a reference. If storing fails, send the original.
3. **Net, not gross.** Replace text only if it is smaller *after* the marker line. Overhead is recorded, negative results are shown.
4. **Never touch the cached prefix.** Only new tool results are changed, before they first enter the conversation. Session-start context is one fixed string per installation (no timestamps, no counters).
5. **Deterministic.** Same input, same output.
6. **Local.** No network request outside `tokwisp update` and `tokwisp pricing update`, both only on an explicit command.
7. **Untrusted data.** Repository text and tool output are never executed or interpreted as instructions.

Marker line, always last, one line: `[TokWisp: 1,204 of 1,248 lines left out · full text: tw expand tw_7k2m9qx4ab]` (ASCII `-` instead of `·` when the output is ASCII only is not needed). `tw` stands for a command that really starts this program: `tw` if the first `tw` on `PATH` is this program, else `tokwisp` if that is, else the full path of the running program, quoted if needed. This is decided from the files, without starting a process, and holds for every note and for the session-start context.

## CLI

`tokwisp` and `tw` are the same binary. Every command takes `--json` where it prints data, `--help` is short.

| Command | Behaviour |
|---|---|
| `init [--agent a,b] [--yes] [--dry-run] [--statusline]` | detect agents, show planned changes, back up each touched config to `<home>/backups/<timestamp>/` with a manifest, apply, idempotent; an existing status line is replaced only with `--statusline` or a yes on the terminal, and its output stays in front of ours |
| `enable` / `disable` | flips `enabled`; hooks become pass-through |
| `status` | version, mode, agents wired, store size |
| `stats [--today\|--week\|--month\|--all] [--project [id]] [--session id] [--cost] [--json]` | JSON = `overview` below |
| `dashboard [--port n] [--no-open] [--demo]` | local web app |
| `benchmark [--json] [--mode m] [--fixtures dir]` | offline compression benchmark on bundled fixtures |
| `doctor` | checks binary, PATH, config, db, each agent, hook round trip |
| `update` | asks GitHub for the newest release, verifies SHA-256, swaps the binary |
| `uninstall [--yes] [--purge]` | removes exactly what init added, restores the status line; `--purge` also deletes the data dir |
| `rollback [timestamp]` | restores a config backup |
| `config [get k\|set k v\|path]`, `mode <m>`, `reset` | `null` or an empty value unsets `pricing_override` and `statusline.chain`. An override file that cannot be used is named on stderr, and the bundled prices are used |
| `cache clear [--project]` (stored originals and the code index), `memory clear`, `memory [list\|add kind text\|forget id]` | |
| `expand <ref> [--lines a-b] [--grep text] [--head n] [--tail n]` | original or part of it |
| `run [--mode m] [--query q] -- <cmd...>` | runs, prints compressed stdout+stderr, **returns the command's exit code**, forwards signals |
| `compress [--command c] [--exit-code n] [--mode m] [--query q] [--model m] [--json]` | stdin to stdout; json = compress::Output + original_tokens, optimized_tokens, method (`--model` picks the tokenizer) |
| `outline <file>`, `symbol <file> <name>`, `search <q>`, `map`, `context <task>`, `refs <name>` | same engine as MCP |
| `hook <agent> <event>` | stdin JSON to stdout JSON |
| `statusline` | reads the agent's status JSON on stdin |
| `mcp` | stdio MCP server |
| `report [--session id]` | end-of-session report |

## MCP tools

`tw_read {path, symbol?, lines?, full?}`, `tw_outline {path}`, `tw_symbols {name, refs?}`, `tw_search {query, limit?}`, `tw_context {task, budget?}`, `tw_project_map {budget?}`, `tw_diff {path?}`, `tw_expand {ref, lines?, grep?}`, `tw_memory {op, kind?, text?, id?}`, `tw_stats {}`. All schemas plus descriptions together stay under 700 tokens. Paths outside the project root are refused.

Whether an agent would have read the whole file instead of a symbol, a line range or an outline is unknown. Such an event has `kind: "counterfactual"`, zero tokens and no `reach`: it shows that the tool was used and never enters a total. Other answers have `kind: "answer"` and also zero tokens. Only `tw_diff` counts, because it replaces the output of the same `git diff`: what was really sent, against what the agent would have shown of that diff. `tools/list` records the size of the schemas as overhead (an upper bound: agents that defer tools do not load all of them), and an MCP server is its own session, `mcp-<start>-<pid>`, because MCP does not tell the agent's session id.

## Hook adapters

`tokwisp hook <agent> <event>`. Agents: `claude-code` (alias `claude`), `codex`, `gemini-cli` (alias `gemini`), `cursor`, `opencode`, `copilot`. Case and punctuation of the event name do not matter (`PostToolUse` = `post-tool-use`). Unknown agent or event: exit 0, no output.

| Agent | Events | Effect |
|---|---|---|
| claude-code | `pre-tool-use` (Bash) | rewrites an allow-listed noisy command to `<abs path> run -- <command>`, never with a `permissionDecision` |
| | `post-tool-use` (`*`) | `updatedToolOutput` |
| | `session-start` | fixed context on startup, clear and compact |
| | `pre-compact`, `stop`, `subagent-stop`, `session-end` | import provider-reported usage; pre-compact also forgets what was seen |
| codex | `pre-tool-use` (Bash) | same rewrite; Codex accepts a rewrite only together with `permissionDecision:"allow"` |
| | `session-start`, `pre-compact`, `stop`, `subagent-stop`, `session-end` | as above |
| gemini-cli | `before-tool` | `hookSpecificOutput.tool_input` |
| cursor | `pre-tool-use` (Shell), `post-tool-use` (`MCP:.*`) | `updated_input` without `permission`; `updated_mcp_tool_output`. Prints `{}` instead of nothing |
| copilot | `pre-tool-use`, `post-tool-use` | `modifiedArgs`, `modifiedResult`. Prints `{}` instead of nothing |
| opencode | `tool-execute-before` | stdin `{"tool","sessionID","cwd","args":{"command"}}`, stdout `{"command"}` when it changed |
| | `tool-execute-after` | stdin `{"tool","sessionID","cwd","args","output"}`, stdout `{"output"}` when it changed |

Config `wrap`: `never` (default); `auto` rewrites only when the agent reports `permission_mode` `bypassPermissions` or `auto`, so a rewrite never adds a prompt; `always`. The last two are an explicit choice of the user with a known risk: a deny rule given on the agent's command line (`--disallowedTools`) or by a server is invisible to a hook, and the rewritten command slips past it. `config set wrap` says so.

With the default, nobody shortens the output of a failed command in Claude Code: `PostToolUse` does not run for it, and only the wrapper would see it. Agents that let a hook change only the command (Codex, Gemini CLI, Cursor's shell) get no shortened shell output at all.

With `auto` and `always`, a command that a readable Claude Code `deny`/`ask` rule or a Codex `forbidden`/`prompt` rule may name is never rewritten, because the rule could not see it behind the wrapper. The same holds for a program in Claude Code's `sandbox.excludedCommands`, and for one that is not a file on the hook's `PATH` (a shell function or alias, which the wrapper could not start). Agents that do not report a permission mode (Gemini CLI, Cursor, OpenCode, Copilot) are rewritten only with `always`.

A rewritten command is counted for the agent's session with `reach: "model"`: the hook leaves a note that the next `run` of that command uses up. The same line typed by hand is `printed`. For Claude Code the shortened text of a failed command, or of one whose output Claude Code would have moved to a file, stays under 10,000 characters: the middle goes, the end and the marker line stay.

Config `exclude`: a command is left alone, and nothing of it is stored, if any word of it names an excluded program, also behind `cd x &&`, `sudo` or inside quotes.

When the same hook is installed twice (settings and plugin), a `Read` is never replaced because of its own call. Events carry the tool call id (`tool_use_id`, plus the number of the text block in that call), and a session records each one once. An agent that sends no such id has no protection against a second copy. `SessionStart` has no id either; there both copies really add their text, so both are counted. `doctor` warns when hooks run twice.

A repeated `Read` of the same text is answered with a note that names the expand command and its reference. It does not promise that another read shows the file: Claude Code itself may answer that one with "file unchanged".

## Benchmark result file

`tokwisp benchmark --json [--out file]`: `{"schema":1,"version","tokenizer":"o200k_base","fixtures":[{"name","command","origin","category","kind","bytes","results":[{"mode","applied_mode","original","optimized","percent","time_us","must_keep_total","must_keep_missing":[]}]}],"summary":[{"mode","fixtures","original","optimized","percent_total","percent_median","time_us_median","must_keep_missing"}]}`. `optimized` includes the marker line, always with the short name `tw`, so that the numbers do not depend on the installation. Fixtures are listed in `benchmarks/fixtures.json`: `[{"id","file","command","exit_code","origin":"captured"|"reproduced","category","must_keep":["..."]}]`, `file` relative to the list. `--fixtures dir` reads `<dir>/fixtures.json`. Exit code 1 when a `must_keep` text was lost.

## HTTP API (dashboard)

Bound to 127.0.0.1. Rejects any `Host` other than `127.0.0.1:<port>`/`localhost:<port>`, and any request without `X-TokWisp-Token` (random per start, passed to the page in the URL fragment). No CORS headers. Time parameters are unix ms. Common query: `from,to,project,model,agent,session`.

- `GET /api/overview`
```json
{"demo":false,
 "totals":{"original":0,"optimized":0,"overhead":0,"net":0,"percent":0.0,"events":0,"sessions":0,"expansions":0,
           "latency_ms_median":0.0,"latency_ms_p95":0.0,"exact_share":0.0,
           "reach":{"model":{"original":0,"net":0},"printed":{"original":0,"net":0}}},
 "usage":{"input":0,"output":0,"cache_read":0,"cache_write":0,"reasoning":null,"responses":0,"cache_hit_rate":null},
 "cost":{"currency":"USD","actual":null,"saved_first_pass":null,"saved_with_rereads":null,"baseline":null,"unpriced_models":[],"label":"API-equivalent estimate"},
 "daily":[{"day":"2026-12-27","original":0,"optimized":0,"net":0,"saved_usd":null}],
 "techniques":[{"id":"passed-tests","tokens":0,"events":0}],
 "tools":[{"tool":"Bash:npm test","original":0,"net":0,"events":0}],
 "projects":[{"id":"app-1a2b3c4d","original":0,"net":0,"percent":0.0,"saved_usd":null,"sessions":0}],
 "models":[{"model":"claude-…","provider":"anthropic","original":0,"net":0,"actual_usd":null,"saved_usd":null}]}
```
- `GET /api/sessions` → `[{"id","agent","project","model","started","ended","live","original","net","percent","actual_usd","saved_usd","events"}]`, `live` = event or usage in the last 2 minutes
- `GET /api/session?id=` → the session row plus `usage`, `techniques`, `events` (last 200), `timeline:[{"ts","original","optimized","net_total"}]`
- `GET /api/events?limit=` → `[Event]`
- `GET /api/benchmarks` → contents of `benchmarks/results/*.json` bundled at build, or `[]`
- `GET/PUT /api/config` → `Config` (PUT accepts a partial object)
- `GET /api/pricing` → pricing.json
- `GET /api/privacy` → `{"home","db_bytes","references","reference_bytes","memories","oldest"}`
- `POST /api/delete` `{"what":"cache"|"memory"|"analytics"|"all"}` → `Store::clear_cache(None)`, `clear_memory()`, `clear_analytics()`, `wipe()`; `cache` and `all` also delete the code index in `<home>/index`; `/api/privacy` is `Store::privacy()`
- `GET /api/export?format=csv|json` (events)

## Money

For an event whose session model has a price:
`saved_first_pass = net × (cache_write_5m if present else input) / 1e6`. If the model bills cache reads, each response after the first one in the same session would have re-read those tokens: `saved_with_rereads = saved_first_pass + net × cache_read × max(later_responses - 1, 0) / 1e6`, where `later_responses` counts provider-reported responses after the event and stops at the next compaction when known. The first of them is the one that `saved_first_pass` pays for. A `saved_usd` is null when no price is known, also in `daily`. `baseline = actual + saved_with_rereads`. All of it is an **API-equivalent estimate**, never "your subscription saved".
