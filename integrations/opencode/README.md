# TokWisp for OpenCode

`tokwisp init --agent opencode` is the simplest way to connect it. By hand, copy the one file:

```sh
mkdir -p ~/.config/opencode/plugins
curl -fsSL https://raw.githubusercontent.com/ozodbekyusupoff/tokwisp/main/integrations/opencode/src/tokwisp.ts \
  -o ~/.config/opencode/plugins/tokwisp.ts
```

It works with OpenCode 2 and with OpenCode 1 from 1.18.29. The program `tokwisp` must be installed. For the MCP server run `opencode mcp add tokwisp -- tokwisp mcp` (OpenCode 2).

## What changes before the model reads it

| Event | Effect |
|---|---|
| after `shell` / `bash`, `grep`, `webfetch`, `task` | long output is shortened, the original is stored first |
| before `shell` / `bash` | nothing by default. With `tokwisp config set wrap always` noisy commands are wrapped, see [wrapping](../README.md) |

## Limits

- File reads, edits and MCP results are never changed.
- In code mode a script reads the result, so it stays as it is.
- OpenCode 1 cuts long output before a plugin sees it. Only wrapping sees all of it.
- Any problem (no program, an error, no answer in 5 seconds) leaves the call as it was.
- Type-checked against `@opencode/plugin` 2.6.7 and `@opencode-ai/plugin` 1.19.6 and tested with a stand-in host and the real program, not yet inside a running OpenCode.
