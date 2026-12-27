# TokWisp: notes for coding agents

Local-first token optimizer for coding agents. Rust workspace, one binary `tokwisp` (short name `tw`).

- Contracts between parts: `docs/CONTRACTS.md`. Read it before you change a CLI flag, hook, HTTP or MCP shape.
- Agent APIs: `docs/research/*.md`. Use exact field names from there. Do not invent hooks.
- User documentation: `docs/guide/*.md`. Update it with the behaviour.

## Layout

- `crates/tokens`, `crates/compress`: pure functions, also built for the browser. No I/O, clock or randomness.
- `crates/context`: outlines, index, search. `crates/store`: SQLite, settings, prices.
- `crates/cli`: commands, hooks, installer, MCP, dashboard server.
- `integrations/`: plugin files. `skills/tokwisp` and `integrations/shared` are the sources; copies come from `node scripts/sync-copies.mjs`.
- `apps/dashboard`, `apps/website`: front ends.

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## Rules

- A hook fails open: on any error no output and exit code 0.
- Never remove errors, warnings, paths, line numbers, failed assertions or exit codes from output.
- Store the original before leaving content out. If that fails, send the original.
- Never rewrite a command unless the user turned on `wrap` (default `never`): deny rules from the command line or a server are invisible to a hook.
- Never touch real user settings in tests. Use temporary `HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `TOKWISP_HOME`.
- No network access outside `tokwisp update`. No telemetry.
- No unmeasured numbers in documentation. Claude counts are estimates.
