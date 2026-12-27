# MCP, Agent Skills and npm binary shipping: implementation notes
Checked 2026-12-27. Every fact carries a source tag, resolved in the "Sources" table at the end.
`[LOCAL]` = observed on this Mac with isolated config folders (method in 1.10). `[INFERENCE]` = my reasoning, not a quoted fact.
Anything not confirmed is marked UNCONFIRMED and repeated in section 5.
## 0. Decisions these notes imply
1. **Write a dual-era MCP server.** The latest stable spec (2026-07-28) removed the `initialize` handshake, but the installed Claude Code 2.1.280 and Codex 0.147.0 still open with `initialize`. A server that only speaks the new revision fails in both today. [LOCAL]
2. Support `2026-07-28` (stateless) and legacy `2025-11-25` + `2025-06-18`. The same `tools/list` and `tools/call` code serves both; the new era only adds envelope fields.
3. Declare `"capabilities": {"tools": {}}` only. No `listChanged`, resources, prompts, logging, sampling or roots.
4. Never keep per-connection state. A handle to stored output is an ordinary string argument.
5. Keep `instructions` and each tool description under 4,096 characters, with key words first (Claude Code cuts there).
6. One skill folder `skills/tokwisp/SKILL.md`, using only the six spec frontmatter fields; Claude-only fields fail the reference validator.
7. npm: main package `tokwisp` + `@tokwisp/<os>-<cpu>` optionalDependencies, small JS launcher, **no postinstall** (npm 12 blocks dependency install scripts by default).
8. Bins `tokwisp` and `tw` both live in the `tokwisp` package. The npm *package* name `tw` is taken.
## 1. Model Context Protocol
### 1.1 Revisions
| Revision | Status | Era | Notes |
| --- | --- | --- | --- |
| `2026-07-28` | Latest stable; GitHub release 2026-07-28, not a prerelease [M1][M2] | modern | no handshake, per-request `_meta` |
| `2025-11-25` | Previous stable [M1] | legacy | `initialize` handshake |
| `2025-06-18` | Older [M1] | legacy | adds `structuredContent`, `outputSchema`; removes JSON-RPC batching [M13][M12] |
| `2025-03-26` | Older [M1] | legacy | adds `ToolAnnotations`; schema has batch types [M13] |
| `2024-11-05` | Older [M1] | legacy | no annotations, no `structuredContent` [M13] |

`schema.ts` is the source of truth; `schema.json` is generated from it [M3]. `docs/specification/draft` also exists; ignore it.
### 1.2 What changed in 2026-07-28 (only what affects a stdio tool server) [M4]
- `initialize` / `notifications/initialized` removed. Each request carries version and client capabilities in `params._meta`.
- `server/discover` added; servers **MUST** implement it.
- Every result has a required `resultType`: `"complete"` or `"input_required"`.
- `ttlMs` and `cacheScope` required on `server/discover` and `tools/list` results (also on prompt and resource list/read results).
- `ping`, `logging/setLevel`, `notifications/roots/list_changed` removed.
- Server-to-client requests removed; replaced by returning an `InputRequiredResult`.
- `subscriptions/listen` replaces the old change-notification channel.
- Tasks moved out of core into extension `io.modelcontextprotocol/tasks`. `Tool.execution.taskSupport` exists only in the 2025-11-25 schema.
- `structuredContent` may be any JSON value (was an object); `outputSchema` root no longer has to be `type: "object"`.
- Servers SHOULD return tools in a deterministic order (helps prompt-cache hits).
- Roots, Sampling and Logging are deprecated. Log to stderr.
- New spec error codes `-32020` to `-32022`.
### 1.3 stdio framing [M5] (same framing rules in 2025-11-25 [M9])
- Client starts the server as a subprocess. Server reads stdin, writes stdout.
- One JSON-RPC message per line, newline-delimited. A message **MUST NOT** contain an embedded newline. There is no `Content-Length` header.
- stdout **MUST NOT** carry anything except valid MCP messages. stderr is free for UTF-8 logs.
- 2026-07-28: the server **MUST NOT** write JSON-RPC *requests* to stdout, and the client **MUST NOT** write *responses* to stdin.
- Exit promptly on stdin EOF. That is the main shutdown signal and the only portable one. There is no shutdown message.
- Clients may then escalate to SIGTERM and SIGKILL (POSIX) or `TerminateProcess` (Windows).

