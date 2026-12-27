# tokwisp

Fewer tokens. Same intelligence. A local-first token optimizer for AI coding agents.

```sh
npx -y github:ozodbekyusupoff/tokwisp init
```

This package is a small starter without dependencies and without install scripts. On first use it downloads the native program for your system from the [GitHub release](https://github.com/ozodbekyusupoff/tokwisp/releases) of the same version, checks it against `SHA256SUMS`, stores it in `~/.tokwisp/bin` and runs it with your arguments. After that it starts the stored program, or a newer one that `tokwisp update` put there. When an agent calls it as a hook it never downloads: it uses the program that is there, or does nothing.

Add `~/.tokwisp/bin` to your PATH to use `tokwisp` and `tw` directly; that also saves the start time of Node.

| Variable | Meaning |
|---|---|
| `TOKWISP_BIN` | start this program instead; nothing is downloaded |
| `TOKWISP_BASE_URL` | another address with the same layout as the GitHub releases page, for a mirror (https only) |

Systems: macOS and Linux on arm64 and x64, Windows on x64 (also used on Windows for Arm). Node 18 or newer. It unpacks with the `tar` program of your system.

More: https://tokwisp.web.app
