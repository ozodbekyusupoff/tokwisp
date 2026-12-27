---
title: Architecture
description: The parts of TokWisp and the path of one tool result.
order: 14
---

TokWisp is one native program. Agents start it for a moment on each event; there is no background service.

```mermaid
flowchart LR
  A[Coding agent] -- "tool result (JSON)" --> H[tokwisp hook]
  A -- "rewritten command" --> R[tokwisp run]
  A -- "tw_ tools" --> M[tokwisp mcp]
  R -- runs --> C[(npm test, cargo build, ...)]
  H --> E[compress]
  R --> E
  M --> X[context: outline, search, index]
  E --> T[tokens: count]
  E --> S[(store: SQLite in ~/.tokwisp)]
  M --> S
  S --> D[stats, dashboard, status line]
  H -- "shorter result" --> A
```

## The path of one result

1. The agent runs a command and gives the result to `tokwisp hook` as JSON.
2. If the result is small (`min_tokens`), excluded or already shortened, TokWisp prints nothing and the agent uses the original.
3. `compress` detects the kind of output from the command and the text, marks lines that must stay, and removes the rest by rules.
4. If content was left out, the original is stored and a marker line with its reference is added.
5. The new text, *including the marker*, must be smaller than the original. Otherwise the original is used.
6. The answer goes back to the agent, which sends it to the model for the first time. The event is recorded.

With `tokwisp run` the same steps happen inside the wrapper. Standard output and standard error share one pipe, so their order is kept, and the exit code is passed on.

## Crates

| Crate | Task | Input and output |
|---|---|---|
| `tokwisp-tokens` | Counts tokens | Pure functions |
| `tokwisp-compress` | Shortens text | Pure functions: no files, no clock, no randomness |
| `tokwisp-context` | Outlines, symbols, project index, diffs | Reads project files, keeps an index |
| `tokwisp-store` | Settings, originals, events, notes, prices | One SQLite database |
| `tokwisp` (`crates/cli`) | Commands, hooks, installer, MCP server, dashboard server | Everything that touches the outside |
| `tokwisp-wasm` | `compress` and `tokens` for the browser | Used by the demo on the website |

`compress` and `tokens` have no side effects. That makes them easy to test, and it lets the website run the same code in the browser without sending text anywhere.

## Other folders

| Folder | Content |
|---|---|
| `integrations/` | Plugin and hook files for each agent |
| `skills/tokwisp` | The skill. Plugin folders hold copies made by `scripts/sync-copies.mjs` |
| `apps/dashboard` | The dashboard page, built into the program |
| `apps/website` | This website. It renders `docs/guide` |
| `packages/pricing` | Model prices |
| `packages/installer` | The launcher used by `npx` |
| `benchmarks/` | Fixtures, tasks and results |

## Design rules

- **Fail open.** An error in TokWisp never blocks the agent.
- **Reversible.** Nothing is left out without a stored original.
- **Net, not gross.** Everything TokWisp adds is subtracted.
- **Cache safe.** Only new results are changed, before they are sent for the first time.
- **Deterministic.** The same input gives the same output.
- **Local.** No network, except for the update command.

The interfaces between the parts are described in [docs/CONTRACTS.md](https://github.com/ozodbekyusupoff/tokwisp/blob/main/docs/CONTRACTS.md).
