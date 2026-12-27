---
title: Configuration
description: Every setting with its default, modes, project files and environment variables.
order: 3
---

Settings live in `config.json` in the TokWisp folder (`~/.tokwisp`, or `$TOKWISP_HOME`). The defaults are meant to be left alone.

```sh
tokwisp config
tokwisp config get mode
tokwisp config set min_tokens 400
tokwisp config set exclude '["vault","printenv"]'
tokwisp reset
```

`tokwisp config path` prints the folder. `reset` returns to the defaults and keeps your previous status line command.

## Settings

| Key | Default | Meaning |
|---|---|---|
| `version` | `1` | Format version of the file. Do not change it |
| `enabled` | `true` | `false` makes every hook and wrapper pass text through. Same as `tokwisp disable` |
| `mode` | `"balanced"` | How much is left out: `safe`, `balanced`, `aggressive`, `extreme`, `auto` |
| `extreme_opt_in` | `false` | `extreme` works only when this is `true` |
| `min_tokens` | `200` | Results below this estimated size are not touched |
| `retention_days` | `14` | Stored originals are deleted after this many days |
| `max_store_mb` | `512` | When originals take more space than this, the oldest are deleted |
| `memory_days` | `90` | Notes are deleted after this many days |
| `redact` | `true` | Replace known credential formats before originals and notes are stored |
| `exclude` | `[]` | Programs whose output is never shortened, for example `["vault"]` |
| `wrap` | `"never"` | When a hook may start a noisy command through `tokwisp run`: `never`, `auto`, `always`. Read [the warning](#wrap-rewriting-commands) before you change it |
| `statusline.style` | `"compact"` | `minimal`, `compact` or `detailed` |
| `statusline.theme` | `"wisp"` | `wisp` (colour), `mono` or `none` |
| `statusline.ascii` | `false` | Use plain ASCII characters |
| `statusline.chain` | `null` | Your previous status line command. `init` fills it; its output stays in front |
| `dashboard_port` | `7420` | Port of the local dashboard |
| `pricing_override` | `null` | Path of a JSON file with your own prices, merged over the built-in ones |

An unknown key or a wrong value is an error, so a typing mistake does not pass silently.

## Modes

| Mode | What it does |
|---|---|
| `safe` | Removes only terminal codes, redrawn progress frames, extra blank lines and exact repeats |
| `balanced` | Also shortens passed tests, build progress, library stack frames, similar log lines, unchanged diff context and long lists |
| `aggressive` | Keeps less of long results, groups similar lines in any text, and shows a file that is read again after a change as a diff |
| `extreme` | The smallest result. Needs `extreme_opt_in` |
| `auto` | Chooses one of the others for each result by its kind, size and exit code |

Errors, warnings, failed assertions, paths with line numbers and exit codes are kept in every mode.

```sh
tokwisp mode auto
```

To allow `extreme`:

```sh
tokwisp config set extreme_opt_in true
tokwisp mode extreme
```

## `wrap`: rewriting commands

Some output can be shortened only if TokWisp starts the command. This is true for **failed** commands in Claude Code and for all commands in Codex, Gemini CLI and Cursor. A hook can turn `npm test` into `tokwisp run -- npm test`. You have to turn that on:

| Value | When commands are rewritten |
|---|---|
| `never` (default) | Never. TokWisp then shortens no failed command in Claude Code, and no command at all in Codex, Gemini CLI and Cursor |
| `auto` | Only when Claude Code or Codex reports that it runs without asking (`bypassPermissions` or `auto`). Other agents do not report this, so nothing is rewritten there |
| `always` | Every command on the built-in list |

**Warning: a rewritten command can slip past a deny rule.** Permission rules look at the text of a command. TokWisp reads the rules in your settings files and leaves a command alone if one of them names its program. It cannot see a deny rule that was given on the agent's command line, such as `--disallowedTools`, or one that a server sets for your organisation. Such a rule does not recognise the rewritten command, so a command that you forbade can run. With `auto` nobody is asked either. Do not use `auto` or `always` together with rules of that kind.

An allow rule such as `Bash(npm test)` does not match the rewritten command either, so with `always` the agent may ask you more often.

The built-in list holds test, build, install and lint commands such as `cargo test`, `npm ci`, `pytest`, `go build`, `tsc` and `docker build`. A command is left alone if its program is not on the `PATH`, if it is compound, uses pipes, variables or substitutions, watches files, runs in the background, or if a deny or ask rule in your settings files names its program.

The rewritten command holds the full path of the program. If you set `always` in Claude Code, you can allow the exact form that the prompt shows, for example `Bash(/Users/you/.local/bin/tokwisp run -- npm test)`. Never allow that path with `run *`: it would allow every command.

## Project file

A `.tokwisp.json` in the project root can set four keys for that project:

```json
{
  "mode": "safe",
  "min_tokens": 500,
  "exclude": ["terraform"],
  "enabled": true
}
```

Because a repository is untrusted, it can do nothing else. It can switch TokWisp off but not on, it adds to your `exclude` list, and it cannot opt in to `extreme`.

## Environment variables

| Variable | Meaning |
|---|---|
| `TOKWISP_HOME` | Data folder, instead of `~/.tokwisp` |
| `TOKWISP_DISABLE=1` | Pass everything through in this process |
| `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `COPILOT_HOME`, `XDG_CONFIG_HOME` | Respected when TokWisp looks for agent settings |
