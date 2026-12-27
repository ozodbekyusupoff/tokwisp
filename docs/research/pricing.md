# API pricing and tokenizers (verified 2026-12-27)

Data file: `packages/pricing/pricing.json`. All prices are USD per 1M tokens, standard (non-batch, non-fast) tier, global routing.
Every number in the JSON was parsed by script from the page downloaded on 2026-12-27, not typed by hand or recalled.
"UNCONFIRMED" marks anything no official source stated.

## 1. Sources

| Provider | Price page | Raw form used |
| --- | --- | --- |
| Anthropic | https://platform.claude.com/docs/en/about-claude/pricing | append `.md` |
| OpenAI | https://developers.openai.com/api/docs/pricing | append `.md` |
| Google Gemini | https://ai.google.dev/gemini-api/docs/pricing | append `.md.txt`; `ai.google.dev` now redirects (301) to `aistudio.google.com/docs/...`, so follow redirects |
| DeepSeek | https://api-docs.deepseek.com/quick_start/pricing | HTML |
| Mistral | https://docs.mistral.ai/inference/pricing (`mistral.ai/pricing/api/` redirects here) | HTML |
| OpenRouter | https://openrouter.ai/api/v1/models | JSON, no key needed |

## 2. JSON schema

Path: `providers.<provider>.models.<official-id>`. Provider keys: `anthropic`, `openai`, `google`, `deepseek`, `mistral`, `openrouter`.

| Field | Type | Meaning |
| --- | --- | --- |
| `name` | string | Display name |
| `aliases` | string[] (may be empty) | Other accepted IDs with the same price |
| `input`, `output` | number, always present | Uncached input, output (thinking tokens bill as output) |
| `cache_read` | number, optional | Cached input |
| `cache_write_5m`, `cache_write_1h` | number, optional | Anthropic cache writes |
| `cache_write_30m`, `cache_write_12h` | number, optional | **Added.** OpenAI cache writes, GPT-5.6 and later |
| `cache_write` | number, optional | **Added.** OpenRouter write price whose TTL the JSON does not state (only `qwen/qwen4-max`) |
| `long_context` | object, optional | `above_input_tokens` plus the replacement prices |
| `peak` | object, optional | **Added.** DeepSeek peak-hour prices: `utc_hours`, `utc_weekdays`, `input`, `output`, `cache_read` |
| `scheduled` | array, optional | **Added.** Published future prices: `from` (date) plus the replacement prices |

The five added kinds of field exist because the requested shape could not hold published facts: OpenAI has no 5m or 1h write,
and DeepSeek has two prices by hour. `long_context` also carries the cache-write fields for the same reason.
Consequences for the Rust types:

- Every price except `input` and `output` is `Option<f64>`. No field is ever `null`.
- Do not use `deny_unknown_fields`, so later price files stay readable by older binaries.
- `0` never appears; an absent field is not "free" (see 3.3).

Example with the extras:

```json
"gpt-6.2-sol": {
  "name": "GPT-6.2 Sol", "aliases": [],
  "input": 2, "output": 10, "cache_read": 0.1,
  "cache_write_30m": 2.5, "cache_write_12h": 5,
  "long_context": { "above_input_tokens": 272000, "input": 4, "output": 15,
                    "cache_read": 0.2, "cache_write_30m": 5, "cache_write_12h": 10 }
}
```

## 3. Cost rules

### 3.1 Long context replaces, it does not add

The whole request moves to the higher prices, output included. The comparison is strictly greater than `above_input_tokens`.

| Provider | Threshold | What counts | Source |
| --- | --- | --- | --- |
| Anthropic, Haiku 5.5 only | over 100,000 | All input, including cache reads and writes | Anthropic pricing, "Long context pricing" |
| Anthropic, 4.6 and later except Haiku 5.5 | none, 1M at standard price | - | same |
| OpenAI, models with Long rates | above 272,000 | Input including cached input | OpenAI pricing, top note |
| Gemini 3.1 Pro Preview | > 200k | Prompt tokens | Gemini pricing |
| OpenRouter | `min_prompt_tokens`, "strictly greater" | Total prompt tokens | https://openrouter.ai/docs/guides/overview/models |

The old "Claude doubles above 200k" rule must not be coded. The current page prices a 900k request like a 9k one.

