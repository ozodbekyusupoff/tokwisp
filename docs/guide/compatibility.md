---
title: Compatibility
description: What TokWisp can and cannot change in each agent, and how well each integration is tested.
order: 13
---

An agent decides what a third-party tool may touch. TokWisp uses only documented extension points, so the result differs per agent.

Facts on this page were checked on 2026-12-27 against vendor documentation and, where noted, source code. The full notes with links are in [docs/research](https://github.com/ozodbekyusupoff/tokwisp/tree/main/docs/research).

## Status levels

| Status | Meaning |
|---|---|
| Stable | The team tests it end to end in the real agent. |
| Beta | The key mechanism was observed in the real agent, but not every path was. |
| Experimental | Built from documentation or source code. Adapter tests exist; it was not run inside the live agent. |
| Planned | No integration yet. |

## Matrix

| Agent | Shorten output after the command | Rewrite the command before it runs (off by default) | MCP tools | Status |
|---|---|---|---|---|
| Claude Code 2.1.121 or later | Yes, for successful calls of every tool | Yes | Yes | Stable |
| Codex CLI | No clean way: a replaced result is recorded as a failed call | Yes | Yes | Beta |
| Copilot in VS Code, Copilot CLI | Yes, for successful calls | Yes | Yes | Experimental |
| OpenCode 1 and 2 | Yes | Yes | Yes | Experimental |
| Gemini CLI | No clean way: a replaced result is shown to the model as blocked | Yes | Yes | Experimental |
| Cursor | Only output of MCP tools | Yes | Yes | Experimental |
| Grok Build TUI | No | Not documented | Yes, by hand | Planned |

"Rewrite" means that a noisy command such as `npm test` is started as `tokwisp run -- npm test`. The [`wrap`](configuration.md#wrap-rewriting-commands) setting controls it, and its default is `never`. So with the default settings TokWisp shortens no failed command in Claude Code, and no command output at all in Codex, Gemini CLI and Cursor. Read the warning there before you turn it on.

## What no integration can do

- **Replace the output of a failed command after the fact in Claude Code.** The hook for failed calls can only add text. With the default settings nothing shortens them. They are shortened only when they were started through `tokwisp run`.
- **Shorten what is already in the conversation.** Agents offer no hook for it, and it would break the provider's prompt cache.
- **Change your prompt, the system prompt or the agent's own tool descriptions.**
- **Raise or bypass a subscription limit.** Less text goes in; the limit stays what your provider set.
- **See traffic of hosted agents.** Cloud sessions run on the vendor's machines. Local hooks do not run there unless the vendor supports it.

## Details per agent

### Claude Code

- Tested on macOS with Claude Code 2.1.280 and scripted answers instead of a model: shortened output of a successful command, a failed command with and without `tokwisp run`, repeated reads, session context, permission rules, and the plugin. No result with a real model has been published yet; see [Benchmarks](benchmarks.md).
- `PostToolUse` with `updatedToolOutput` replaces the result before it is first sent. All tools since 2.1.121; earlier versions allow it for MCP tools only.
- `PreToolUse` with `updatedInput` rewrites the command. TokWisp returns no permission decision, so your normal approval flow judges the new command.
- Output above about 30,000 characters is already replaced by a short preview by Claude Code itself. TokWisp leaves that preview alone and does not count it as a saving.
- A plugin cannot install a status line. `tokwisp init` can.

### Codex CLI

- `PreToolUse` rewriting was observed on 0.147.0 with a local mock server. Behaviour on 0.180.0 is known from its source and documentation.
- Codex requires `permissionDecision: "allow"` next to a rewritten command. By the order of the code, sandbox and approval checks still see the rewritten command; that was not tested in the interactive approval screen.
- New hooks do nothing until you approve them in `/hooks`.
- In the workspace sandbox a wrapped command may not be able to write to the TokWisp data folder. If the original cannot be stored, the original text is sent.

### Copilot

- Applies to the Copilot harness that VS Code, Copilot CLI and the Copilot app share. The older Local harness cannot replace output and is not a target.
- A crashing `preToolUse` hook denies the tool call in Copilot. TokWisp always exits with 0 there. Do not commit its hook file to a shared repository: for a teammate without the binary, every matching call would be denied.

### OpenCode

- Version 1 and 2 have different plugin APIs. V1 hands built-in tool output to plugins after its own truncation.

### Gemini CLI

- After a rewritten command Gemini CLI adds one line to the result saying that a hook changed the parameters. It costs roughly 20 tokens per call and cannot be turned off by a hook.

### Cursor

- Shell, file and search output cannot be replaced.
- Cursor also loads hooks from Claude Code settings files. TokWisp never wraps a command twice.
- Whether a rewritten command changes the approval prompt is not confirmed by the documentation.
