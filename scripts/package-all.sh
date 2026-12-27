#!/bin/sh
# Makes the ten deliverable archives in out/. Run scripts/build-release.sh first: the CLI archive holds its results.
# Everything is built here except the programs; a missing part is an error, never a silently smaller archive.
set -eu
cd "$(dirname "$0")/.."
root=$PWD
out=$root/out
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export COPYFILE_DISABLE=1

need() { for path; do [ -e "$path" ] || { echo "missing: $path" >&2; exit 1; }; done; }

# copy <archive folder> <path in the repository>...: keeps the paths, leaves out what can be rebuilt or is private
copy() {
  to=$work/$1; shift
  need "$@"
  mkdir -p "$to"
  tar -cf - --exclude node_modules --exclude target --exclude .git --exclude .DS_Store --exclude .astro --exclude .firebase \
    --exclude __pycache__ --exclude '*.log' --exclude '.env*' --exclude .claude --exclude '*.vsix' "$@" | tar -xf - -C "$to"
}
pack() {
  cp LICENSE "$work/$1/"
  rm -f "$out/$1.zip"
  (cd "$work" && zip -qrX "$out/$1.zip" "$1")
  printf '%-28s %6s files  %s\n' "$1.zip" "$(find "$work/$1" -type f | wc -l | tr -d ' ')" "$(du -h "$out/$1.zip" | cut -f1)"
}

node scripts/sync-version.mjs --check
node scripts/sync-copies.mjs --check
version=$(node -p 'require("./package.json").version')
need README.md release/SHA256SUMS scripts/install.sh scripts/install.ps1
for target in aarch64-apple-darwin x86_64-apple-darwin x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do need "release/tokwisp-$version-$target.tar.gz"; done
need "release/tokwisp-$version-x86_64-pc-windows-gnu.zip"

if [ -z "${SKIP_BUILD:-}" ]; then
  for app in apps/dashboard apps/website integrations/vscode; do [ -d "$app/node_modules" ] || (cd "$app" && npm ci --no-audit --no-fund); done
  (cd apps/dashboard && npm run build)
  (cd apps/website && npm run wasm && npm run build)
  (cd integrations/vscode && npm run package)
fi
need apps/dashboard/dist/index.html apps/website/dist/index.html "integrations/vscode/tokwisp-$version.vsix"

mkdir -p "$out"

mkdir "$work/TokWisp-Source"
# Built folders stay out of the source archive
ls -A | grep -vxE 'target|out|release|node_modules|\.git|\.claude|\.DS_Store|\.env.*' >"$work/list"
tar -cf - --exclude node_modules --exclude target --exclude dist --exclude .astro --exclude .firebase --exclude __pycache__ --exclude .DS_Store \
  --exclude '*.log' --exclude '.env*' --exclude '*.vsix' -T "$work/list" | tar -xf - -C "$work/TokWisp-Source"
pack TokWisp-Source

mkdir "$work/TokWisp-CLI"
cp release/tokwisp-"$version"-* scripts/install.sh scripts/install.ps1 README.md "$work/TokWisp-CLI/"
grep "tokwisp-$version-" release/SHA256SUMS >"$work/TokWisp-CLI/SHA256SUMS"
pack TokWisp-CLI

copy TokWisp-Plugin .claude-plugin integrations
cp "integrations/vscode/tokwisp-$version.vsix" "$work/TokWisp-Plugin/"
pack TokWisp-Plugin

copy TokWisp-Skill skills
pack TokWisp-Skill

copy TokWisp-MCP packages/mcp-server packages/installer
pack TokWisp-MCP

copy TokWisp-Dashboard apps/dashboard
pack TokWisp-Dashboard

copy TokWisp-Website apps/website
pack TokWisp-Website

copy TokWisp-Brand-Kit assets/branding
pack TokWisp-Brand-Kit

copy TokWisp-Benchmarks benchmarks
pack TokWisp-Benchmarks

copy TokWisp-Documentation docs README.md
pack TokWisp-Documentation
