---
title: Skill
description: The TokWisp skill, what it tells the agent and where it works.
order: 5
---

The skill is a short text with working rules for the agent: find before reading, read the matching range, batch lookups, do not repeat checks, answer briefly, and never drop errors to save tokens.

It is separate from the program. It changes how the agent works; the program changes what the agent has to read. Each works without the other.

## Install

With the Claude Code plugin it is included. For other agents:

```sh
npx skills add ozodbekyusupoff/tokwisp
```

`skills` is a separate tool that needs Node.js. It sends anonymous telemetry unless you set `DISABLE_TELEMETRY=1`.

By hand: copy the folder [`skills/tokwisp`](https://github.com/ozodbekyusupoff/tokwisp/tree/main/skills/tokwisp) to one of these places.

| Agent | Your account | One project |
|---|---|---|
| Claude Code | `~/.claude/skills/tokwisp` | `.claude/skills/tokwisp` |
| Codex and other agents that use the shared folder | `~/.agents/skills/tokwisp` | `.agents/skills/tokwisp` |

Do not install the skill twice for one agent, for example through the plugin and by hand.

## What it costs

The name and description are part of every session's context. The body is loaded only when the agent decides that a task needs it, and the files in `references` only when the body points to them.

## Limits

A skill is advice. The model may ignore it. The effect on complete tasks has to be measured, not assumed; see [Benchmarks](benchmarks.md).
