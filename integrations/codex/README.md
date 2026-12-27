# TokWisp for Codex

First install the program and make sure that `tokwisp` is on your PATH ([how](https://github.com/ozodbekyusupoff/tokwisp#install)). Then:

```sh
codex plugin marketplace add ozodbekyusupoff/tokwisp
codex plugin add tokwisp@tokwisp
```

Open `/hooks` in Codex and trust the TokWisp entries. Until you do that, Codex skips them, and `codex exec` does not mention it. An update of the plugin needs your trust again.

## What changes before the model reads it

| Event | Effect |
|---|---|
| before a shell command | nothing by default. With `tokwisp config set wrap always` noisy commands are wrapped, see the warning in [wrapping](../README.md) |
| session start | one fixed sentence that explains the marker line, plus your saved project notes if there are any |
| before compaction, at stop | token counts are read from the session file on your disk |

The plugin also brings the MCP server and a small skill.

## Limits

- With the default settings no command output is shortened. Output is not replaced after a command. Codex can only do that by reporting the call as blocked, which looks like an error to the model.
- File edits, web search and the output of a process that is still running are not touched.
- A wrapped command runs inside the Codex sandbox. If the sandbox does not let TokWisp store the original, the full output is printed.
- Several hooks that rewrite one command do not add up: the last one to finish wins.
- Codex starts the hook without your shell profile. With zsh it still reads `~/.zshenv`: text printed there breaks the hook, and slow code there slows every call.
- On Windows the hooks call `tokwisp` from PATH. Without the program Codex reports a failed hook and goes on.

How it is found: Codex reads the catalog `.claude-plugin/marketplace.json` of this repository, and in the folder named there it prefers `.codex-plugin/plugin.json`. So `node scripts/sync-copies.mjs` copies the two folders `.codex-plugin` and `codex` from here into `integrations/claude-code`.

Checked with Codex 0.147.0: the plugin installs, its five hooks are listed without warnings, and the MCP server starts.

Remove: `codex plugin remove tokwisp@tokwisp`.
