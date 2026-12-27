# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-27

First version.

### Added

- `tokwisp run` and `tokwisp compress`: rule-based shortening of test, build, install, lint, git, JSON, log, listing and search output, with stored originals and `tokwisp expand`.
- Hooks for Claude Code, Codex CLI, Cursor, Gemini CLI, OpenCode and Copilot. See [Compatibility](docs/guide/compatibility.md) for what each agent allows.
- `wrap`, a setting that lets hooks start noisy commands through `tokwisp run`. It is `never` by default, because a rewritten command can slip past a deny rule that a hook cannot see.
- `tokwisp init`, `doctor`, `uninstall` and `rollback`, with a backup of every changed settings file.
- Code tools: `outline`, `symbol`, `refs`, `search`, `map`, `context`, also as an MCP server.
- `tokwisp stats`, `report`, a status line for Claude Code and a local dashboard.
- Claude Code plugin, agent skill and VS Code extension.

[0.1.0]: https://github.com/ozodbekyusupoff/tokwisp/releases/tag/v0.1.0
