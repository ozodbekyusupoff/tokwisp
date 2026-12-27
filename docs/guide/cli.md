---
title: Command line
description: Every tokwisp command with examples.
order: 4
---

`tokwisp` and `tw` are the same program. Most commands take `--json`. `tokwisp help` prints this list in short form.

Exit codes: `0` is success, `1` means something needs attention, `2` is a usage error. `tokwisp run` returns the exit code of the command it ran.

## Set up

| Command | What it does |
|---|---|
| `tokwisp init [--agent a,b] [--yes] [--dry-run] [--statusline]` | Connects your agents. Shows the plan, makes backups, asks first. Running it again changes nothing that is already right |
| `tokwisp status` | Version, mode, size of the data folder, connected agents |
| `tokwisp doctor` | Checks the program, settings, database, each agent and a hook round trip |
| `tokwisp enable`, `tokwisp disable` | Switches everything on or off |
| `tokwisp update [--check]` | Installs the newest release after checking its SHA-256 |
| `tokwisp uninstall [--agent a,b] [--yes] [--dry-run] [--purge]` | Removes what `init` added. `--purge` also deletes the data folder |
| `tokwisp rollback [backup] [--yes] [--dry-run]` | Restores agent settings from a backup |

Agent names: `claude`, `codex`, `cursor`, `gemini`, `opencode`, `vscode`.

## Results

| Command | What it does |
|---|---|
| `tokwisp stats [--today\|--week\|--month\|--all] [--project [id]] [--session id] [--cost]` | Totals: before, after, overhead, net |
| `tokwisp report [--session id]` | One session in detail |
| `tokwisp dashboard [--port n] [--no-open] [--demo]` | Local web page. `--demo` shows invented data in a temporary database |
| `tokwisp benchmark [--mode m] [--fixtures dir] [--out file]` | Measures compression on fixed files. See [Benchmarks](benchmarks.md) |

## Shorten

Run a command and print the short version:

```sh
tokwisp run -- cargo test
tokwisp run --mode aggressive -- npm run build
tokwisp run --query "timeout" -- npm test
```

`--query` keeps lines that match what you are looking for. Several arguments are started directly, without a shell. One quoted argument is run by the shell:

```sh
tokwisp run -- "npm test 2>&1 | grep -v debug"
```

Shorten text you already have:

```sh
npm test 2>&1 | tokwisp compress --command "npm test"
```

Add `--json` to get token counts and the list of techniques instead of the text. `--exit-code n` tells it whether the command failed.

Get the full text back:

```sh
tokwisp expand tw_w4rrtawjh5
tokwisp expand tw_w4rrtawjh5 --lines 40-80
tokwisp expand tw_w4rrtawjh5 --grep FAIL
```

`--head n` and `--tail n` work too. A reference belongs to the project it was made in, and it expires after `retention_days`.

## Read code

| Command | What it does |
|---|---|
| `tokwisp outline <file>` | Signatures with line ranges |
| `tokwisp symbol <file> <name>` | The source of one symbol. `Class.method` works |
| `tokwisp refs <name>` | Where a symbol is defined and used |
| `tokwisp search <query> [--limit n]` | Search by identifier or words |
| `tokwisp map [--budget n]` | Files that the project depends on most, with key symbols |
| `tokwisp context <task> [--budget n]` | The most relevant code for a task. The budget is a number of tokens |

```sh
tokwisp outline src/server.ts
tokwisp symbol src/server.ts startServer
tokwisp context "add a timeout to the upload"
```

Outlines work for JavaScript, TypeScript, Python, Rust, Go, Java, C, C++ and PHP. The project index honours `.gitignore`.

## Settings and data

| Command | What it does |
|---|---|
| `tokwisp mode [name]` | Shows or sets the mode |
| `tokwisp config [get [key] \| set key value \| path]` | See [Configuration](configuration.md) |
| `tokwisp reset` | Default settings |
| `tokwisp cache clear [--project]` | Deletes stored originals and the search index, of all projects or of this one |
| `tokwisp memory [list \| add <kind> <text> \| forget <id> \| clear]` | Notes of this project |

Kinds of notes: `decision`, `task`, `location`, `preference`, `constraint`, `state`, `error`.

```sh
tokwisp memory add decision "Money is stored in cents"
tokwisp memory list
```

The newest notes are added to the context of new sessions in Claude Code and Codex, so keep them few and short.

## Used by agents

`tokwisp hook <agent> <event>`, `tokwisp statusline` and `tokwisp mcp` are started by agents. You do not need to run them.
