---
title: Troubleshooting
description: Common problems and how to solve them.
order: 21
---

Start here:

```sh
tokwisp doctor
```

It names most problems and prints the fix.

## `tokwisp: command not found`

The program is in `~/.local/bin`, which is not on your `PATH`. Add this line to your shell profile and open a new terminal:

```sh
export PATH="$HOME/.local/bin:$PATH"
```

## Nothing is shortened

1. Restart the agent after `tokwisp init`.
2. `tokwisp status` must say `on`, and the agent must be `connected` or `plugin`.
3. In Codex, open `/hooks` and approve TokWisp.
4. Small results are not touched. The limit is `min_tokens`, 200 by default.
5. In Codex, Cursor and Gemini CLI command output is not shortened with the default settings. TokWisp would have to start the command, which needs [`wrap`](configuration.md#wrap-rewriting-commands). Read the warning there first.
6. In Claude Code, `disableAllHooks` or a managed policy may block hooks.

## Failed tests are still long

In Claude Code this is expected: with the default settings nothing shortens the output of a failed command. See [Failed commands](claude-code.md#failed-commands).

## The agent asks for permission more often

This can happen after `wrap` was set to `always`: a rewritten command does not match your allow rule. Go back to the default, or allow the exact form that the prompt shows.

```sh
tokwisp config set wrap never
```

## Claude cannot run `tw expand`

Claude Code asks before it runs the command, and `claude -p` refuses it. [Allow it](claude-code.md#let-claude-read-the-full-text). The rule has to begin with the name that the last line shows: `tw`, `tokwisp` or a full path. If the answer is `command not found`, the shell of the agent has another `PATH` than the hook; add the folder of `tokwisp` to it.

## Something important was left out

Get the full text with the reference in the last line:

```sh
tokwisp expand tw_w4rrtawjh5
```

Then use a milder mode, or exclude the program:

```sh
tokwisp mode safe
tokwisp config set exclude '["mytool"]'
```

Please report it, so the rule can be fixed.

## `unknown, expired, or from another project`

A reference works only inside the project where it was made, and only for `retention_days`. Run `tokwisp expand` in that project folder, or run the command again.

## `tw` starts another program

Some systems have another program with that name. The installer does not replace it. Use `tokwisp` instead. Shortened text then names `tokwisp expand`, so the agent does not start the wrong program.

## A settings file could not be read

`init` leaves an agent alone if its settings file is not valid. Fix the file and run `tokwisp init` again.

## The status line is missing

- `init` keeps your own status line unless you agree. Run `tokwisp init --agent claude --statusline`.
- The Claude Code plugin alone cannot add one.

## Switch it off to compare

```sh
tokwisp disable
```

Or for one session:

```sh
TOKWISP_DISABLE=1 claude
```

## Report a bug

Open an [issue](https://github.com/ozodbekyusupoff/tokwisp/issues) with the output of `tokwisp doctor` and `tokwisp --version`. Remove private paths and names first. Report security problems [privately](https://github.com/ozodbekyusupoff/tokwisp/blob/main/SECURITY.md).
