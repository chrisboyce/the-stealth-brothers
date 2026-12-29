#!/usr/bin/env bash
# Build for the Deck and install into ~/.local/share/tsb/versions/<build> on it,
# using the same layout as real updates. For fast iteration only.
#   deploy-deck                    install on steam-deck
#   deploy-deck NAME [NAME...]     install the same build on each SSH name
set -euo pipefail

case "${1:-}" in
  -h|--help) echo "usage: deploy-deck [SSH-NAME...]   (default: steam-deck)"; exit 0 ;;
esac

hosts=("$@")
[ ${#hosts[@]} -gt 0 ] || hosts=(steam-deck)
ssh_opts=(-o BatchMode=yes -o ConnectTimeout=10)
TSB_BUILD="dev-$(date -u +%Y%m%d-%H%M%S)"
export TSB_BUILD

for host in "${hosts[@]}"; do
  ssh "${ssh_opts[@]}" "$host" true || {
    echo "$host is not reachable over SSH; it may be asleep (see the error above)." >&2
    exit 1
  }
done

build-deck

root=$(jj root)
remote=".local/share/tsb"
for host in "${hosts[@]}"; do
  ssh "${ssh_opts[@]}" "$host" "mkdir -p $remote/versions/$TSB_BUILD.part"
  scp "${ssh_opts[@]}" -q -r "$root/dist/deck/tsb/." "$host:$remote/versions/$TSB_BUILD.part/"
  # tsb.desktop is only for adding the game to Steam the first time; an
  # existing one is left alone.
  ssh "${ssh_opts[@]}" "$host" "set -e; cd $remote
    mv versions/$TSB_BUILD.part versions/$TSB_BUILD
    cp versions/$TSB_BUILD/launcher launcher.new && mv -f launcher.new launcher
    if [ -L current ]; then ln -sfn \"\$(readlink current)\" previous.new && mv -fT previous.new previous; fi
    ln -sfn versions/$TSB_BUILD current.new && mv -fT current.new current
    ls -1t versions | tail -n +6 | sed 's|^|versions/|' | xargs -r rm -rf
    if [ ! -e tsb.desktop ]; then
      printf '%s\n' '[Desktop Entry]' 'Type=Application' 'Name=The Stealth Brothers' \
        \"Exec=\$PWD/launcher\" \"Path=\$PWD\" 'Terminal=false' 'Categories=Game;' > tsb.desktop
      chmod 755 tsb.desktop
    fi"
  echo "Deployed $TSB_BUILD to $host (Steam target: ~/$remote/launcher)"
done
