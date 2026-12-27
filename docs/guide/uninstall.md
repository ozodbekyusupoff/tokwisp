---
title: Uninstall
description: Remove TokWisp and restore your agent settings.
order: 22
---

## Turn it off for a while

```sh
tokwisp disable
tokwisp enable
```

For one shell session, set `TOKWISP_DISABLE=1`. Every hook and wrapper then passes text through unchanged.

## Remove it

```sh
tokwisp uninstall
```

This removes exactly the entries that `init` added to agent settings and restores your previous status line. Your statistics stay. To delete the data folder too:

```sh
tokwisp uninstall --purge
```

The program itself stays until you delete it. After the install script that is:

```sh
rm ~/.local/bin/tokwisp ~/.local/bin/tw
```

On Windows the files are `tokwisp.exe` and `tw.exe` in the same folder. Delete `tw` only if it is TokWisp; `tw --version` tells you. A copy that `npx` downloaded is in `~/.tokwisp/bin`. `--purge` leaves it there, so delete that folder too.

Neither command asks the agents to forget a plugin that you installed through the agent. For the Claude Code plugin, run:

```sh
claude plugin uninstall tokwisp@tokwisp
claude plugin marketplace remove tokwisp
```

## Undo a change to settings

`init` copies each settings file before it changes it. To go back to a copy:

```sh
tokwisp rollback
```

Edits you made after that copy are lost for the restored files. `uninstall` is the better choice if you only want TokWisp out.
