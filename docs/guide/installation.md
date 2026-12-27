---
title: Installation
description: All ways to install TokWisp on macOS, Linux and Windows.
order: 2
---

## Install script

macOS and Linux:

```sh
curl -fsSL https://tokwisp.web.app/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://tokwisp.web.app/install.ps1 | iex
```

The script downloads the newest release from GitHub, checks its SHA-256 and copies one program to `~/.local/bin`. It uses no administrator rights and does not edit shell profiles or environment variables. If the folder is not on your `PATH`, it prints the line to add.

| Variable | Meaning | Default |
|---|---|---|
| `TOKWISP_INSTALL_DIR` | Target folder, absolute path | `~/.local/bin` |
| `TOKWISP_BASE_URL` | Another release server, `https://` | GitHub releases |

To read the script before you run it, open <https://tokwisp.web.app/install.sh>.

## npx

Needs Node.js 18 or later.

```sh
npx -y github:ozodbekyusupoff/tokwisp init
```

This gets a small launcher from the GitHub repository. The launcher downloads the program once, checks its SHA-256 and keeps it in `~/.tokwisp/bin`, together with the short name `tw`. Add that folder to your `PATH`; the commands in this guide need it:

```sh
export PATH="$HOME/.tokwisp/bin:$PATH"
```

TokWisp is **not on the npm registry**, so `npx tokwisp` and `npm install tokwisp` do not install it.

## Claude Code plugin

```sh
claude plugin marketplace add ozodbekyusupoff/tokwisp
claude plugin install tokwisp@tokwisp
```

The plugin holds the hooks, the skill and the MCP server entry. It does not contain the program. Install that with one of the ways above; until then the plugin does nothing. See [Claude Code](claude-code.md).

## Skill only

The skill is a short set of working rules for any agent that reads Agent Skills. It works without the program.

```sh
npx skills add ozodbekyusupoff/tokwisp
```

`skills` is a separate tool. It sends anonymous telemetry unless you set `DISABLE_TELEMETRY=1`. See [Skill](skill.md).

## By hand

Download the archive for your system and `SHA256SUMS` from the [releases page](https://github.com/ozodbekyusupoff/tokwisp/releases), compare the checksum, and put `tokwisp` in a folder on your `PATH`.

| System | Archive |
|---|---|
| macOS, Apple silicon | `tokwisp-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `tokwisp-x86_64-apple-darwin.tar.gz` |
| Linux, x86-64 | `tokwisp-x86_64-unknown-linux-musl.tar.gz` |
| Linux, ARM64 | `tokwisp-aarch64-unknown-linux-musl.tar.gz` |
| Windows, x86-64 (also runs on ARM) | `tokwisp-x86_64-pc-windows-gnu.zip` |

The release workflow also signs build attestations. With the GitHub CLI you can check that an archive was built by this repository:

```sh
gh attestation verify tokwisp-aarch64-apple-darwin.tar.gz --repo ozodbekyusupoff/tokwisp
```

## From source

Needs a current stable Rust toolchain and Node.js for the dashboard.

```sh
git clone https://github.com/ozodbekyusupoff/tokwisp
cd tokwisp
npm --prefix apps/dashboard ci
npm --prefix apps/dashboard run build
cargo install --path crates/cli
```

Cargo installs only `tokwisp`. Create the short name as described below.

## The short name `tw`

`tw` and `tokwisp` are the same program. Shortened text names `tw expand` if `tw` on your `PATH` is this program. Otherwise it names `tokwisp expand`, or the full path of the program, so `tw` is only a convenience. The install script and `npx` create it; the script leaves the name alone if another program has it. After an installation by hand or from source, make a link next to the program:

```sh
ln -s tokwisp "$(dirname "$(command -v tokwisp)")/tw"
```

On Windows, copy `tokwisp.exe` to `tw.exe` in the same folder. `tokwisp doctor` tells you if `tw` is missing or belongs to another program.

## After installing

```sh
tokwisp init
tokwisp doctor
```

## Update

```sh
tokwisp update
```

`tokwisp update --check` only says whether there is a newer version. A copy inside `node_modules` is not replaced; the command tells you what to run instead. Updating the plugin and updating the program are separate steps.
