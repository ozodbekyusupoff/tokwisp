#!/bin/sh
# Builds release archives into release/: all five targets on this machine (needs cargo-zigbuild and zig), or the ones named.
#   scripts/build-release.sh [target ...]
# A target of this machine's own system is built with plain cargo; the others go through zig.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
[ -d /Library/Developer/CommandLineTools ] && export DEVELOPER_DIR="${DEVELOPER_DIR:-/Library/Developer/CommandLineTools}"
case ${ZIG:-} in */zig) PATH=$(dirname "$ZIG"):$PATH; export PATH ;; esac

all="aarch64-apple-darwin x86_64-apple-darwin x86_64-unknown-linux-musl aarch64-unknown-linux-musl x86_64-pc-windows-gnu"
[ $# -gt 0 ] || set -- $all
version=$(node -p 'require("./package.json").version')
node scripts/sync-version.mjs --check
target_dir=${CARGO_TARGET_DIR:-$root/target}
out=$root/release
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The program carries the dashboard: build it first unless the caller has done so.
if [ ! -f apps/dashboard/dist/index.html ] || [ -z "${SKIP_DASHBOARD:-}" ]; then
  (cd apps/dashboard && npm ci --no-audit --no-fund && npm run build)
fi

# Panic messages hold source paths: keep the builder's home folder out of the program.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~ --remap-path-prefix=$root=."
# No builder's name in the archive, and no macOS "._" files.
export COPYFILE_DISABLE=1
if tar --version | grep -q bsdtar; then owner="--uid 0 --gid 0 --uname= --gname="; else owner="--owner=0 --group=0 --numeric-owner"; fi

for target; do
  case $target in *windows*) program=tokwisp.exe archive=zip ;; *) program=tokwisp archive=tar.gz ;; esac
  case $(uname -s):$target in
    Darwin:*-apple-darwin | MINGW*:*-windows-gnu | MSYS*:*-windows-gnu) build=build ;;
    *) build=zigbuild; command -v zig >/dev/null || { echo "zig is needed for $target: put it on PATH or set ZIG=/path/to/zig" >&2; exit 1; } ;;
  esac
  echo "== $target"
  cargo $build --release --locked -p tokwisp --target "$target"

  stage=$work/$target
  mkdir "$stage"
  cp "$target_dir/$target/release/$program" LICENSE "$stage/"
  [ ! -f README.md ] || cp README.md "$stage/"
  [ ! -f THIRD_PARTY_NOTICES.md ] || cp THIRD_PARTY_NOTICES.md "$stage/"
  name=tokwisp-$version-$target.$archive
  rm -f "$out"/tokwisp-*"$target.$archive"
  if [ $archive = zip ]; then
    if command -v zip >/dev/null; then (cd "$stage" && zip -qX "$out/$name" *)
    else (cd "$stage" && 7z a -tzip "$(cygpath -w "$out/$name")" . >/dev/null); fi
  else
    (cd "$stage" && tar $owner -czf "$out/$name" *)
  fi
  cp "$out/$name" "$out/tokwisp-$target.$archive" # the same file under a name without version, for /releases/latest/download/
done

cd "$out"
if command -v sha256sum >/dev/null; then sha256sum tokwisp-* >SHA256SUMS; else shasum -a 256 tokwisp-* >SHA256SUMS; fi
cat SHA256SUMS