### 3.2 Usage fields differ: avoid double counting

| Provider | Fields | Uncached input |
| --- | --- | --- |
| Anthropic | `input_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`, `cache_creation.ephemeral_5m_input_tokens`, `cache_creation.ephemeral_1h_input_tokens` | `input_tokens` as is (**excludes** cache) |
| OpenAI Responses | `input_tokens`, `input_tokens_details.cached_tokens`, `.cache_write_tokens`, `.cache_write_tokens_details.ttl_30m_tokens`, `.ttl_12h_tokens` | `input_tokens - cached_tokens - cache_write_tokens` |
| Gemini Interactions | `total_input_tokens`, `total_cached_tokens`, `total_output_tokens`, `total_thought_tokens`, `total_tool_use_tokens` | `total_input_tokens - total_cached_tokens` (cached is "the cached part of the prompt") |
| Gemini generateContent (`usageMetadata`) | `promptTokenCount`, `cachedContentTokenCount`, `candidatesTokenCount`, `thoughtsTokenCount`, `toolUsePromptTokenCount` | `promptTokenCount - cachedContentTokenCount` |
| DeepSeek | `prompt_cache_hit_tokens`, `prompt_cache_miss_tokens` | `prompt_cache_miss_tokens` |
| Mistral | `prompt_tokens`, `prompt_tokens_details.cached_tokens` | `prompt_tokens - cached_tokens` |

- Anthropic long-context test: `cache_read_input_tokens + cache_creation_input_tokens + input_tokens` against the threshold.
  Source: https://platform.claude.com/docs/en/build-with-claude/prompt-caching
- OpenAI's own example: 12,000 input, 4,000 cached, 7,000 written, so 1,000 ordinary. Write rates are totals, not surcharges.
  Source: https://developers.openai.com/api/docs/guides/prompt-caching
- Gemini sources: https://ai.google.dev/gemini-api/docs/tokens and https://ai.google.dev/gemini-api/docs/caching.
- **Gemini billed output = `total_output_tokens + total_thought_tokens`** (generateContent: `candidatesTokenCount + thoughtsTokenCount`).
  Thinking is NOT inside the output count. Google: "response pricing is the sum of output tokens and thinking tokens"; its samples add up only
  this way (7 input + 23 output + 49 thought = 79 total). Do not add thinking for OpenAI or Anthropic: there it is a breakdown of `output_tokens`.
  Sources: https://ai.google.dev/gemini-api/docs/thinking#pricing and https://ai.google.dev/api/interactions-api
  `total_tool_use_tokens` is also a separate count; how it is billed is UNCONFIRMED.
- DeepSeek source: https://api-docs.deepseek.com/guides/kv_cache
- Mistral source: https://docs.mistral.ai/inference/conversations/advanced/prompt-caching

### 3.3 Absent fields

- `cache_read` absent (Mistral Small 4, Ministral 3): the page shows `-`. Fall back to `input`; never treat it as free.
- `cache_write_*` absent: for OpenAI before GPT-5.6 the docs say there is no additional write charge, so use `input`.
  Gemini says cache writes "have no surcharge today" (this ends for Gemini 4 on 2027-01-12). DeepSeek and Mistral publish no write price. Use `input` for all three.
- OpenRouter says the same: a missing price does not always mean free, and some endpoints bill cached input at the `prompt` rate.

### 3.4 Unknown models

Show tokens and no money. Do not guess a price from a similar name. Match the exact ID, then `aliases`; no prefix matching,
because `gpt-6-sol` and `gpt-6.2-sol` have different cache-read prices.

## 4. Anthropic

