---
title: Quick start
description: Install TokWisp, connect your agent and see the first result.
order: 1
---

TokWisp shortens noisy tool output before your coding agent's model reads it. It runs on your machine, needs no account and is free.

## 1. Install

macOS and Linux:

```sh
curl -fsSL https://tokwisp.web.app/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://tokwisp.web.app/install.ps1 | iex
```

Other ways are in [Installation](installation.md).

## 2. Connect your agents

```sh
tokwisp init
```

It finds the agents on your computer, shows every change, and asks before it writes. Each file is backed up first. To look without changing anything:

```sh
tokwisp init --dry-run
```

Restart agents that are already open. In Codex, also approve the hooks in `/hooks`.

## 3. Check

```sh
tokwisp doctor
```

It tests the binary, the settings, the database, each agent and a real hook round trip. Lines that start with `warn` or `FAIL` say what to do.

## 4. Work as usual

You do not have to change how you talk to the agent. When a long result was shortened, its last line says so:

```text
[TokWisp: 77 of 96 lines left out · full text: tw expand tw_w4rrtawjh5]
```

The agent can run that command if it needs the full text. So can you. The line names `tokwisp`, or the full path of the program, if `tw` on your `PATH` is not TokWisp. Claude Code asks you first, unless you [allow it](claude-code.md#let-claude-read-the-full-text).

With the default settings TokWisp does not shorten the output of **failed** commands in Claude Code, and no command output at all in Codex, Cursor and Gemini CLI. The [`wrap`](configuration.md#wrap-rewriting-commands) setting can change that. Read its warning first.

## 5. See the result

```sh
tokwisp stats
tokwisp dashboard
```

`stats` prints totals. `dashboard` opens a local web page. Counts are estimates unless they are marked exact; see [Token counting](token-counting.md).

## Try it without an agent

```sh
tokwisp run -- npm test
```

This runs the command, prints the short version and returns the exit code of the command.

## Next

- [Configuration](configuration.md): modes, exclusions, when commands are rewritten
- [Claude Code](claude-code.md), [Codex CLI](codex.md) and the other agents
- [Compatibility](compatibility.md): what is possible in each agent
- [Uninstall](uninstall.md): it leaves no trace in your settings
