---
title: Privacy
description: What TokWisp stores, where, for how long, and when it uses the network.
order: 19
---

TokWisp runs on your machine. There is no account, no telemetry, no crash reporting and no server that receives your data.

## Network

TokWisp opens a network connection only for `tokwisp update`, and only when you type it. The command downloads the list of checksums and, if there is a newer version, the program from GitHub Releases. As with any download, GitHub sees your IP address; the request also names your TokWisp version.

Hooks, the MCP server, compression, statistics and the dashboard make no outgoing connection. The dashboard listens on `127.0.0.1` only.

The install script, `npx`, the plugin commands of your agent and `npx skills` are separate programs that download files. `npx skills` sends its own anonymous telemetry unless you set `DISABLE_TELEMETRY=1`.

Your agent still sends its conversation to the model provider, as it did before.

## What is stored

Everything is in one folder: `$TOKWISP_HOME`, or `~/.tokwisp` if that is not set. Only your user account can read it.

| Data | Content | Removed |
|---|---|---|
| Originals | The full text behind a `[TokWisp: ...]` line, compressed, with known credential formats replaced | After `retention_days`, or when the store exceeds `max_store_mb` |
| Events | Time, agent, model, project id, tool or command family, token counts, techniques | With `tokwisp uninstall --purge`, or from the dashboard |
| Usage | Token counts per response, read from the agent's session log. No prompt or answer text | Same |
| Notes | Only what you or your agent saved as a memory | After `memory_days`, or with `tokwisp memory clear` in that project |
| Code index | Names, lines and text of files in projects where you used the code tools | With `tokwisp cache clear` |
| Settings and backups | Your configuration, and copies of agent settings files made before a change | With `tokwisp uninstall --purge` |

A command family is the program and its subcommand, such as `Bash:npm test`. Arguments are not stored in events. A project id is the folder name plus a hash of its path.

## Credentials

With `redact` on (the default), known credential formats are replaced by `[redacted:<type>]` before an original or a note is written to disk. This is pattern matching. It lowers the risk; it cannot recognise every secret. If a command prints secrets, exclude it:

```sh
tokwisp config set exclude '["vault","printenv"]'
```

Redaction applies to what TokWisp stores. It does not remove a secret from what the agent sends to the model.

## See and delete it

```sh
tokwisp status
tokwisp cache clear
tokwisp memory clear
tokwisp uninstall --purge
```

`tokwisp memory clear` deletes the notes of the current project only. The dashboard has a Privacy page that shows the size of the store and has delete buttons; they work for all projects.
