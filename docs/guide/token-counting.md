---
title: Token counting
description: Which counts are exact, which are estimates, and why Claude counts are always estimates.
order: 16
---

Every number TokWisp shows is either **exact** or an **estimate**, and is labelled that way.

## Three kinds of numbers

| Number | Source | Label |
|---|---|---|
| Tokens your provider billed | The agent's own session log | reported by the provider |
| Text counted with the model's public tokenizer | `o200k_base` or `cl100k_base` on your machine | exact |
| Everything else | A local estimator | estimate |

"Exact" means exact for that piece of plain text. A real request also contains message framing and tool schemas, so no local count equals the bill.

## By provider

| Provider | Public tokenizer | TokWisp |
|---|---|---|
| Anthropic | None for current models | Estimate |
| OpenAI: GPT-5 family, GPT-4o, GPT-4.1, o1, o3, o4-mini, gpt-oss | `o200k_base` | Exact where an exact count is used |
| OpenAI: GPT-4, GPT-3.5 | `cl100k_base` | Exact where an exact count is used |
| OpenAI: GPT-6 family | Not published in `tiktoken` | Estimate |
| Google Gemini | No confirmed public one for current models | Estimate |
| DeepSeek, Mistral, others | Public files exist but are 6 to 34 MB, so they are not bundled | Estimate |

Hooks always use the estimator. Loading an exact vocabulary takes about 50 ms, which is too slow for something that runs on every tool call.

## How the estimator works

It cuts text where the `o200k` pre-tokenizer would cut it, then adds up the average cost of each kind of piece from a fitted table. It is not "characters divided by four".

Error of the total against exact `o200k_base`, on files that were not used for fitting:

| Text | Error | Text | Error |
|---|---|---|---|
| Rust | +4.6% | System log | -0.7% |
| Python | +4.7% | `ls -l` | -0.5% |
| TypeScript | +3.3% | `grep -n` | +7.8% |
| JavaScript | -2.5% | JSON | +0.9% |
| C headers | +8.0% | Markdown | +2.5% |
| English | +3.3% | Chinese | +0.4% |
| Russian | +9.9% | Japanese | -2.1% |
| German | -13.8% | Korean | -2.9% |

The table is measured by `crates/tokens/examples/calibrate.rs` and kept next to the function in `crates/tokens/src/lib.rs`.

## Claude

Anthropic publishes no tokenizer for current Claude models. Its documentation says that Claude 4.7 and later produce about 30% more tokens than earlier Claude models for the same text. The estimator is fitted to an OpenAI encoding, so for Claude the distance to the billed number is unknown. It is likely to be too low.

Two consequences:

- Read a percentage as a comparison of the same text before and after, counted the same way.
- Read an absolute number of saved Claude tokens as an order of magnitude.

The provider's own numbers, read from the session log, are used wherever TokWisp shows what was actually billed.