Rust note [INFERENCE]: `serde_json::to_string` escapes newlines inside strings, so one `writeln!` plus `flush()` per message satisfies the framing. Never use `println!` for logs in MCP mode.
### 1.4 JSON-RPC rules [M3]
- `id` is a string or integer, never `null`. Echo it with the same type.
- A notification has no `id`; never respond to it.
- `id` may be omitted on an error response only when it could not be read (parse error).
- No batching. An array on a line is not a valid message in 2025-06-18 and later [M12]; answer `-32600` [INFERENCE].
### 1.5 Modern era (2026-07-28)
Required `_meta` on every client request [M3]:

| `params._meta` key | Type | Required |
| --- | --- | --- |
| `io.modelcontextprotocol/protocolVersion` | string | yes |
| `io.modelcontextprotocol/clientCapabilities` | object | yes |
| `io.modelcontextprotocol/clientInfo` | `{name, version, ...}` | no (client SHOULD) |
| `io.modelcontextprotocol/logLevel` | string | no |

A request missing a required field is malformed: the server **MUST** reject it with `-32602` [M3]. Each result SHOULD carry `_meta["io.modelcontextprotocol/serverInfo"]` [M3].

`server/discover` [M6]:
```json
{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientInfo":{"name":"ExampleClient","version":"1.0.0"},"io.modelcontextprotocol/clientCapabilities":{}}}}
```
Response (pretty-printed here; one line on the wire):
```json
{"jsonrpc":"2.0","id":1,"result":{
  "resultType":"complete",
  "supportedVersions":["2026-07-28","2025-11-25","2025-06-18"],
  "capabilities":{"tools":{}},
  "instructions":"...",
  "ttlMs":3600000,
  "cacheScope":"public",
  "_meta":{"io.modelcontextprotocol/serverInfo":{"name":"tokwisp","version":"0.1.0"}}
}}
```
- Required in `DiscoverResult`: `resultType`, `supportedVersions`, `capabilities`, `ttlMs`, `cacheScope`. Optional: `instructions`, `_meta` [M7].
- `ttlMs` is a number, minimum 0; 0 means immediately stale. `cacheScope` is `"public"` or `"private"` [M7].
- Calling discover is optional for the client. The first message may be `tools/call` directly [M6].

Unsupported version: **MUST** return this [M8]. The spec's own example lists a legacy version in `supported`.
```json
{"jsonrpc":"2.0","id":1,"error":{"code":-32022,"message":"Unsupported protocol version","data":{"supported":["2026-07-28","2025-11-25"],"requested":"1900-01-01"}}}
```
### 1.6 Legacy era: `initialize` (2025-11-25 and earlier) [M10]
```json
{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"claude-code","version":"2.1.280"}}}
{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"tokwisp","version":"0.1.0"},"instructions":"..."}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
```
Negotiation: if the server supports `params.protocolVersion` it **MUST** answer with the same string. Otherwise it **MUST** answer with another version it supports, SHOULD be its latest. The client disconnects if it cannot use that. An unknown version is not an error here.

- For tokwisp, "latest" in an `initialize` answer means the latest *legacy* version, `2025-11-25`, because 2026-07-28 has no `initialize` [INFERENCE].
- `InitializeResult` required: `protocolVersion`, `capabilities`, `serverInfo`; optional `instructions` [M11].
- Legacy has `ping`: answer `{"result":{}}`. The client may send it before `initialize` completes [M10].
### 1.7 Era detection for a dual-era server [M8]
- Request with modern per-request `_meta`: serve statelessly under 2026-07-28.
- `initialize`: legacy semantics for this stdio process.
- Both may run at the same time in one process.

A dual-era *client* probes with `server/discover`. A `DiscoverResult` or a recognized modern error means modern; any other error or a timeout means legacy, and it falls back to `initialize` [M5]. The spec does not require the server to remember the era, so checking each request for the `io.modelcontextprotocol/protocolVersion` key is enough [INFERENCE].
### 1.8 `tools/list` and `tools/call`
`Tool` fields [M7] (camelCase, exact):

