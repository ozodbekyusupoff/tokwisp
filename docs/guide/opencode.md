---
title: OpenCode
description: Set up TokWisp in OpenCode 1 and 2.
order: 10
---

**Status: Experimental.** Built from the documentation and source of OpenCode 1.19.6 and 2.6.7, not yet run inside the live agent. See [Compatibility](compatibility.md).

## Set up

Version 1 has to be 1.18.29 or later.

```sh
tokwisp init --agent opencode
```

## What it does

OpenCode runs plugins inside its own process. The TokWisp plugin passes a tool call to the `tokwisp` binary and uses the answer:

- **After a command** the output is shortened before the model sees it.
- **Before a command** a noisy command can be started through `tokwisp run` if you set [`wrap`](configuration.md#wrap-rewriting-commands) to `always`; read the warning there first. The default is `never`, and `auto` changes nothing here, because OpenCode does not report whether it runs unattended.

If the binary is missing or fails, the plugin leaves the call as it is.

## MCP by hand

This form works in both versions. Add it to `~/.config/opencode/opencode.json`:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "tokwisp": { "type": "local", "command": ["tokwisp", "mcp"], "enabled": true }
  }
}
```

## Limits

- OpenCode 1 cuts long output before plugins see it. Only a wrapped command gives TokWisp the full text.
- OpenCode's permission rules look at the command. It is not confirmed whether version 2 checks the original or the rewritten one.

## Remove

```sh
tokwisp uninstall
```
