---
title: Security model
description: What TokWisp trusts, what it does not, and how it limits damage.
order: 20
---

TokWisp sits between tools and an agent, so it sees untrusted text and private data. This page says how it handles both. To report a vulnerability, see [SECURITY.md](https://github.com/ozodbekyusupoff/tokwisp/blob/main/SECURITY.md).

## Trust

| Input | Trusted? |
|---|---|
| Your global configuration in the TokWisp folder | Yes |
| Commands you or your agent start with `tokwisp run` | They run with your permissions, exactly as without TokWisp |
| `.tokwisp.json` in a repository | Partly. It can set only `enabled`, `mode`, `min_tokens` and `exclude` |
| Tool output, source files, web pages, MCP results | No. They are text to shorten, never instructions or code |

## Rules

1. **Fail open.** If a hook meets an error, an unknown format or a timeout, it prints nothing and exits with 0. The agent continues with the original text. (Cursor and Copilot expect an answer, so they get an empty object.)
2. **No silent loss.** When content is left out, the original is stored first and the text ends with a reference. If storing fails, the original is sent.
3. **Diagnostics stay.** Errors, warnings, failed assertions, paths with line numbers and exit codes are kept in every mode. Detection works by rules, so an unusual format can be missed; the reference always leads to the full text.
4. **No approval on your behalf.** This matters only if you turned on `wrap`. In Claude Code a rewritten command carries no permission decision. Your rules and prompts apply to it. **Codex is different:** it accepts a rewritten command only with the answer "allow". Its sandbox and approval checks still run, but they see the rewritten command.
5. **No rewritten commands by default.** `wrap` is `never`, because a deny rule cannot see a command behind `tokwisp run`. If you turn it on, a command is left alone when a deny or ask rule in your settings files names its program. TokWisp cannot see rules that you give on the command line, such as `--disallowedTools`, or rules that a server sets; a rewritten command slips past those. Keep `never` if you rely on them. Compound commands, substitutions and anything outside a fixed list of test, build, install and lint commands are never rewritten.
6. **Exact source.** File contents and edits are not shortened by hooks. There is one exception: a file that was already read in the same session. If it did not change, the second copy can be replaced by a reference to the first. If it changed, the modes `aggressive` and `extreme` show a diff.

Never add `Bash(tokwisp run *)` or `Bash(tw run *)`, with or without a path, to an allow list. It would allow every command. Allow only complete commands, for example `Bash(/Users/you/.local/bin/tokwisp run -- npm test)`. `Bash(tw expand *)` is safe to allow: it only prints stored text.

## Prompt injection

A repository or web page can contain text that is aimed at the agent. TokWisp does not execute or interpret it, and it does not claim to filter it either. Shortened output can still contain hostile text, just as the original did. A tool can also print a line that looks like a TokWisp marker; such output is not shortened, and an invented reference opens nothing.

## Dashboard

- Listens on `127.0.0.1` only.
- Refuses requests whose `Host` is not that address or `localhost` with the right port. This blocks DNS rebinding.
- Needs a random token that is new on every start. The page gets it in the URL fragment, which browsers do not send to servers.
- Sends no CORS headers, so other sites cannot read its answers.

A program that runs as your user can read the TokWisp folder and talk to the dashboard. TokWisp does not protect against that.

## MCP server

It speaks over standard input and output, not over a network port. Paths outside the project root and files that usually hold secrets, such as `.env` and private keys, are refused. The only command it starts is `git`, for `tw_diff`, with external diff programs switched off. No tool writes to your project.

## Updates

`tokwisp update` runs only when you start it. It downloads a release from GitHub and checks its SHA-256 before it replaces the binary. The checksum comes from the same release, so it detects a damaged download, not a compromised GitHub account.
