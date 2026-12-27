---
title: Gemini CLI
description: Set up TokWisp in Gemini CLI and know its limits.
order: 9
---

**Status: Experimental.** Built from the documentation and source of Gemini CLI 0.74.1, not yet run inside the live agent. See [Compatibility](compatibility.md).

## Set up

```sh
tokwisp init --agent gemini-cli
```

## What it does

A `BeforeTool` hook can start a noisy command as `tokwisp run -- <command>`. Gemini CLI offers no clean way to replace the output of a finished command: a replaced result reaches the model as "blocked", as if the command had failed. TokWisp does not do that.

Rewriting follows the [`wrap`](configuration.md#wrap-rewriting-commands) setting. Its default is `never`, and `auto` changes nothing here, because Gemini CLI does not report whether it runs unattended. So with the default settings **no command is rewritten and no output is shortened**. To rewrite every command on the built-in list, read the warning there and run:

```sh
tokwisp config set wrap always
```

## MCP by hand

```sh
gemini mcp add -s user tokwisp tokwisp mcp
```

The first `tokwisp` is the server name, the second is the command.

## Limits

- After a rewritten command Gemini CLI adds a line that a hook changed the parameters. That is roughly 20 tokens per call.
- Whether the rewrite happens before or after the confirmation prompt is not documented.

## Remove

```sh
tokwisp uninstall
```
