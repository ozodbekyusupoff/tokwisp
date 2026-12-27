# TokWisp for Cursor

The same files work in the desktop app that its documentation now calls Grok Build. `tokwisp init --agent cursor` is the simplest way to connect it. As a local plugin instead:

```sh
git clone https://github.com/ozodbekyusupoff/tokwisp
mkdir -p ~/.cursor/plugins/local
cp -R tokwisp/integrations/cursor ~/.cursor/plugins/local/tokwisp
```

Then run "Developer: Reload Window". The program `tokwisp` must be installed; the MCP server needs it on PATH.

## What changes before the model reads it

| Event | Effect |
|---|---|
| after an MCP tool | long text is shortened, the original is stored first |
| before a shell command | nothing by default. With `tokwisp config set wrap always` noisy commands are wrapped, see [wrapping](../README.md) |

The plugin also brings the MCP server and a rule of three sentences that explains the marker line. Cursor sends that rule with every request.

## Limits

- Cursor lets no hook replace the output of its shell, file and search tools.
- The terminal program `grok` can only allow or deny in hooks: there, use the MCP server (`grok mcp add tokwisp -- tokwisp mcp`).
- Cursor also loads hooks from Claude Code settings. TokWisp never wraps a command twice.
- Written from the vendor's documentation and tested with its documented messages, not yet inside a running Cursor. Not confirmed: whether a wrapped command still asks for approval in every permission setting. Check that before you use `wrap always`.
- The hooks start `sh`. On Windows use `tokwisp init --agent cursor`.
