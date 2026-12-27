---
title: FAQ
description: Short answers to common questions.
order: 23
---

## Is it really free?

Yes. MIT licence, no paid tier, no account, no usage limit.

## Does it make my subscription last longer?

It can put less text into the conversation. It does not raise, reset or bypass any limit. How providers translate tokens into limits is not public, so TokWisp makes no promise about it.

## How much will I save?

It depends on how much of your work is noisy command output. A long test log shrinks a lot; a short answer or a source file does not. Look at your own numbers with `tokwisp stats`, and see [Benchmarks](benchmarks.md) for measured results. Fewer tokens in one tool result do not mean the same percentage off the bill.

## Can it make the agent worse?

It can, if something important is left out. TokWisp keeps errors, paths, line numbers and exit codes, stores the original and tells the agent how to get it. In Claude Code, [allow that command](claude-code.md#let-claude-read-the-full-text) so that it can. If you see a wrong decision that was caused by a shortened result, please [open an issue](https://github.com/ozodbekyusupoff/tokwisp/issues) with the command.

## Does it break the prompt cache?

No text that was already sent is changed. A result is shortened before it enters the conversation for the first time. The text added at session start is fixed, apart from notes you saved.

## Why are failed commands in Claude Code not shortened?

Claude Code lets a hook replace the output of successful calls only, so with the default settings nothing shortens a failed one. It would have to be started through `tokwisp run`. The `wrap` setting can do that for you, but it is off by default: a rewritten command can slip past a deny rule that TokWisp cannot see. See [`wrap`](configuration.md#wrap-rewriting-commands).

## Why is nothing shortened in Codex, Gemini CLI and Cursor?

They have no clean way to replace the output of a finished command. TokWisp can only start the command itself, and that is off by default for the same reason. MCP results in Cursor and the `tw_*` tools work without it.

## Does it use a model to summarise?

No. All compression is done by fixed rules on your machine. The same input gives the same output.

## Does my code leave my machine?

Not through TokWisp. Your agent talks to its provider as before. See [Privacy](privacy.md).

## Is it on npm?

No. TokWisp is not published on the npm registry. `npx -y github:ozodbekyusupoff/tokwisp init` runs it from the GitHub repository. A package called `tokwisp` on the registry would not be ours.

## What is `tw`?

The same program with a shorter name.

## Can I use it without an agent?

Yes: `npm test 2>&1 | tokwisp compress`, or `tokwisp run -- npm test`.

## Can I use it together with a similar tool?

Use only one tool that rewrites commands or replaces output. When two hooks change the same call, the agent keeps one result, and which one is not defined.