| Field | Required | Notes |
| --- | --- | --- |
| `name` | yes | SHOULD be 1-128 chars from `A-Za-z0-9_-.`, case-sensitive, unique in the server [M14] |
| `title` | no | display name; precedence `title`, `annotations.title`, `name` |
| `description` | no | hint for the model |
| `inputSchema` | yes | must have `"type":"object"` at root; default dialect JSON Schema 2020-12 |
| `outputSchema` | no | 2025-11-25 and 2025-06-18: root must be `type:"object"`. If present, `structuredContent` **MUST** conform |
| `annotations` | no | see below |
| `icons`, `_meta` | no | |

No parameters: use `{"type":"object","additionalProperties":false}` (recommended) [M14].

`annotations` (all are hints; clients must treat them as untrusted unless the server is trusted) [M7][M14]:

| Field | Default | Meaning |
| --- | --- | --- |
| `title` | none | display title |
| `readOnlyHint` | `false` | does not modify its environment |
| `destructiveHint` | `true` | may destroy; meaningful only when not read-only |
| `idempotentHint` | `false` | repeating has no extra effect; meaningful only when not read-only |
| `openWorldHint` | `true` | touches external entities |

Defaults are pessimistic, so set them explicitly. Claude Code runs calls to `readOnlyHint: true` tools in parallel with other read-only calls [C1]. A tool that writes a cache file is a judgement call; a tool that runs commands is not read-only.

`tools/list` result, modern:
```json
{"jsonrpc":"2.0","id":2,"result":{
  "resultType":"complete",
  "tools":[{
    "name":"read_compact",
    "title":"Read compact",
    "description":"...",
    "inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false},
    "annotations":{"readOnlyHint":true,"openWorldHint":false}
  }],
  "ttlMs":3600000,"cacheScope":"public",
  "_meta":{"io.modelcontextprotocol/serverInfo":{"name":"tokwisp","version":"0.1.0"}}
}}
```
(`read_compact` is a placeholder name.) Legacy: the same without `resultType`, `ttlMs`, `cacheScope`. `params.cursor` and `nextCursor` do paging; with one page, omit `nextCursor`. An invalid cursor SHOULD give `-32602` [M15].

`tools/call` params: `name` (string, required), `arguments` (object, optional: treat a missing value as `{}`) [M7].
```json
{"jsonrpc":"2.0","id":3,"result":{"resultType":"complete","content":[{"type":"text","text":"..."}],"isError":false}}
```
- `content` is **required** and is an array. `isError` defaults to false. `structuredContent` is optional [M7].
- Block types: `text` {text}, `image` {data, mimeType}, `audio` {data, mimeType}, `resource_link` {uri, name, ...}, `resource` {resource} [M14].
- A tool returning `structuredContent` SHOULD also return the same JSON as a text block [M14]. That can put the data in the reply twice, so **tokwisp should return text only and declare no `outputSchema`** unless a caller needs it [INFERENCE].
### 1.9 Errors
| Situation | Reply | Source |
| --- | --- | --- |
| Line is not JSON | `-32700` | [M3] standard code |
| Not a valid request object | `-32600` | [M3] standard code |
| Unknown method | `-32601` | [M3] standard code |
| Unknown tool; malformed `tools/call`; missing modern `_meta` field | `-32602` | [M14][M3] |
| Server fault | `-32603` | [M3] standard code |
| Unsupported modern version | `-32022` + `data.supported`, `data.requested` | [M8] |
| Client capability missing | `-32021` + `data.requiredCapabilities` | [M3]; tokwisp needs none |
| Header mismatch (HTTP only) | `-32020` | [M3] |
| Bad argument value, file not found, command failed | normal **result** with `isError: true` and a helpful text | [M14] |

- Argument validation failures belong in `isError: true` so the model can correct itself [M14]; clarified in 2025-11-25 [M16].
- New implementations SHOULD NOT use `-32000` to `-32019`, and MUST NOT emit undefined codes in `-32020` to `-32099`. Custom codes go outside `-32768` to `-32000` [M3].
- 2026-07-28 implementations MUST NOT emit `-32002` or `-32042` [M3].

