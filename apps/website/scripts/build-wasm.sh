#!/bin/sh
# Builds the compressor for the browser into src/wasm. Needs the wasm32-unknown-unknown target and wasm-bindgen-cli.
set -eu
root=$(cd "$(dirname "$0")/../../.." && pwd)
target=${CARGO_TARGET_DIR:-$root/target}
cd "$root"
# Panic messages hold source paths, and everybody can download this file: keep the builder's home folder out of it.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~ --remap-path-prefix=$root=."
# Size matters more than speed here: the file is downloaded only when somebody pastes their own output.
CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_STRIP=none cargo build -q -p tokwisp-wasm --release --target wasm32-unknown-unknown --target-dir "$target"
wasm-bindgen --target web --remove-name-section --remove-producers-section --out-dir apps/website/src/wasm "$target/wasm32-unknown-unknown/release/tokwisp_wasm.wasm"
if LC_ALL=C grep -aqF "$HOME/" apps/website/src/wasm/tokwisp_wasm_bg.wasm; then echo "the wasm file names your home folder" >&2; exit 1; fi
ls -l apps/website/src/wasm/tokwisp_wasm_bg.wasm | awk '{print "wasm bytes:", $5}'
