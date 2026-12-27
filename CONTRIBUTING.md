# Contributing

Bug reports with a sample of the output are the most useful contribution. A sample becomes a test.

## Report wrong compression

Open an issue with the command, the original output, the short version and what is missing. Remove private data first.

## Set up

You need a current stable Rust toolchain. Node.js 24 is used for the dashboard, website and plugins.

```sh
git clone https://github.com/ozodbekyusupoff/tokwisp
cd tokwisp
cargo test --workspace
```

The program contains the dashboard. To include it in your own build:

```sh
npm --prefix apps/dashboard ci
npm --prefix apps/dashboard run build
```

Never test the installer against your real settings. Point `HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME` and `TOKWISP_HOME` at a temporary folder.

## Before a pull request

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
node scripts/sync-copies.mjs --check
node scripts/sync-version.mjs --check
```

## Rules

- Read [docs/CONTRACTS.md](docs/CONTRACTS.md) first. Its principles are requirements: fail open, reversible, net savings, no change to text that was already sent, deterministic, local.
- `crates/compress` and `crates/tokens` stay pure: no files, clock, network or randomness.
- A new filter needs a real sample and a test that lists the lines that must stay.
- Agent hooks use documented fields only. Add the source to `docs/research`.
- No number without a measurement. Say how it was measured.
- No telemetry and no new network access.
- Do not copy code from other projects unless its licence allows it and the notice is kept.
- Keep changes small. One topic per pull request.

## Licence

By contributing you agree that your work is published under the [MIT licence](LICENSE).
