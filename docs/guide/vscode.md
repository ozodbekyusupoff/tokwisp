---
title: VS Code and Copilot
description: Set up TokWisp for Copilot in VS Code and for Copilot CLI.
order: 11
---

**Status: Experimental.** Built from the documentation of the Copilot hooks, not yet run inside a live session. See [Compatibility](compatibility.md).

## Set up

```sh
tokwisp init --agent vscode
```

This writes two files in `~/.copilot`: a hook file and an MCP entry. VS Code and Copilot CLI share them.

## What it does

- Shortens the output of successful shell commands, searches, web pages and sub-tasks.
- Can start noisy commands through `tokwisp run` if you set [`wrap`](configuration.md#wrap-rewriting-commands) to `always`; read the warning there first. The default is `never`, and `auto` changes nothing here, because Copilot does not report whether it runs unattended.

Failed commands cannot be shortened after they ran, so with the default settings nothing shortens them.

## Extension

The repository contains a small VS Code extension that shows your savings in the status bar and offers the MCP server to VS Code. It is not in the Marketplace. Get the `.vsix` file from the [releases page](https://github.com/ozodbekyusupoff/tokwisp/releases) and install it:

```sh
code --install-extension tokwisp.vsix
```

It needs the `tokwisp` program.

## MCP by hand

```sh
copilot mcp add tokwisp -- tokwisp mcp
```

Or for VS Code alone:

```sh
code --add-mcp '{"name":"tokwisp","type":"stdio","command":"tokwisp","args":["mcp"]}'
```

## Limits

- Do not commit the hook file to a shared repository. Copilot denies a tool call when a hook command fails, for example because a teammate has no `tokwisp`.
- The older Local agent of VS Code cannot replace output and is not supported.
- Copilot also reads hooks from Claude Code settings files in a repository.

## Remove

```sh
tokwisp uninstall --agent vscode
```
