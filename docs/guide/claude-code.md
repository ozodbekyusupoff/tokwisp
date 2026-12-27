---
title: Claude Code
description: Set up TokWisp in Claude Code, the status line, and the limits you should know.
order: 6
---

**Status: Stable.** Needs Claude Code 2.1.121 or later. See [Compatibility](compatibility.md#claude-code) for what was tested.

## Set up

Choose one of the two ways. Both use the same program.

**With `init`** (also sets up the status line):

```sh
tokwisp init --agent claude
```

**As a plugin:**

```sh
claude plugin marketplace add ozodbekyusupoff/tokwisp
claude plugin install tokwisp@tokwisp
```

The plugin needs the `tokwisp` program on your computer; see [Installation](installation.md). If the plugin is active, `init` adds no hooks of its own, so nothing runs twice. A plugin cannot add a status line, so `tokwisp init` is still useful for that.

Restart Claude Code, then check:

```sh
tokwisp doctor
```

## What happens in a session

| Moment | What TokWisp does |
|---|---|
| Session starts | Adds one short, fixed text that explains the marker line, plus up to five saved notes |
| A command succeeded | Shortens its output before Claude sees it |
| A command failed | Nothing. Claude Code lets no hook replace that output, see [Failed commands](#failed-commands) |
| An unchanged file is about to be sent a second time | Replaces the second copy with a reference to the first |
| Search, web page, sub-agent or MCP result is long | Shortens it |
| A noisy command is about to run | Nothing by default. If you turn on `wrap`, it can start the command as `tokwisp run -- ...` |
| A turn or the session ends | Reads token counts from the session log. Only counts are stored |

Claude Code has its own check for repeated reads and often answers "file unchanged" itself. TokWisp acts only when Claude Code would send the text again, for example after the file was saved without a change. In the modes `aggressive` and `extreme`, a file that did change is shown as a diff when it is read again. In both cases the note names the command that prints the full text. Reading the file again is not a way to get it, because Claude Code may then answer "file unchanged" itself.

The first read of a file, and all edits, are never changed. Output of commands such as `cat main.rs` is not changed either, because Claude may edit from it.

## Let Claude read the full text

When lines were left out, the last line names the command that prints them, for example `tw expand <ref>`. In the normal permission mode Claude Code asks you first, and `claude -p` refuses the command because nobody can answer. To allow it, add this rule to `~/.claude/settings.json`:

```json
{
  "permissions": {
    "allow": ["Bash(tw expand *)"]
  }
}
```

The command only prints text that TokWisp stored for the current project. The rule does not cover other `tw` commands.

The rule has to begin with the name that the line shows. That is `tw` if `tw` on your `PATH` is TokWisp, otherwise `tokwisp` (`"Bash(tokwisp expand *)"`), and if neither is there, the full path of the program.

## Failed commands

Claude Code does not let a hook replace the output of a **failed** command. Test failures and build errors are such commands. **With the default settings nothing shortens them:** TokWisp does not touch the output of a failed `npm test` (Claude Code itself cuts it at about 10,000 characters).

They can be shortened only if TokWisp starts the command. That is off by default, and you can turn it on. `auto` does it only in the `bypassPermissions` and `auto` permission modes, `always` in every mode:

```sh
tokwisp config set wrap always
```

**Warning:** A deny rule given on the command line (such as `--disallowedTools`) or set by a server is invisible to a hook, and a rewritten command slips past it. See [`wrap`](configuration.md#wrap-rewriting-commands) before you turn it on.

With `always`, your allow rule `Bash(npm test)` does not match the rewritten command, so Claude Code asks, and `claude -p` refuses it. You can allow the exact form that you see in the prompt. Do not allow `Bash(tokwisp run *)`: it would allow every command. TokWisp does not rewrite a command if a deny or ask rule in your settings files names its program.

## Status line

`tokwisp init` adds a status line if you have none. If you already have one, it stays, and `init` asks whether to show TokWisp next to it. Without a terminal:

```sh
tokwisp init --agent claude --statusline
```

Styles:

```sh
tokwisp config set statusline.style minimal
tokwisp config set statusline.style detailed
```

`tokwisp uninstall` puts your previous status line back.

## Subscriptions and limits

TokWisp does not raise or bypass plan limits. Amounts in dollars are API-equivalent estimates, not savings on a subscription. Anthropic has no public tokenizer for current models, so counts of Claude text are estimates.

## Known limits

- Output above about 30,000 characters is replaced by a preview by Claude Code itself. TokWisp leaves that preview alone.
- `disableAllHooks` turns TokWisp off, status line included. Managed settings can block user hooks.
- If another plugin also rewrites commands or replaces output, one of the two results is lost. `tokwisp doctor` looks for this.

## Remove

```sh
tokwisp uninstall --agent claude
```

For the plugin:

```sh
claude plugin uninstall tokwisp@tokwisp
```
