# TokWisp for Claude Code

```sh
claude plugin marketplace add ozodbekyusupoff/tokwisp
claude plugin install tokwisp@tokwisp
```

The plugin contains no program. Get it with the install script from the [main page](https://github.com/ozodbekyusupoff/tokwisp#install), or with `npx -y github:ozodbekyusupoff/tokwisp --version`, which downloads it to `~/.tokwisp/bin` and changes no settings. If it is missing, the plugin says so once and does nothing else.

Needs Claude Code 2.1.121 or newer. If you ran `tokwisp init` before, run it again after installing the plugin: it then leaves the hooks to the plugin.

## What changes before Claude reads it

| Event | Effect |
|---|---|
| after a successful Bash, Grep, WebFetch, agent or MCP call (not TokWisp's own) | long output is shortened; the original is stored first and the last line names the command that prints it |
| after Read | only a repeated read of an unchanged file is replaced. File contents are never shortened |
| before Bash | nothing by default. Noisy commands can be wrapped if you turn that on, see [wrapping](../README.md) |
| session start | one fixed sentence that explains the marker line, plus your saved project notes if there are any |
| before compaction, at stop and at session end | token counts are read from the transcript on your disk. Nothing is sent anywhere |

The plugin also brings the MCP server (`tw_read`, `tw_search`, ...) and a small skill. `claude plugin details tokwisp@tokwisp` estimates the always-on cost of the skill at about 50 tokens.

## Limits

- Claude Code lets no hook replace the output of a **failed** command. With the default settings nothing shortens it; only [wrapping](../README.md), which is off by default, can.
- Prompts and older messages cannot be changed.
- Output that Claude Code already moved to a file is left alone.
- A plugin cannot add a status line. `tokwisp init --statusline` can.
- If another plugin also rewrites Bash output, only one of the two results is used. `tokwisp doctor` reports hooks like that in your settings.
- **Windows:** hooks run through Git Bash. Without Git Bash they call `tokwisp` from PATH, and the PowerShell tool is not covered. The MCP entry starts `sh`; if that is not on PATH, add the server yourself: `claude mcp add tokwisp -- tokwisp mcp`.

Remove: `claude plugin uninstall tokwisp@tokwisp`.
