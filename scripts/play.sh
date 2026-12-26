#!/usr/bin/env bash
# Runs on the laptop. Fetches the latest good dev build from fun-time and runs it.
#   play [--gfx MODE]           fetch and start the latest build
#   play --watch [--gfx MODE]   restart the game whenever a new build appears
#   play --logs                 copy the last run's log back to fun-time
# MODE (X230 graphics, PLAN.md section 7): default | noncompliant | gl
set -euo pipefail

host=fun-time
store="ssh://$host?remote-program=/nix/var/nix/profiles/default/bin/nix-store"
ssh_opts=(-o BatchMode=yes -o ConnectTimeout=10)
remote_state=".local/state/tsb"
state="${XDG_STATE_HOME:-$HOME/.local/state}/tsb-play"
log="$state/logs/last.log"
mkdir -p "$state/logs"

mode=run
gfx="${TSB_GFX:-default}"
while [ $# -gt 0 ]; do
  case "$1" in
    --watch) mode=watch ;;
    --logs) mode=logs ;;
    --gfx) gfx="$2"; shift ;;
    -h|--help)
      echo "usage: play [--watch | --logs] [--gfx default|noncompliant|gl]"
      exit 0 ;;
    *) echo "play: unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

gfx_env=()
case "$gfx" in
  default) ;;
  noncompliant) gfx_env=(WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1) ;;
  gl) gfx_env=(WGPU_BACKEND=gl WGPU_SETTINGS_PRIO=webgl2) ;;
  *) echo "play: unknown --gfx $gfx" >&2; exit 2 ;;
esac

remote() { ssh "${ssh_opts[@]}" "$host" "$@"; }

latest() { remote "readlink -f $remote_state/latest-dev"; }

fetch() {
  echo "play: fetching $1"
  nix copy --substitute-on-destination --from "$store" "$1"
  nix build --out-link "$state/current" "$1"
}

pid=
start() {
  [ -f "$log" ] && mv -f "$log" "$state/logs/prev.log"
  echo "play: starting $1 (gfx $gfx)"
  env "${gfx_env[@]}" "$1/bin/tsb" >"$log" 2>&1 &
  pid=$!
}

stop() {
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
    kill "$pid"
    wait "$pid" 2>/dev/null || true
  fi
  pid=
}

case "$mode" in
  logs)
    remote "mkdir -p $remote_state/laptop-logs"
    scp "${ssh_opts[@]}" -q "$log" "$host:$remote_state/laptop-logs/last.log"
    echo "play: copied $log to $host:~/$remote_state/laptop-logs/last.log"
    ;;
  run)
    p=$(latest)
    fetch "$p"
    start "$p"
    wait "$pid" && echo "play: game exited" || echo "play: game exited with status $?"
    ;;
  watch)
    trap stop EXIT
    p=$(latest)
    fetch "$p"
    start "$p"
    while sleep 5; do
      n=$(latest 2>/dev/null) || continue
      if [ "$n" != "$p" ]; then
        echo "play: new build"
        fetch "$n" || continue
        stop
        p=$n
        start "$p"
      elif [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
        wait "$pid" && s=0 || s=$?
        echo "play: game exited with status $s; waiting for the next build"
        pid=
      fi
    done
    ;;
esac
