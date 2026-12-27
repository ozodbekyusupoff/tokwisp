---
name: tokwisp
description: Spend fewer tokens on coding tasks without losing facts. Use for large files, long logs, noisy tests or builds, wide searches, long sessions, or when the user mentions tokens, cost or context.
license: MIT
metadata:
  version: "0.1.0"
---
# TokWisp

Everything a tool prints is read again on every later step. Keep what decides the next step; leave the rest where it can be found.

1. **Locate, then read.** Search for names with file and line first. Read the matching range, not the whole file. Read small files (under about 200 lines) whole.
2. **Batch.** Put independent lookups in one step.
3. **Quiet at the source.** Use a tool's own quiet or failures-only option. For long output, save it to a temp file and print the exit code, the errors and the tail. Never hide an exit code behind a pipe.
4. **Do not repeat.** Do not re-read what is unchanged and still in context, or re-run a check when nothing changed.
5. **Edit small.** Change the lines that need it. Do not print a file back after editing it.
6. **Answer short.** Give the result, what was checked, what was not.

Correctness comes first. Never drop or paraphrase errors, warnings, paths, line numbers, failing assertions, security notices or exit codes. If a short view leaves doubt, read the full text: one wrong step costs more than it saved. Do not skip a test, a caller or a requirement to save tokens.

A line starting with `[TokWisp:` means text was left out and is stored. Run the command it shows only if you need that text.

Read one of these only when the task needs it:
- Unknown code base: [references/exploration.md](references/exploration.md)
- Failing test, build or long log: [references/debugging.md](references/debugging.md)
- Change over many files: [references/editing.md](references/editing.md)
- Reports, handoffs, subagents: [references/communication.md](references/communication.md)
- `tokwisp` or `tw_*` tools are available: [references/with-engine.md](references/with-engine.md)
