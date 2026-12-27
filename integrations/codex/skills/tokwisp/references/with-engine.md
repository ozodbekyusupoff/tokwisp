# With the TokWisp engine

Check once: `tokwisp status`. If the command is missing, work without it. Do not install it unless the user asks (https://tokwisp.web.app).

With hooks installed, run commands normally. Do not add `tw run` yourself: the user's permission rules may not see the command behind it. By default failed commands in Claude Code, and all commands in Codex, Gemini CLI and Cursor, arrive in full, so use the quiet forms in `debugging.md` for tests and builds.

`tw` and `tokwisp` are the same program. Use the name that a `[TokWisp:` line shows.

| Need | Command | MCP tool |
|---|---|---|
| Where things are | `tw map` | `tw_project_map` |
| Files for a task | `tw context "task"` | `tw_context` |
| Signatures of a file | `tw outline FILE` | `tw_outline` |
| One function or type | `tw symbol FILE NAME` | `tw_read` with `symbol` |
| Definition and uses | `tw refs NAME` | `tw_symbols` with `refs` |
| Ranked search | `tw search "words"` | `tw_search` |
| Text that was left out | `tw expand REF --grep TEXT` | `tw_expand` |
| A noisy command, without hooks | `tw run -- CMD` | none |

`tw run` returns the exit code of the command. `tw expand` also takes `--lines 10-40`, `--head N` and `--tail N`; ask for a part before you ask for everything.

An outline is not the source: read the exact lines before you edit them. If a result looks incomplete, expand it.
