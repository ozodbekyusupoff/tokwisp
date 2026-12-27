# TokWisp for Gemini CLI

`tokwisp init --agent gemini` is the simplest way to connect it. As an extension instead:

```sh
git clone https://github.com/ozodbekyusupoff/tokwisp
gemini extensions install ./tokwisp/integrations/gemini-cli
```

The program `tokwisp` must be installed. Gemini CLI has no clean way to replace output, so wrapping is the only thing the hook can do, and it is off by default. Until you turn it on, no output is shortened. Read the warning in [wrapping](../README.md), then run `tokwisp config set wrap always`. The setting applies to all your agents.

## What changes before the model reads it

| Event | Effect |
|---|---|
| before `run_shell_command` | nothing by default. With `wrap always` noisy commands are wrapped |

The extension also brings the MCP server and a `GEMINI.md` of three sentences that explains the marker line.

## Limits

- Files, searches, web pages and MCP results are not shortened.
- After a wrapped command Gemini CLI adds a line of its own that says that a hook changed the command. It costs roughly 20 tokens each time.
- Written from the documentation and source of version 0.74.1 and tested with its documented messages, not yet inside a running Gemini CLI.
- On Windows the hook calls `tokwisp` from PATH, and the MCP entry needs `sh`.

Remove: `gemini extensions uninstall tokwisp`.
