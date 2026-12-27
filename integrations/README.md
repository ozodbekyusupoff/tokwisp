# Integrations

The usual way to connect an agent is `tokwisp init`: it finds your agents, shows the plan, backs up each file and can undo everything. The packages here are for people who prefer the plugin system of their agent. Use one of the two for each agent, not both.

| Folder | What it is | Output replaced before the model reads it |
|---|---|---|
| [claude-code](claude-code) | plugin | successful Bash, Grep, WebFetch, agent and MCP results; repeated reads of an unchanged file |
| [codex](codex) | plugin | no replacement; shell commands only by wrapping |
| [opencode](opencode) | plugin | shell, grep, webfetch and task results |
| [cursor](cursor) | plugin | MCP results; shell commands only by wrapping |
| [gemini-cli](gemini-cli) | extension | no replacement; shell commands only by wrapping |
| [vscode](vscode) | editor extension | none: status, commands and the MCP server |

All of them need the `tokwisp` program. Without it they do nothing and stay quiet.

**Wrapping** means that `npm test` becomes `tokwisp run -- npm test`: same exit code, shorter output. It is **off by default**. The setting `wrap` decides when: `never` (default), `auto` only when Claude Code or Codex reports that it runs without permission prompts, or `always` (`tokwisp config set wrap always`). The other agents do not report a permission mode, so there only `always` has an effect.

**Warning:** agents compare your permission rules with the command text. A command that a deny or ask rule in your settings files names is not wrapped. But a deny rule given on the command line (such as `--disallowedTools`) or by a server is invisible to a hook, and a wrapped command slips past it. Keep `never` if you use such rules.

## Development

`shared/tokwisp.sh` finds the program and becomes it. It and the skill are copied into the plugins by `node scripts/sync-copies.mjs`; edit the originals.

Why `sh` and not Node: around an empty program on an Apple silicon Mac (200 runs each), the hook command took 4.1 ms with `sh` (bash 3.2) and 2.0 ms with `dash`, against 26.9 ms with a Node launcher; starting the empty program directly took 1.1 ms.

Tests: `node --test integrations/test/*.test.mjs`, and `npm test` in `opencode` and `vscode`.