Cancellation, both eras: `{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3,"reason":"..."}}`. The server SHOULD stop and send nothing more for it; it MAY ignore the notice if the request is finished or cannot be cancelled [M17]. A single-threaded server that finishes each call before reading the next line sees the notice late, which the race rules allow [INFERENCE]. Tools that run long commands need a reader thread.
### 1.10 What installed clients really send [LOCAL]
Method: a logging stdio server in three modes, registered in throwaway `CLAUDE_CONFIG_DIR` and `CODEX_HOME` folders, then `claude mcp list` and `codex app-server` with `mcpServerStatus/list`. No model call; user config untouched.

| Client | First message | Version sent | Dual | Legacy-only | Modern-only |
| --- | --- | --- | --- | --- | --- |
| Claude Code 2.1.280 | `initialize` | `2025-11-25` | connected | connected | **failed** (`-32601: Method not found: initialize`) |
| Codex 0.147.0 | `initialize` | `2025-06-18` | tools listed | tools listed | **no tools, `serverInfo: null`** |

- Neither client sent `server/discover`.
- Claude Code sends `tools/list` with **no `params` key**. Treat `params` as optional.
- Codex sends `params._meta.progressToken` (a number) in legacy mode, so the presence of `_meta` alone does **not** mean modern. Test for the exact protocolVersion key.
- Codex's status call asked `resources/templates/list` and `resources/list` although only `tools` was declared. `-32601` was accepted and tools still loaded.

Claude Code docs [C1]: from v2.1.323 it uses only its v2 client runtime, asks stdio servers whether they support 2026-07-28, and uses it if so. `MCP_PROTOCOL_NEGOTIATION=auto|legacy` controls this; if unset it can skip asking a stdio server for 7 days. So the modern path will be used by newer installs and must be tested too.
### 1.11 `instructions` and output size in Claude Code [C1]
- Spec: guidance for the model, may go into the system prompt, should not repeat tool descriptions [M7].
- Server instructions load at session start even when tools are deferred by tool search.
- Cut at **4,096 characters** for instructions and for tools that load upfront; **16,384** for a tool loaded through tool search. Text after the cut is not seen. These are current-docs values; the limit in the local 2.1.280 is UNCONFIRMED.
- Output: warning above 10,000 tokens, default maximum 25,000 tokens (`MAX_MCP_OUTPUT_TOKENS`). Text longer than 50,000 characters is saved to a file. A tool can raise that with `_meta["anthropic/maxResultSizeChars"]`, ceiling 500,000. Tokwisp should stay far below and not set it.
- `_meta["anthropic/alwaysLoad"]` on a tool stops deferral. It costs context every session; leave it off by default.
### 1.12 Minimal hand-written stdio server: checklist
| Method | Legacy | Modern |
| --- | --- | --- |
| `initialize` | required | not in spec |
| `ping` | answer `{}` | removed: `-32601` |
| `server/discover` | not in spec | **required** |
| `tools/list`, `tools/call` | required once `tools` is declared | same + envelope fields |
| any notification | ignore silently | ignore silently |
| anything else | `-32601` | `-32601` |

