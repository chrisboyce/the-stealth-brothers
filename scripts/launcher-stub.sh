#!/bin/sh
# Stand-in for the real launcher (PLAN.md section 6) until it is written.
# Steam points at ~/.local/share/tsb/launcher; this path never moves.
dir="$HOME/.local/share/tsb"
mkdir -p "$dir/logs"
[ -f "$dir/logs/last.log" ] && mv -f "$dir/logs/last.log" "$dir/logs/prev.log"
exec "$dir/current/tsb" "$@" >"$dir/logs/last.log" 2>&1
