---
title: Cursor
description: What TokWisp can do in Cursor, how to set it up, and its limits.
order: 8
---

**Status: Experimental.** Built from the vendor documentation, not yet run inside the live editor. See [Compatibility](compatibility.md).

## Set up

```sh
tokwisp init --agent cursor
```

Reload the Cursor window afterwards.

## What it does

| Tool | Possible in Cursor |
|---|---|
| Shell command | It can be rewritten before it runs, never shortened afterwards |
| File read, search | Cannot be replaced; use the `tw_*` MCP tools |
| MCP tool result | Can be shortened |

Rewriting follows the [`wrap`](configuration.md#wrap-rewriting-commands) setting. Its default is `never`, and `auto` changes nothing here, because Cursor does not report whether it runs unattended. So with the default settings **no command is rewritten and no command output is shortened**. To rewrite every command on the built-in list, read the warning there and run:

```sh
tokwisp config set wrap always
```

## MCP by hand

Add this to `~/.cursor/mcp.json`, or to `.cursor/mcp.json` in a project:

```json
{
  "mcpServers": {
    "tokwisp": { "type": "stdio", "command": "tokwisp", "args": ["mcp"] }
  }
}
```

## Limits

- Cursor also loads hooks from Claude Code settings files. If both are set up, both run; TokWisp does not wrap a command twice.
- The documentation does not say whether a rewritten command changes the approval prompt. Check the first commands yourself.
- The newer documentation calls this product Grok Build; file names and settings are still `.cursor`. Hooks written for the desktop app do not work in the Grok terminal app.

## Remove

```sh
tokwisp uninstall
```
