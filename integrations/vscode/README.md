# TokWisp for VS Code

Fewer tokens. Same intelligence. This extension shows what TokWisp saves for your AI coding agents and gives them its MCP server.

- **Status bar:** tokens saved today, after TokWisp's own overhead. Click to open the dashboard.
- **MCP server:** offered to agents in the editor, so they can read, search and outline code in fewer tokens. VS Code asks before it starts a server.
- **Commands:** Open Dashboard, Change Mode, Copy Selection Compressed, Compress Clipboard, Expand Reference, Run Doctor.

## Install

1. Install the `tokwisp` program: https://github.com/ozodbekyusupoff/tokwisp#install
2. Download `tokwisp.vsix` from the [latest release](https://github.com/ozodbekyusupoff/tokwisp/releases/latest) and run `code --install-extension tokwisp.vsix`.

## What it does not do

An extension cannot change what Copilot or another agent reads from its own tools. For that, connect the agent itself with `tokwisp init`. This extension replaces no output by itself.

## Settings

| Setting | Default | Meaning |
|---|---|---|
| `tokwisp.path` | empty | absolute path of the program. Empty: look in `TOKWISP_BIN`, `PATH`, `~/.local/bin`, `~/.tokwisp/bin`. A workspace cannot set it |
| `tokwisp.statusBar.enabled` | on | tokens saved today in the status bar |
| `tokwisp.mcp.enabled` | on | offer the MCP server |

## Privacy and limits

- No telemetry and no network requests. It runs the local `tokwisp` program and shows its answers.
- The MCP server starts only in a trusted workspace, for the first folder of a workspace with several.
- Token numbers are estimates made on your machine.
