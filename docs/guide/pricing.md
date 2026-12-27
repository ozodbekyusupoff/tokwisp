---
title: Pricing
description: Where prices come from and how an API-equivalent estimate is calculated.
order: 17
---

TokWisp is free. This page is about the model prices it uses to translate tokens into money.

## API-equivalent estimate

Every amount is an **API-equivalent estimate**: what the tokens would cost at the public API price. On a subscription you do not pay per token, so nothing was "saved" on your bill. Less text may let you do more before a limit; TokWisp does not measure that.

## Where prices come from

Prices are stored in [`packages/pricing/pricing.json`](https://github.com/ozodbekyusupoff/tokwisp/blob/main/packages/pricing/pricing.json) and built into the binary. They were read from the official price pages of Anthropic, OpenAI, Google, DeepSeek and Mistral, and from the OpenRouter model list, on 2026-12-27. The `version` field is that date.

- An unknown model gets tokens and no price. TokWisp never guesses from a similar name.
- Batch discounts, fast modes, regional surcharges and prices of cloud resellers are not included.
- For models with peak hours the base price is the off-peak one.

## Calculation

A token that is left out of a tool result saves once when it would first have been sent, and again each time the conversation would have been re-read from the cache.

```text
first pass   = net tokens × cache write price (5 min), or input price if there is none
with rereads = first pass + net tokens × cache read price × (later responses in the session - 1)
baseline     = actual cost + with rereads
```

- *Net tokens* already has the marker lines and other text that TokWisp adds subtracted.
- *Later responses* counts responses the provider reported after the event. It stops at the next compaction when that is known. The first of them is the one that would have sent the tokens for the first time. *First pass* already covers it, so one is subtracted, and the result is never below zero.
- *Actual cost* uses the provider-reported usage from the session log. Without a log there is no actual cost.

Cached tokens are cheap. On current Claude models a cache read costs 0.025 to 0.1 times the input price. That is why TokWisp does not multiply saved tokens by the full input price on every turn; doing so would inflate the result many times.

## Saved tokens are not saved money

If a shortened result makes the agent run one more step, that step re-reads the whole conversation and can cost more than was saved. Expansions are therefore recorded as overhead, and negative results are shown. Only a comparison of complete tasks shows what happens to the bill; see [Benchmarks](benchmarks.md).

