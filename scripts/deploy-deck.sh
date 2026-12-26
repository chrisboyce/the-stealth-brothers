#!/usr/bin/env bash
# Build for the Deck and install into ~/.local/share/tsb/versions/<build> on it,
# using the same layout as real updates. For fast iteration only.
set -euo pipefail
# Remote commands are built on this side on purpose.
# shellcheck disable=SC2029

host=steam-deck
ssh_opts=(-o BatchMode=yes -o ConnectTimeout=10)
TSB_BUILD="dev-$(date -u +%Y%m%d-%H%M%S)"
export TSB_BUILD

ssh "${ssh_opts[@]}" "$host" true || {
  echo "The Deck is not answering over SSH; it is probably asleep." >&2
  exit 1
}

build-deck

root=$(jj root)
remote=".local/share/tsb"
ssh "${ssh_opts[@]}" "$host" "mkdir -p $remote/versions/$TSB_BUILD.part"
scp "${ssh_opts[@]}" -q -r "$root/dist/deck/tsb/." "$host:$remote/versions/$TSB_BUILD.part/"
scp "${ssh_opts[@]}" -q "$TSB_LAUNCHER_STUB" "$host:$remote/launcher.new"
ssh "${ssh_opts[@]}" "$host" "set -e; cd $remote
  mv versions/$TSB_BUILD.part versions/$TSB_BUILD
  chmod +x launcher.new && mv -f launcher.new launcher
  if [ -L current ]; then ln -sfn \"\$(readlink current)\" previous.new && mv -fT previous.new previous; fi
  ln -sfn versions/$TSB_BUILD current.new && mv -fT current.new current
  ls -1t versions | tail -n +6 | sed 's|^|versions/|' | xargs -r rm -rf"
echo "Deployed $TSB_BUILD to $host (Steam target: ~/$remote/launcher)"