Source: https://platform.claude.com/docs/en/about-claude/pricing. IDs: https://platform.claude.com/docs/en/models/overview
(the dated Haiku 4.5 ID and its alias are on https://platform.claude.com/docs/en/about-claude/models/model-ids-and-versions)

| ID | Input | Output | Cache read | Write 5m | Write 1h |
| --- | --- | --- | --- | --- | --- |
| `claude-fable-5-2` | 8 | 40 | 0.20 | 10 | 16 |
| `claude-opus-5-6` | 4 | 20 | 0.20 | 5 | 8 |
| `claude-opus-5-5` | 4 | 20 | 0.20 | 5 | 8 |
| `claude-opus-5` | 5 | 25 | 0.50 | 6.25 | 10 |
| `claude-sonnet-5-6` | 2 | 10 | 0.10 | 2.50 | 4 |
| `claude-sonnet-5-5` | 2 | 10 | 0.10 | 2.50 | 4 |
| `claude-sonnet-4-6` | 3 | 15 | 0.30 | 3.75 | 6 |
| `claude-haiku-5-5`, up to 100k | 0.10 | 0.50 | 0.01 | 0.125 | 0.20 |
| `claude-haiku-5-5`, over 100k | 0.50 | 2.50 | 0.05 | 0.625 | 1 |
| `claude-haiku-4-5-20251001` (alias `claude-haiku-4-5`) | 1 | 5 | 0.10 | 1.25 | 2 |

- The read multiplier is not always 0.1x: 0.025x on Fable 5.1 and 5.2, 0.05x on Opus and Sonnet 5.5 and 5.6. Read the table, do not compute it.
- Writes are 1.25x (5m) and 2x (1h) on every model.
- On the same page but left out of the JSON: Fable 5 and 5.1, Mythos (limited access), Opus 4.5 to 4.8, Sonnet 5, retired models.
- Modifiers, not in the JSON: `inference_geo: "us"` is 1.1x on all token types for 4.6 and later; Batch is 50% off;
  fast mode is 2x input and output on Fable 5.2, Opus 5.6, 5.5 and 5, with cache multipliers on top.
  Fast requests are visible in the response: `usage.speed` is `"fast"` or `"standard"`. Pricing a fast request from the JSON alone gives half the real cost.
  Source: https://platform.claude.com/docs/en/build-with-claude/fast-mode
- Minimum cacheable prompt: 512 tokens on Fable 5 and later, Opus 5 and later, Sonnet 5.5 and 5.6, Haiku 5.5; 1,024 on Sonnet 5, Sonnet 4.6, Opus 4.8;
  2,048 on Opus 4.7; 4,096 on Opus 4.5, Opus 4.6 and Haiku 4.5. Shorter prompts are silently not cached.
  Source: https://platform.claude.com/docs/en/build-with-claude/prompt-caching#cache-limitations

## 5. OpenAI

Source: https://developers.openai.com/api/docs/pricing ("Standard pricing data"). Short context / long context (above 272,000).

| ID | Input | Output | Cached | Write 30m | Write 12h |
| --- | --- | --- | --- | --- | --- |
| `gpt-6.3-astra` | 8 / 16 | 40 / 60 | 0.40 / 0.80 | 10 / 20 | 20 / 40 |
| `gpt-6.2-sol` | 2 / 4 | 10 / 15 | 0.10 / 0.20 | 2.50 / 5 | 5 / 10 |
| `gpt-6.1-terra` | 1 / 2 | 5 / 7.50 | 0.05 / 0.10 | 1.25 / 2.50 | 2.50 / 5 |
| `gpt-6-luna` | 0.10 / 0.20 | 0.50 / 0.75 | 0.01 / 0.02 | 0.125 / 0.25 | 0.25 / 0.50 |
| `gpt-5.6-sol` (alias `gpt-5.6`) | 5 / 10 | 30 / 45 | 0.50 / 1 | 6.25 / 12.50 | 12.50 / 25 |
| `gpt-5.6-terra` | 2 / 4 | 12 / 18 | 0.20 / 0.40 | 2.50 / 5 | 5 / 10 |
| `gpt-5.6-luna` | 0.20 / 0.40 | 1.20 / 1.80 | 0.02 / 0.04 | 0.25 / 0.50 | 0.50 / 1 |
| `gpt-5.5` | 5 / 10 | 30 / 45 | 0.50 / 1 | - | - |
| `gpt-5.4-mini` | 0.75 | 4.50 | 0.075 | - | - |

- The alias `gpt-5.6` is stated on https://developers.openai.com/api/docs/models/gpt-5.6-sol. Dated snapshots of 5.5 and 5.4 mini come from their model pages.
- The local Codex CLI is 0.147.0. Its cached model list names `gpt-5.6-sol`, `gpt-5.6-terra` and `gpt-5.6-luna`, which is why all three are included.
- Left out but on the page: `gpt-6.2-astra`, `gpt-6-astra`, `gpt-6.1-sol`, `gpt-6-sol`, `gpt-5.4`, pro models, `gpt-5.3-codex` (1.75 / 14 / 0.175).
- Default cache lifetime is `"30m"`. `"12h"` is Responses API only. Minimum cacheable prefix is 1,024 visible tokens on GPT-5.6 and later.
- From GPT-6.2 on, top-level `instructions` bill at the uncached rate even on a cache hit. Reusable instructions belong in the first `developer` message.
  This is worth a TokWisp tip. Source: https://developers.openai.com/api/docs/guides/prompt-caching
- Modifiers, not in the JSON: Fast is 2x on GPT-5.6 and later, other multiples on some older models; Ultrafast is 3x on GPT-6.2 Sol;
  background requests on some GPT-6 models are 30% (2-hour window) or 40% (8-hour window) off; Batch is 50% off; data residency adds 10%.

## 6. Google Gemini

Source: https://ai.google.dev/gemini-api/docs/pricing (paid tier, Standard, text input).

| ID | Input | Output | Cache read | Note |
| --- | --- | --- | --- | --- |
| `gemini-4-carbon` | 4 | 20 | 0.20 | Implicit caching only |
| `gemini-4-neon` | 3 | 15 | 0.15 | Implicit caching only |
| `gemini-helium` | 1.50 | 7.50 | 0.075 | Implicit caching only |
| `gemini-4-hydrogen` | 1.50 | 7.50 | 0.075 | Implicit caching only |
| `gemini-3.8-flash` | 0.75 | 3.75 | 0.075 | **Doubles on 2027-01-01**: 1.50 / 7.50 / 0.15 |
| `gemini-3.6-flash` | 0.75 | 3.75 | 0.075 | **Doubles on 2027-01-01**: 1.50 / 7.50 / 0.15 |
| `gemini-3.5-flash-lite` | 0.30 | 2.50 | 0.03 | |
| `gemini-3.1-pro-preview` up to 200k | 2 | 12 | 0.20 | |
| `gemini-3.1-pro-preview` above 200k | 4 | 18 | 0.40 | |
| `gemini-3.1-flash-lite` | 0.25 | 1.50 | 0.025 | Audio input is 0.50, not in the JSON |

Dates that change the numbers:

- **2027-01-01**: the two Flash prices double. Stored in `scheduled`; apply an entry when the request date is on or after `from`.
- **2027-01-12**: all Gemini 4 models start charging cache writes at 1.25x base input, with a default 5-minute TTL. Batch is exempt.
  The page gives only the multiplier, so the JSON has no write price. Add `cache_write_5m` in a pricing update on that date.
  Source: https://ai.google.dev/gemini-api/docs/caching#gemini-4-caching-pricing-changes

Aliases (source: https://ai.google.dev/gemini-api/docs/deprecations). Google says each of these IDs now routes to the new model at its rates:

- `gemini-4-argon` to `gemini-4-carbon`, from 2026-12-15.
- `gemini-2.5-pro` to `gemini-3.8-flash`, from 2026-12-01.
- `gemini-2.5-flash` to `gemini-3.5-flash-lite`, from 2026-12-01.
- `gemini-3.7-flash` and `gemini-3.5-flash` are also rerouted (to 3.8 and 3.6 Flash), but no rate is stated, so they are not aliases in the JSON.

Usage logged before those dates had other prices, so do not price old sessions with these aliases.

Explicit caching on Gemini 3.x also has an hourly storage fee (for example 1.00 per 1M tokens per hour on 3.5 Flash-Lite, 4.50 on 3.1 Pro).
It is not in the JSON because it needs a duration. The minimum prefix for Gemini 4 caching is 4,096 tokens.

## 7. DeepSeek

Source: https://api-docs.deepseek.com/quick_start/pricing

| ID | Served model | Period | Input (miss) | Output | Cache hit |
| --- | --- | --- | --- | --- | --- |
| `deepseek-flash` | DeepSeek-V4.1-Flash-1214 | off-peak | 0.15 | 0.60 | 0.003 |
| `deepseek-flash` | | peak | 0.30 | 1.20 | 0.006 |
| `deepseek-v4-pro` | DeepSeek-V4-Pro-0813 | off-peak | 0.66 | 1.98 | 0.022 |
| `deepseek-v4-pro` | | peak | 1.32 | 3.96 | 0.044 |

- Peak is 01:00-04:00 and 06:00-10:00 UTC, Monday to Friday, except Chinese public holidays. Everything else is off-peak.
- The top-level JSON prices are **off-peak**: it covers most of the week, and it can only understate savings, never overstate them.
  Use `peak` when a request time is known. Chinese holidays are not modelled.
- Aliases stated on the page: `deepseek-v4-flash`, `deepseek-v4-flash-vision-exp`. Only two models are offered.
- Disk caching is on by default; no write price is published.

## 8. Mistral

Source: https://docs.mistral.ai/inference/pricing (Standard tab, USD). IDs from each model page under https://docs.mistral.ai/models/.

| ID | Input | Cached | Output | Status |
| --- | --- | --- | --- | --- |
| `mistral-5-flash` | 0.21 | 0.025 | 0.60 | Public Preview |
| `mistral-5-nano` | 0.105 | 0.0125 | 0.30 | Public Preview |
| `mistral-large-4-0` (also `mistral-large-latest`) | 0.70 | 0.07 | 2.10 | GA |
| `mistral-small-2603` (also `mistral-small-latest`) | 0.15 | - | 0.60 | GA |
| `ministral-14b-2512` | 0.20 | - | 0.20 | GA |
| `ministral-8b-2512` | 0.15 | - | 0.15 | GA |
| `zai-glm-5-4` (third party, hosted) | 1.40 | 0.18 | 4.40 | GA |

- Devstral 2, Codestral 25.08, Magistral 1.2 and Medium 3.5 are marked Deprecated. No Mistral Medium, Devstral or Codestral chat price is on the page, so none is in the JSON.
  Magistral Small (0.50 / 1.50) and Medium (2 / 5) still have listed prices, and so does Ministral 3 3B (`ministral-3b-2512`, 0.10 / 0.10, GA). They are left out of the JSON.
- `-latest` aliases move. Recheck them on each update.
- Regional inference adds 10%. Cache blocks are 64 tokens, so `cached_tokens` is a multiple of 64.

## 9. OpenRouter

Source: https://openrouter.ai/api/v1/models (496 models on 2026-12-27). Field docs: https://openrouter.ai/docs/guides/overview/models

Prices are **decimal strings per token**. Multiply by 1,000,000 with decimal arithmetic, not after parsing to a float.

```json
{ "id": "anthropic/claude-haiku-5.5", "canonical_slug": "anthropic/claude-haiku-5.5-20261007",
  "context_length": 1000000,
  "pricing": { "prompt": "0.0000001", "completion": "0.0000005",
    "input_cache_read": "0.00000001", "input_cache_write": "0.000000125", "input_cache_write_1h": "0.0000002",
    "overrides": [ { "min_prompt_tokens": 100000, "prompt": "0.0000005", "completion": "0.0000025",
      "input_cache_read": "0.00000005", "input_cache_write": "0.000000625", "input_cache_write_1h": "0.000001" } ] } }
```

| OpenRouter field | Our field |
| --- | --- |
| `prompt`, `completion` | `input`, `output` |
| `input_cache_read` | `cache_read` |
| `input_cache_write` | `cache_write_5m` for `anthropic/*`, `cache_write_30m` for `openai/*`, otherwise `cache_write` |
| `input_cache_write_1h` | `cache_write_1h` |
| `overrides[].min_prompt_tokens` | `long_context.above_input_tokens` |
| `canonical_slug` | alias |

Included (input / output / cache read):

| ID | Prices | Extra |
| --- | --- | --- |
| `anthropic/claude-opus-5.6` | 4 / 20 / 0.20 | writes 5 and 8 |
| `openai/gpt-6.2-sol` | 2 / 10 / 0.10 | write 2.50; above 272k 4 / 15 / 0.20 |
| `google/gemini-helium` | 1.50 / 7.50 / 0.075 | |
| `x-ai/grok-4.7` | 2 / 6 / 0.50 | above 200k 4 / 12 / 1 |
| `qwen/qwen4-max` | 1.425 / 4.275 / 0.07125 | write 1.78125 |
| `moonshotai/kimi-k3.2-flash` | 0.30 / 1.20 / 0.006 | |
| `z-ai/glm-5.4` | 1.40 / 4.40 / 0.26 | |
| `minimax/minimax-m4` | 0.80 / 3.10 / 0.05 | |
| `deepseek/deepseek-v4.1-flash-1214` | 0.02 / 0.10 / 0.018 | well below DeepSeek's own price |

- The endpoint has no popularity field. This selection is an editorial choice, not a ranking.
- IDs use dots (`claude-opus-5.6`), Anthropic's own use dashes (`claude-opus-5-6`). They are separate entries; do not normalise one into the other.
- Prices depend on the routed host and can move any day. Treat these as a snapshot.
- Overrides can also be time windows (`utc_start`, `utc_end`, `utc_days`). None of the included models has one. A `prompt` of `"-1"` means a router with no fixed price.
- An optional user-run refresh from this URL is possible: it needs no key and sends no user data. It must stay opt-in because TokWisp is local-first.

## 10. Tokenizers: exact or estimate

"Exact" below means exact for raw text only. Billed input also has message framing, tool schemas and hidden tokens, so **no local count equals the bill**.
Show API `usage` numbers when a session log has them; use local counts for before and after comparisons.

| Provider | Public tokenizer | Local count | Source |
| --- | --- | --- | --- |
| Anthropic | None for current models. `@anthropic-ai/tokenizer` is for pre-Claude-3 models and "no longer accurate" | **Estimate** | https://github.com/anthropics/anthropic-tokenizer-typescript |
| OpenAI `gpt-5*` | `tiktoken`, `o200k_base` (prefix `gpt-5` covers 5.4, 5.5, 5.6) | **Exact for plain text**, estimate for full requests | https://github.com/openai/tiktoken/blob/main/tiktoken/model.py |
| OpenAI `gpt-6*` | No mapping in tiktoken; lookup raises `KeyError` | **Estimate** with `o200k_base`; the real encoding is UNCONFIRMED | same |
| Gemini 3.1 Pro and 3.1 Flash-Lite | `google-genai` `LocalTokenizer` maps them (and `gemini-3.5-flash`) to `gemma4`; it still maps 2.5 Pro and Flash to `gemma3`, but those IDs are now served by other models | Text only, marked experimental: label **estimate** | https://github.com/googleapis/python-genai/blob/main/google/genai/_local_tokenizer_loader.py |
| Gemini 4, 3.8, 3.6, 3.5 Flash-Lite | Not in that mapping | **Estimate** (Google: about 4 characters per token) | https://ai.google.dev/gemini-api/docs/tokens |
| DeepSeek | `tokenizer.json` on Hugging Face, MIT; official zip `deepseek_v4_tokenizer.zip` | **Exact for plain text** with the matching repo; API usage is final | https://api-docs.deepseek.com/quick_start/token_usage |
| Mistral | `tekken.json` with `mistral-common` (Apache-2.0) | **Exact for plain text** with the matching file | https://github.com/mistralai/mistral-common |
| GLM-5.4 | `tokenizer.json` on Hugging Face, licence tag "other" | Exact for plain text; check the licence before bundling | https://huggingface.co/zai-org/GLM-5.4 |
| OpenRouter | `architecture.tokenizer` is only a family label (`Claude`, `Qwen`, `Other`) | **Estimate**, unless the underlying model is matched above | https://openrouter.ai/docs/guides/overview/models |

Details that affect code:

- **Claude ratio.** Claude 4.7 and later produce about 30% more tokens than earlier Claude models for the same text.
  Anthropic also gives 1M tokens as about 2.5M Unicode characters on the current tokenizer, so about 2.5 characters per token.
  `characters / 4` would therefore undercount them by 37.5%.
  **This covers Claude 4.7 and later only.** `claude-sonnet-4-6` and `claude-haiku-4-5` use the older tokenizer: about 3.4 characters per token
  (derived: Anthropic gives 750k words per 1M tokens there against 555k now). Using 2.5 on them overcounts by about 35%.
  Sources: https://platform.claude.com/docs/en/build-with-claude/token-counting and https://platform.claude.com/docs/en/models/overview
- **Claude official count.** `POST /v1/messages/count_tokens` is free but needs a key and sends the prompt to Anthropic. Even it is called an estimate. Not for a local-first default.
- **OpenAI official count.** `responses.input_tokens.count` returns the exact count, but needs a key and sends the prompt.
  Source: https://developers.openai.com/api/docs/guides/token-counting
- **Rust.** `tiktoken-rs` 0.12.1 (MIT) maps `gpt-5*` to `O200kBase` and tests that `gpt-6_future` maps to nothing.
  Source: https://github.com/zurawiki/tiktoken-rs. Call `o200k_base` directly for GPT-6 and label the result an estimate.
- **Mistral files differ by model.** `tekken.json` in `Mistral-Small-4-119B-2603`, `Mistral-Large-4-1T-A52B` and `NemoChonk-*-Preview` (Mistral 5) have different hashes. Mistral 5 Nano and Flash share one.
- **DeepSeek files differ too.** V4.1-Flash-1214 and V4-Pro-0813 have different `tokenizer.json` hashes. Whether plain text splits differently is UNCONFIRMED.
- Sizes are 6 MB (DeepSeek), 16-34 MB (Mistral) and 20 MB (GLM). Do not embed them in the binary.

## 11. Decisions for TokWisp

1. Ship one local tokenizer, `o200k_base`. Label counts `exact` (plain text, `gpt-5*`) or `estimate` (everything else). Never show an estimate without its label.
2. For Claude 4.7 and later, use a characters / 2.5 estimate (characters / 3.4 for Sonnet 4.6 and Haiku 4.5), or scale `o200k_base` by a factor measured on real `usage` data. No official o200k-to-Claude factor exists.
3. Price on API `usage` fields when logs have them, with the per-provider formulas in 3.2.
4. Pick the long-context tier from total input including cache, strictly above the threshold, and replace every price.
5. Apply `scheduled` by request date. Show the price file's `version` next to money, and warn when it is older than 30 days (the 30 is our choice).
6. Unknown model: tokens only, no money.
7. Savings on cached context are small: a cached token costs 0.025x to 0.1x of input on Claude and 0.05x to 0.1x on GPT-5.6 and later.
   Report saved tokens at the cache-read price when they would have been cached, or the savings claim is inflated.
   The factor is `input / cache_read` for that model: 10 to 40 on Claude, 10 to 20 on OpenAI and Gemini, 30 to 50 on DeepSeek, about 8 to 10 on Mistral,
   and from 1.1 to 50 on the OpenRouter entries. Compute it from the table; do not hard-code one range.
8. Update dates: 2027-01-01 (Gemini Flash) and 2027-01-12 (Gemini 4 cache writes).

## 12. Not confirmed

- The tokenizer used by the GPT-6 family.
- Whether the Gemini 4 family uses the Gemma 4 tokenizer.
- The TTL behind OpenRouter's `input_cache_write` for `qwen/qwen4-max`. OpenRouter documents 5 minutes for Alibaba caching, but its list of supported models does not name this one.
- Prices on Bedrock, Google Cloud and Azure. They have their own lists and were not checked.
- GLM 5.3 Flash and DeepSeek V4.1 Flash 1017 on Mistral have listed prices, but were left out: the first has no confirmed API ID, the second is an older preview.

## 13. Fact check (2026-12-27)

Every source in section 1 was downloaded again, and all prices in `pricing.json` were compared with them (by script; DeepSeek by eye). **No price differed, and the JSON was not changed.**
Thresholds, peak hours, `scheduled` dates and aliases were checked too.

Changed in these notes:

- 3.2: Gemini thinking tokens are billed on top of the output count (was UNCONFIRMED). Added the generateContent field names.
- 3.3: Gemini states that cache writes have no surcharge today.
- 4: `usage.speed` reveals fast mode, which costs 2x. Added the source of the dated Haiku 4.5 ID.
- 8: Magistral and Ministral 3 3B do have prices; they are only left out.
- 9: the sample override now shows its cache prices. They change with the threshold as well.
- 10 and 11: characters / 2.5 is wrong for Sonnet 4.6 and Haiku 4.5 (about 3.4). "A third" is 37.5%.
- 11: the "10 to 40 times" range is Claude's; other providers differ.
- 5: added the Ultrafast tier and the background discounts to the modifiers.

Not re-checked: the contents of the tokenizer files (only sizes and hashes) and the GLM licence text.
