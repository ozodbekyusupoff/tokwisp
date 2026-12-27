---
title: Algorithms
description: How output is recognised and shortened, technique by technique.
order: 15
---

All compression is rule-based. No model is involved.

## Order of work

1. **Clean.** Terminal codes are removed. A line that was redrawn many times is kept in its last state, plus any earlier state that reported a problem.
2. **Detect.** The command name and the text decide the kind: test, install, build, lint, git diff, git log, git status, JSON, log, listing, search, table, source or plain text. One output can have several kinds.
3. **Mark.** Lines that carry diagnostics are marked: errors, warnings, failed assertions, places such as `src/a.rs:12`, and messages from the tool itself. Lines that match `--query` are marked too. Words are judged in context, so `0 errors` and `src/error.rs` do not count as errors.
4. **Filter.** Each filter may remove lines that are not marked. A marked line can be removed only if it is an exact repeat or if the grammar of the tool proves that it is harmless, such as `ok` in front of a test named "throws an error".
5. **Render.** Each gap gets a short note, such as `… 32 passed tests`.
6. **Compare.** If the result is not smaller, the original is used.

## Techniques

These names appear in `tokwisp stats`, in the dashboard and in `compress --json`.

| Technique | What is left out |
|---|---|
| `ansi` | Colours, cursor movement, redrawn frames, blanks at line ends |
| `blank-lines` | More than one empty line in a row |
| `dedupe-lines`, `dedupe-blocks` | Lines or groups of lines that repeat |
| `progress` | Download, compile and progress lines |
| `noise` | Hints and notices that do not affect the result |
| `passed-tests` | Names of tests that passed, and test runner lines. Their number is kept |
| `stack-trace` | Frames inside libraries. Frames in your code stay |
| `code-frames` | Source excerpts that a tool prints repeatedly |
| `log-level`, `log-template` | Log lines of low importance, and lines that differ only in numbers, times or ids |
| `git-status`, `git-log`, `git-diff` | Hints and details that git repeats |
| `diff-context`, `diff-body` | Unchanged lines around a change; long bodies in the stronger modes |
| `generated-files` | Bodies of lock files and generated files in a diff |
| `json-compact`, `json-shape`, `json-text` | White space; repeated array items after the first ones; long strings |
| `table-rows` | Healthy rows of long tables. Rows with a problem stay |
| `listing`, `group` | Permissions, owners and dates in `ls -l` output, and a path that is the same for many lines: it is written once above them |
| `packages` | Names in long lists of installed packages. Their number is kept |
| `search-limit` | Search matches and file names after the first ones per file or folder |
| `long-lines` | The middle of very long lines |
| `window` | The middle of long text that has no better structure |
| `unchanged-read` | A file that is sent a second time and did not change |
| `changed-read` | The unchanged part of a file that is read again after a change (`aggressive` and `extreme`) |

## `auto` mode

`auto` picks a mode for each result from its kind, its size and the exit code. Source code is treated most carefully. Failed commands get a milder mode than successful ones of the same size.

## References

An original is stored once per project, compressed with zstd, under a name made from the project and the text: `tw_` and ten characters. The same text in the same project gives the same reference.

## Code tools

Outlines and symbols come from a syntax parser, not from patterns. The project index is updated only for files whose size or modification time changed. Search looks for exact symbol names first and then ranks text with BM25. `map` ranks files by how much of the project depends on them.

## What can go wrong

Rules know common tools. An unusual tool may print an error in a form that no rule recognises, in the middle of a long text. Then it can be left out of the short version. The marker line shows that something is missing, and the full text is one command away. If you find such a case, please [report it](https://github.com/ozodbekyusupoff/tokwisp/issues) with a sample. It becomes a test.
