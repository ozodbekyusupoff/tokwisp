---
title: MCP server
description: The tw_ tools, how to add the server by hand, and when to use it.
order: 12
---

`tokwisp mcp` is an MCP server over standard input and output. It gives an agent tools to read code in small parts. `tokwisp init` adds it for you.

## Tools

| Tool | Arguments | Result |
|---|---|---|
| `tw_read` | `path`, `symbol?`, `lines?`, `full?` | A file, one symbol or a range. A large file alone gives its outline |
| `tw_outline` | `path` | Signatures and line ranges |
| `tw_symbols` | `name`, `refs?` | Where a symbol is defined, and used |
| `tw_search` | `query`, `limit?` | Code that matches an identifier or words |
| `tw_context` | `task`, `budget?` | The most relevant code for a task, within a token budget |
| `tw_project_map` | `budget?` | Key files and symbols |
| `tw_diff` | `path?` | Uncommitted git changes |
| `tw_expand` | `ref`, `lines?`, `grep?` | The full text behind a reference, or a part |
| `tw_memory` | `op`, `kind?`, `text?`, `id?` | Lists, adds or forgets project notes |
| `tw_stats` | none | Tokens saved in this project |

Paths outside the project root are refused. No tool changes your project files. `tw_diff` runs `git`; no other command is started.

## When it helps

Hooks work without the model doing anything. MCP tools help only if the model chooses them, and their descriptions take up context. A test keeps all schemas and descriptions together under 700 tokens. In Claude Code they are loaded on demand.

Use the MCP server in agents whose hooks cannot shorten file reads, or if you want no hooks at all. You can leave it out if you only want shorter command output.

## Add it by hand

Claude Code:

```sh
claude mcp add --scope user tokwisp -- tokwisp mcp
```

Codex:

```sh
codex mcp add tokwisp -- tokwisp mcp
```

Gemini CLI:

```sh
gemini mcp add -s user tokwisp tokwisp mcp
```

Any client that uses the common format:

```json
{
  "mcpServers": {
    "tokwisp": { "command": "tokwisp", "args": ["mcp"] }
  }
}
```

If the client does not find the program, use the full path. Programs started from the macOS Dock often do not see your shell's `PATH`.

## Protocol

The server supports revision `2026-07-28` and the older handshake that current agents still use. It keeps no state between calls, except in the TokWisp data folder.
