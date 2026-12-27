---
title: Codex CLI
description: Set up TokWisp in OpenAI Codex CLI and trust its hooks.
order: 7
---

**Status: Beta.** Needs Codex 0.147.0 or later. Command rewriting was observed on that version. See [Compatibility](compatibility.md).

## Set up

```sh
tokwisp init --agent codex
```

Then open Codex, type `/hooks` and approve the TokWisp entries. Until you do, Codex skips them, and `codex exec` does so without any message. TokWisp does not approve its own hooks: that review is yours.

Check the result:

```sh
tokwisp doctor
```

## What it does

Codex has no clean way to replace the output of a finished command, so TokWisp can only work before the command. It can start a noisy test, build, install or lint command as `tokwisp run -- <command>`, which prints the shortened output and returns the same exit code.

**This is off by default, so a new setup shortens no command output in Codex.** You get the `tw_*` MCP tools, your saved notes at session start and token counts. The `wrap` setting controls the rest:

| `wrap` | Behaviour |
|---|---|
| `never` (default) | No command is rewritten |
| `auto` | Only when Codex runs without asking you for approval |
| `always` | Every command on the built-in list |

```sh
tokwisp config set wrap always
```

**Warning:** a command that one of your Codex rule files forbids or asks about is not wrapped, because the rule could no longer recognise it. TokWisp cannot see a rule that comes from the command line or from a server, and a wrapped command slips past it. Keep `never` if you rely on such rules.

## Limits

- Codex accepts a rewritten command only together with the answer "allow", so TokWisp has to send it. The sandbox and the approval checks then see `tokwisp run -- npm test`, not `npm test`. Rules or approvals for a prefix such as `npm test` may not match it.
- In the `workspace-write` sandbox a wrapped command may not be able to write to `~/.tokwisp`. TokWisp then prints the original output and keeps the exit code. The saving is lost, the command is not.
- After an update Codex may ask you to approve the hooks again.
- If two hooks rewrite the same command, Codex uses the one that finishes last. Keep one rewriting tool active.
- Codex has no status line that runs a shell command. Use `tokwisp stats` or the dashboard.

## MCP only

If you prefer no hooks, add just the MCP server:

```sh
codex mcp add tokwisp -- tokwisp mcp
```

See [MCP server](mcp.md).

## Remove

```sh
tokwisp uninstall
```
