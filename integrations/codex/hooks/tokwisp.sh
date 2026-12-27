# Finds the tokwisp program and becomes it. Arguments: "<agent> <event>" for a hook, or "mcp".
# Without the program a hook changes nothing and says nothing. It must never exit with 2: agents read that as "block".
# POSIX sh, no subshells: this runs around every tool call.
b=${TOKWISP_BIN:-}
if ! [ -f "$b" ] || ! [ -x "$b" ]; then
  if command -v tokwisp >/dev/null 2>&1; then b=tokwisp
  elif [ -x "$HOME/.local/bin/tokwisp" ]; then b=$HOME/.local/bin/tokwisp
  elif [ -x "$HOME/.tokwisp/bin/tokwisp" ]; then b=$HOME/.tokwisp/bin/tokwisp
  else b=
  fi
fi
case "$1 ${2:-}" in
  "mcp ")
    [ -n "$b" ] || { echo "tokwisp is not installed: https://github.com/ozodbekyusupoff/tokwisp#install" >&2; exit 1; }
    exec "$b" mcp ;;
  "claude-code session-start")
    if [ -z "$b" ]; then
      told=${CLAUDE_PLUGIN_DATA:-}/told
      if [ -n "${CLAUDE_PLUGIN_DATA:-}" ] && ! [ -e "$told" ] && mkdir -p "$CLAUDE_PLUGIN_DATA" 2>/dev/null && : 2>/dev/null >"$told"; then
        printf '%s\n' '{"systemMessage":"TokWisp: the plugin is on, but the tokwisp program is missing, so nothing is shortened yet. To download it: npx -y github:ozodbekyusupoff/tokwisp --version"}'
      fi
    elif [ "$b" != tokwisp ] && [ -n "${CLAUDE_ENV_FILE:-}" ]; then
      # Claude is told to run "tw expand": make that work when the folder is not on PATH.
      case $b in *\'*) ;; *) printf "export PATH=\"\$PATH\":'%s'\n" "${b%/*}" 2>/dev/null >>"$CLAUDE_ENV_FILE" ;; esac
    fi ;;
esac
[ -n "$b" ] || { [ "$1" != cursor ] || echo '{}'; exit 0; }
exec "$b" hook "$1" "$2"