```text
for line in stdin:                      # EOF -> exit 0
  parse error           -> error(no id, -32700)
  not an object / bad   -> error(id if readable, -32600)
  no "id"               -> notification: handle cancelled, else ignore
  ver = params._meta["io.modelcontextprotocol/protocolVersion"]
  if ver present or method == "server/discover":
      ver or clientCapabilities missing -> -32602
      ver != "2026-07-28"               -> -32022 {supported, requested}
      modern = true
  dispatch(method); if modern, add resultType, serverInfo and
  (discover, tools/list only) ttlMs + cacheScope
  write one line, flush
```
`subscriptions/listen`: the overview says all implementations MUST support the message patterns [M3]. The subscriptions page requires an acknowledgment first and says unsupported types are omitted from it [M18]. Whether a server with no `listChanged` may answer `-32601` is **UNCONFIRMED**. Cheapest safe answer [INFERENCE]: send the acknowledgment with an empty filter, then nothing, until cancelled:
```json
{"jsonrpc":"2.0","method":"notifications/subscriptions/acknowledged","params":{"_meta":{"io.modelcontextprotocol/subscriptionId":1},"notifications":{}}}
```
(`subscriptionId` equals the listen request's `id`.)

Hand-written or SDK: the Rust SDK crate is `rmcp`, 3.17.0 on crates.io [R1]. Codex builds on `rmcp` 3.14.0 [R2]. Its support for 2026-07-28 was not checked (UNCONFIRMED). The surface above is five methods, so hand-writing with `serde_json` avoids an async runtime [INFERENCE].

Tests worth writing: one transcript per era; `tools/list` without `params`; legacy request with only `progressToken` in `_meta`; unknown modern version; unknown tool; bad argument gives `isError`; string and integer ids echoed; nothing but JSON on stdout. Manual check: `npx @modelcontextprotocol/inspector` (npm 2.21.0 [N7]).
## 2. Agent Skills specification
### 2.1 Layout [S1]
```text
tokwisp/              # folder name MUST equal frontmatter `name`
├── SKILL.md          # required, exact file name
├── scripts/          # optional, executable code
├── references/       # optional, docs read on demand
└── assets/           # optional, templates and data
```
Any other files are allowed. The spec has no version number; its last content change was 2026-08-04 [S2].
### 2.2 Frontmatter [S1]
| Field | Required | Limits |
| --- | --- | --- |
| `name` | yes | 1-64 chars; `a-z`, `0-9`, `-`; no leading, trailing or double hyphen; equals the parent folder name |
| `description` | yes | 1-1024 chars; what it does **and** when to use it |
| `license` | no | short name or bundled file name |
| `compatibility` | no | 1-500 chars; environment needs |
| `metadata` | no | map of string to string; quote versions: `"1.0"` |
| `allowed-tools` | no | **space-separated string**; experimental; support varies |

The reference validator (`skills-ref validate ./my-skill`) rejects any other field as an error [S3]. It allows Unicode lowercase letters; use ASCII.
```markdown
---
name: tokwisp
description: Shrinks command output, file reads and logs before they reach the model. Use when output is long, when reading big files, or when the user mentions token use or context limits.
license: MIT
compatibility: Requires the tokwisp CLI on PATH
metadata:
  version: "0.1.0"
---
```
### 2.3 Progressive disclosure [S1][S4]
| Tier | Loaded | When | Cost |
| --- | --- | --- | --- |
| 1 Catalog | `name` + `description` | session start, every skill | about 50-100 tokens |
| 2 Instructions | whole `SKILL.md` body | on activation | under 5,000 tokens recommended, under 500 lines |
| 3 Resources | `scripts/`, `references/`, `assets/` | when the body points to them | varies |

Reference files with paths relative to the skill root, one level deep: `references/REFERENCE.md`.
Quote a description containing `: `. Unquoted colons are the most common YAML error [S4].
### 2.4 Where agents look
- The spec does not set install locations. `.agents/skills/` (project) and `~/.agents/skills/` (user) are the cross-client convention; project overrides user [S4].
- Claude Code: `.claude/skills/<name>/SKILL.md`, `~/.claude/skills/<name>/SKILL.md`, plugin `skills/<name>/SKILL.md` shown as `/plugin-name:skill-name` [C2]. The skills CLI maps `claude-code` to `.claude/skills/`, not `.agents/skills/` [S7].
- The skills CLI maps `codex`, `cursor`, `gemini-cli`, `github-copilot`, `opencode`, `windsurf`, `zed` and others to `.agents/skills/` and `~/.agents/skills/` [S7]. Per-vendor docs were not cross-checked.
### 2.5 Claude Code extensions (not in the spec) [C2]
`when_to_use`, `argument-hint`, `arguments`, `disable-model-invocation`, `user-invocable`, `disallowed-tools`, `model`, `effort`, `context`, `agent`, `background`, `hooks`, `paths`, `shell`.

- In Claude Code all fields are optional; unknown fields are ignored silently.
- `description` + `when_to_use` is cut at **1,536 characters** in the listing. The whole listing has a budget of 1% of the context window; on overflow some descriptions are dropped. A short description is therefore also a reliability choice.
- `---` must be the first line of the file.
- `disable-model-invocation: true` keeps the description out of context until the user runs it. Useful for rare commands, but such a skill fails `skills-ref`, so ship it only inside the Claude plugin.
### 2.6 `npx skills add` (package `skills`, repo vercel-labs/skills) [S5][S6][S8]
npm version 1.12.2, MIT, needs Node >= 22.20 [N7].
```bash
npx skills add OWNER/tokwisp                          # interactive, project scope
npx skills add OWNER/tokwisp --skill tokwisp -g -a claude-code -a codex -y
npx skills add OWNER/tokwisp@v0.1.0 --skill tokwisp   # pin a tag or full SHA
npx skills add ./skills --list                        # local dry look
npx skills update | list | check | remove
```
(`OWNER` is a placeholder.)

- Options: `-g/--global`, `-a/--agent`, `-s/--skill`, `-l/--list`, `--copy`, `--rename`, `-y/--yes`, `--all`, `-q`, `--exclude`.
- Default method is a symlink to one canonical copy; `--copy` for systems without symlinks.
- Finds a root `SKILL.md`, `skills/<name>/SKILL.md` (up to 3 levels), `.agents/skills/`, `.claude/skills/` and more. It also reads `.claude-plugin/marketplace.json` and `.claude-plugin/plugin.json`.
- So `skills/tokwisp/SKILL.md` at the repo root works for this CLI and for a Claude plugin rooted at the repo. Do not keep a second copy elsewhere.
- Writes `skills-lock.json` (version 2) for project installs.
- It sends anonymous telemetry unless `DISABLE_TELEMETRY=1` or `DO_NOT_TRACK=1`. Tokwisp is local-first, so say this in the README next to the command.
- It installs only skill files, not the `tokwisp` binary. The skill body must say what to do when the binary is missing.
## 3. npm: native binaries through optionalDependencies
### 3.1 Observed manifests [N1]
| Package | Fields |
| --- | --- |
| `esbuild@0.28.2` | `bin: {"esbuild":"bin/esbuild"}`, 26 exact-version `optionalDependencies`, `postinstall: node install.js` |
| `@esbuild/linux-x64` | `os:["linux"]`, `cpu:["x64"]`, `preferUnplugged:true`, no `libc` |
| `@biomejs/biome@2.6.12` | `bin: {"biome":"bin/biome"}`, 10 exact-version `optionalDependencies`, **no postinstall** |
| `@biomejs/cli-linux-x64` | `os:["linux"]`, `cpu:["x64"]`, `libc:["glibc"]` |
| `@biomejs/cli-linux-x64-musl` | same with `libc:["musl"]` |
| `@biomejs/cli-darwin-arm64` | `os:["darwin"]`, `cpu:["arm64"]`; files: `CHANGELOG.md`, `biome` (mode 0755), `package.json` |
| `@openai/codex@0.147.0` | platform builds as versions of the same package through aliases: `"@openai/codex-darwin-arm64": "npm:@openai/codex@0.147.0-darwin-arm64"` |
### 3.2 Field rules [N2]
- `os` matches `process.platform` (`darwin`, `linux`, `win32`); `cpu` matches `process.arch` (`arm64`, `x64`). `!` negates.
- `libc` applies only when `os` is `linux`; values `glibc`, `musl`.
- A failed optional dependency does not fail the install, and `--omit=optional` skips it. The program must handle it being absent.
- `bin` files become a symlink on Unix and a `.cmd` on Windows.
### 3.3 No install scripts
npm 12.0.0 (2026-07-08): dependency lifecycle scripts are **blocked by default** unless the root package allows them [N3]. npm `latest` is 12.2.3 [N7]. esbuild uses postinstall to swap its JS launcher for the native file and for a download fallback [N4]; biome uses only a launcher [N5]. Follow biome.
### 3.4 Package layout for tokwisp
Main `package.json`:
```json
{
  "name": "tokwisp",
  "version": "0.1.0",
  "license": "MIT",
  "bin": { "tokwisp": "bin/tokwisp.js", "tw": "bin/tokwisp.js" },
  "files": ["bin"],
  "engines": { "node": ">=18" },
  "optionalDependencies": {
    "@tokwisp/darwin-arm64": "0.1.0",
    "@tokwisp/darwin-x64": "0.1.0",
    "@tokwisp/linux-arm64": "0.1.0",
    "@tokwisp/linux-x64": "0.1.0",
    "@tokwisp/win32-arm64": "0.1.0",
    "@tokwisp/win32-x64": "0.1.0"
  }
}
```
Platform `package.json` (binary next to it, mode 0755, `tokwisp.exe` on Windows):
```json
{
  "name": "@tokwisp/linux-x64",
  "version": "0.1.0",
  "license": "MIT",
  "os": ["linux"],
  "cpu": ["x64"],
  "preferUnplugged": true,
  "files": ["tokwisp"]
}
```
- Pin exact versions, as esbuild and biome do.
- Linux [INFERENCE]: build static musl binaries and ship **one** package per CPU without `libc`. This drops two packages and the libc detection. If a glibc build is needed later, copy biome: `-musl` packages plus an `ldd --version` check in the launcher [N5].
- Do not add `os`/`cpu` to the main package; let the launcher print a clear message on an unsupported platform.
- `npx tokwisp` works with two bins: when all entries alias one command, or one matches the package name, npm picks it [N6].

Launcher sketch, after biome [N5] and codex [R3]:
```js
#!/usr/bin/env node
const { spawn } = require("child_process");
const exe = process.platform === "win32" ? "tokwisp.exe" : "tokwisp";
const pkg = `@tokwisp/${process.platform}-${process.arch}`;
let bin;
try {
  bin = process.env.TOKWISP_BINARY || require.resolve(`${pkg}/${exe}`);
} catch {
  console.error(`tokwisp: ${pkg} is missing. The platform may be unsupported, or optional dependencies were skipped (--omit=optional).`);
  process.exit(1);
}
const child = spawn(bin, process.argv.slice(2), { stdio: "inherit" });
child.on("error", (e) => { console.error(e.message); process.exit(1); });
for (const s of ["SIGINT", "SIGTERM", "SIGHUP"]) process.on(s, () => child.kill(s));
child.on("exit", (code, sig) => {
  if (!sig) process.exit(code ?? 1);
  process.exit(128 + (require("os").constants.signals[sig] || 1));
});
```
(Run here on macOS against a stub binary: stdin EOF, exit code, SIGTERM and missing-package paths work. Linux and Windows not tried.)

- Codex uses async `spawn` rather than `spawnSync` so Node can forward signals to the child [R3]. That matters for a long-lived MCP server.
- `stdio: "inherit"` gives the child the client's pipes, so framing and EOF pass straight through [INFERENCE].
- The Node launcher adds startup time to every call. For hooks and MCP config, write the resolved native path rather than `npx tokwisp` [INFERENCE; not measured]. An npm upgrade can move that path, so setup should be safe to re-run.
### 3.5 Publishing
- Scoped packages publish as private by default; use `npm publish --access public` [N8].
- Publish platform packages first and `tokwisp` last, so the main package never points at missing versions [INFERENCE].
- Trusted publishing (OIDC): npm >= 11.5.1, Node >= 22.14.0, workflow permission `id-token: write`, no stored token. It is set per package under that package's npm settings, and a new configuration must complete its first publish within 2 days or it expires [N9].
- Since settings live on an existing package page, plan the first publish of all seven packages by hand with 2FA [INFERENCE].
## 4. Name availability (2026-12-27)
`npm view <name>` [N7]:

| Name | Result |
| --- | --- |
| `tokwisp` | 404: not published |
| `@tokwisp/cli`, `@tokwisp/core`, `@tokwisp/darwin-arm64` | 404: not published |
| `tokwisp-cli`, `tokwisp-mcp`, `tok-wisp`, `tokenwisp`, `token-wisp` | 404 |
| `tw` | **taken**: 0.1.2, "Twitter helper", last modified 2022-06-27, bin `tw` |
| registry search for `@tokwisp` | 0 results |

Elsewhere: crates.io `tokwisp` 404, `tw` taken; GitHub account `tokwisp` 404 [R4]. Neither `tw` nor `tokwisp` is on this Mac's PATH [LOCAL].

- A 404 means unpublished, not guaranteed: npm asks that an unscoped name not be spelled like an existing one [N10], and checks at publish time.
- Whether the npm **organization/scope** `@tokwisp` is free is UNCONFIRMED (the npmjs.com org page answered 403). The owner must create it before the first scoped publish.
- The `tw` *command* clashes only if a user has another `tw` installed globally. Docs and hooks should call `tokwisp`; treat `tw` as a convenience.
## 5. UNCONFIRMED
1. Whether a server without `listChanged` may reject `subscriptions/listen` with `-32601`.
2. Whether the `@tokwisp` npm scope is free.
3. `rmcp` support for 2026-07-28.
4. Claude Code 2.1.280's own cut limit for instructions (4,096 is from current docs).
5. Which Codex release first speaks 2026-07-28; 0.147.0 does not send it.
6. Codex, Cursor and Gemini skill folders in their own docs (taken from the skills CLI table only).
7. How Claude Code >= 2.1.323 behaves with a dual-era server (docs only, not tested here).
## 6. Sources
`SPEC` = `https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main`

| Tag | URL |
| --- | --- |
| M1 | SPEC`/docs/specification` (folder list) |
| M2 | https://github.com/modelcontextprotocol/modelcontextprotocol/releases |
| M3 | https://modelcontextprotocol.io/specification/2026-07-28/basic/index |
| M4 | https://modelcontextprotocol.io/specification/2026-07-28/changelog |
| M5 | https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio |
| M6 | https://modelcontextprotocol.io/specification/2026-07-28/server/discover |
| M7 | SPEC`/schema/2026-07-28/schema.ts` |
| M8 | https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning |
| M9 | https://modelcontextprotocol.io/specification/2025-11-25/basic/transports |
| M10 | https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle |
| M11 | SPEC`/schema/2025-11-25/schema.ts` |
| M12 | https://modelcontextprotocol.io/specification/2025-06-18/changelog |
| M13 | SPEC`/schema/<revision>/schema.ts` (2024-11-05, 2025-03-26, 2025-06-18 compared) |
| M14 | https://modelcontextprotocol.io/specification/2026-07-28/server/tools |
| M15 | https://modelcontextprotocol.io/specification/2026-07-28/server/utilities/pagination |
| M16 | https://modelcontextprotocol.io/specification/2025-11-25/changelog |
| M17 | https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/cancellation |
| M18 | https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/subscriptions |
| C1 | https://code.claude.com/docs/en/mcp |
| C2 | https://code.claude.com/docs/en/skills |
| S1 | https://agentskills.io/specification |
| S2 | https://github.com/agentskills/agentskills/commits/main/docs/specification.mdx |
| S3 | https://github.com/agentskills/agentskills/blob/main/skills-ref/src/skills_ref/validator.py |
| S4 | https://agentskills.io/client-implementation/adding-skills-support |
| S5, S6, S7, S8 | in https://github.com/vercel-labs/skills/blob/main/ : `README.md`, `docs/commands.md`, `docs/agents.md`, `docs/creating-skills.md` (same order) |
| N1 | `npm view <pkg> --json` for each package; https://registry.npmjs.org/esbuild, https://registry.npmjs.org/@biomejs/biome, https://registry.npmjs.org/@openai/codex |
| N2 | https://github.com/npm/cli/blob/latest/docs/lib/content/configuring-npm/package-json.md |
| N3 | https://github.com/npm/cli/blob/latest/CHANGELOG.md (12.0.0) |
| N4 | https://github.com/evanw/esbuild/blob/main/lib/npm/node-install.ts |
| N5 | https://github.com/biomejs/biome/blob/main/packages/@biomejs/biome/bin/biome |
| N6 | https://github.com/npm/cli/blob/latest/docs/lib/content/commands/npm-exec.md |
| N7 | `npm view` against https://registry.npmjs.org (`tokwisp`, `tw`, `npm`, `skills`, `@modelcontextprotocol/inspector`) |
| N8 | https://docs.npmjs.com/creating-and-publishing-scoped-public-packages |
| N9 | https://docs.npmjs.com/trusted-publishers |
| N10 | https://docs.npmjs.com/package-name-guidelines |
| R1, R2 | https://crates.io/crates/rmcp (via `cargo search rmcp`); https://github.com/openai/codex/blob/main/codex-rs/Cargo.toml |
| R3 | https://github.com/openai/codex/blob/rust-v0.147.0/codex-cli/bin/codex.js |
| R4 | https://crates.io/api/v1/crates/tokwisp, https://crates.io/api/v1/crates/tw, https://api.github.com/users/tokwisp |
