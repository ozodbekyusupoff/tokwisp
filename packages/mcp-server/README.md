# TokWisp MCP server

The server is part of the `tokwisp` program: `tokwisp mcp`, over stdio. There is no second implementation here, because the native program starts faster than one in Node. This folder holds `server.json`, the entry for the [MCP registry](https://registry.modelcontextprotocol.io).

With the program installed:

```sh
claude mcp add tokwisp -- tokwisp mcp
codex mcp add tokwisp -- tokwisp mcp
```

```json
{ "mcpServers": { "tokwisp": { "command": "tokwisp", "args": ["mcp"] } } }
```

Without it, `npx` downloads the program once and then starts it:

```json
{ "mcpServers": { "tokwisp": { "command": "npx", "args": ["-y", "github:ozodbekyusupoff/tokwisp", "mcp"] } } }
```

Prefer the first form: `npx` adds its own start time to every session.

## Tools

`tw_read`, `tw_outline`, `tw_symbols`, `tw_search`, `tw_context`, `tw_project_map`, `tw_diff`, `tw_expand`, `tw_memory`, `tw_stats`. The server reads files only inside the project it was started in.

## Publishing the registry entry

`server.json` names the npm package `tokwisp`, and the registry checks that this package exists and carries the same `mcpName`. So publish `packages/installer` to npm first, then run `mcp-publisher login github` and `mcp-publisher publish` in this folder. Neither has been done yet.
