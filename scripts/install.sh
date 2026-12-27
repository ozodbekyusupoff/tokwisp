#!/bin/sh
# Installs TokWisp for the current user:  curl -fsSL https://tokwisp.web.app/install.sh | sh
# Environment: TOKWISP_INSTALL_DIR (default ~/.local/bin), TOKWISP_BASE_URL (another release server).
# Uses no sudo and edits no shell profile. Everything is in a function, so a download that was cut off runs nothing.
set -eu

main() {
    base=${TOKWISP_BASE_URL:-https://github.com/ozodbekyusupoff/tokwisp/releases}
    base=${base%/}
    dir=${TOKWISP_INSTALL_DIR:-${HOME:?HOME is not set}/.local/bin}
    case $dir in
        /*) ;;
        *) fail "TOKWISP_INSTALL_DIR must be an absolute path" ;;
    esac
    case $base in
        https://*) https_only=1 ;;
        http://127.0.0.1:* | http://localhost:*) https_only=0 ;;
        *) fail "TOKWISP_BASE_URL must start with https://" ;;
    esac
    find_target

    tmp=$(mktemp -d "${TMPDIR:-/tmp}/tokwisp.XXXXXX") || fail "cannot create a temporary directory"
    trap 'rm -rf "$tmp" "$dir/.tokwisp.$$"' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM

    asset=tokwisp-$target.tar.gz
    say "Downloading TokWisp for $target"
    fetch "$base/latest/download/SHA256SUMS" "$tmp/SHA256SUMS" || fail "could not download the checksums from $base"
    fetch "$base/latest/download/$asset" "$tmp/$asset" || fail "could not download $asset from $base"

    want=$(awk -v name="$asset" '$2 == name || $2 == "*" name { print $1; exit }' "$tmp/SHA256SUMS")
    [ -n "$want" ] || fail "the release has no checksum for $asset"
    have=$(sha256 "$tmp/$asset") || fail "no sha256sum, shasum or openssl found, so the download cannot be verified"
    [ "$want" = "$have" ] || fail "the checksum of $asset does not match; nothing was installed"

    mkdir "$tmp/files"
    tar -xzf "$tmp/$asset" -C "$tmp/files" || fail "the archive is damaged"
    program=
    for f in "$tmp/files/tokwisp" "$tmp"/files/*/tokwisp; do
        if [ -f "$f" ]; then
            program=$f
            break
        fi
    done
    [ -n "$program" ] || fail "the archive has no tokwisp program"
    chmod 755 "$program"
    version=$("$program" --version </dev/null) || fail "the program does not start on this system"

    mkdir -p "$dir" || fail "cannot create $dir"
    # Copied next to its place first and then renamed, so a running tokwisp is never half-overwritten.
    cp "$program" "$dir/.tokwisp.$$" || fail "cannot write to $dir"
    mv -f "$dir/.tokwisp.$$" "$dir/tokwisp" || fail "cannot write to $dir"
    say "Installed $version to $dir/tokwisp"
    link_tw

    case ":$PATH:" in
        *":$dir:"*) ;;
        *)
            say ""
            say "$dir is not on your PATH. Add this line to your shell profile (~/.zshrc, ~/.bashrc, ...):"
            say "  export PATH=\"$dir:\$PATH\""
            ;;
    esac
    say ""
    say "Next: connect your agents (shows the plan and asks first)"
    say "  tokwisp init"
}

say() {
    printf '%s\n' "$*"
}

fail() {
    printf 'tokwisp install: %s\n' "$*" >&2
    exit 1
}

find_target() {
    os=$(uname -s)
    arch=$(uname -m)
    # A shell under Rosetta calls an Apple silicon Mac x86_64.
    if [ "$os" = Darwin ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then
        arch=arm64
    fi
    case $arch in
        arm64 | aarch64) arch=aarch64 ;;
        x86_64 | amd64) arch=x86_64 ;;
        *) fail "there is no ready-made build for $arch; build it with cargo" ;;
    esac
    case $os in
        Darwin) target=$arch-apple-darwin ;;
        Linux) target=$arch-unknown-linux-musl ;;
        *) fail "there is no ready-made build for $os here; on Windows use install.ps1" ;;
    esac
}

fetch() {
    if command -v curl >/dev/null 2>&1; then
        if [ "$https_only" = 1 ]; then
            curl -fsSL --proto '=https' --tlsv1.2 --retry 2 -o "$2" "$1"
        else
            curl -fsSL -o "$2" "$1"
        fi
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        fail "curl or wget is needed"
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | awk '{ print $NF }'
    else
        return 1
    fi
}

is_tokwisp() {
    case $("$1" --version </dev/null 2>/dev/null || true) in
        *[Tt]ok[Ww]isp*) return 0 ;;
        *) return 1 ;;
    esac
}

# The short name, unless it already belongs to another program.
link_tw() {
    for other in "$dir/tw" "$(command -v tw 2>/dev/null || true)"; do
        if [ -e "$other" ] && ! is_tokwisp "$other"; then
            say "The short name tw was not created: $other is another program. Use tokwisp instead."
            return
        fi
    done
    ln -sf tokwisp "$dir/tw"
    say "The short name is tw"
}

main "$@"
