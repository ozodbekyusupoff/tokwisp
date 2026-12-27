---
title: Release process
description: How a TokWisp version is built, checked and published.
order: 24
---

For maintainers. A release is made by GitHub Actions from a tag. Nothing is uploaded by hand.

## Steps

1. Update `CHANGELOG.md`.
2. Set the version. The workspace `Cargo.toml` is the source; the script writes it to every other file.

   ```sh
   node scripts/sync-version.mjs 0.2.0
   ```

3. Copy the skill and the hook launcher into the plugin folders.

   ```sh
   node scripts/sync-copies.mjs
   ```

4. Run the checks.

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   ```

5. Commit, then push a tag with the same version.

   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```

## What the workflow does

1. Stops if the tag and the version in any file differ.
2. Builds the dashboard and the VS Code extension.
3. Builds the program for macOS (Apple silicon and Intel), Linux (x86-64 and ARM64) and Windows (x86-64).
4. Starts each program on its own system and shortens a small test output.
5. Writes `SHA256SUMS`, signs build attestations and creates the GitHub release.

`install.sh`, `install.ps1`, the `npx` launcher and `tokwisp update` read the newest release and check the SHA-256.

## Build the archives locally

```sh
scripts/build-release.sh
```

This needs `cargo-zigbuild` and `zig` for systems other than your own.

## Website

```sh
scripts/deploy-site.sh --dry-run
```

This builds and checks the site without publishing it.

## Versions

TokWisp follows semantic versioning. Before 1.0 a minor version may change settings or output formats; the changelog says so. Keep Codex hook definitions unchanged when possible: Codex asks the user to approve a changed hook again.
