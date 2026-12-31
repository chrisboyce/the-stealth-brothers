#!/usr/bin/env bash
# Build for the Deck and install into ~/.local/share/tsb/versions/<build> on it,
# using the same layout as real updates. For fast iteration only.
#   deploy-deck                    install on steam-deck
#   deploy-deck NAME [NAME...]     install the same build on each SSH name
#   deploy-deck --release DIR ...  install a packaged release (dist/release/N)
#                                  instead of building; the Deck updates itself from then on
set -euo pipefail

case "${1:-}" in
  -h|--help) echo "usage: deploy-deck [--release DIR] [SSH-NAME...]   (default: steam-deck)"; exit 0 ;;
esac
release=""
if [ "${1:-}" = "--release" ]; then release="${2:?--release needs a folder}"; shift 2; fi

hosts=("$@")
[ ${#hosts[@]} -gt 0 ] || hosts=(steam-deck)
ssh_opts=(-o BatchMode=yes -o ConnectTimeout=10)
if [ -n "$release" ]; then
  TSB_BUILD=$(jq -r .build "$release/manifest.json")
else
  TSB_BUILD="dev-$(date -u +%Y%m%d-%H%M%S)"
fi
export TSB_BUILD

for host in "${hosts[@]}"; do
  ssh "${ssh_opts[@]}" "$host" true || {
    echo "$host is not reachable over SSH; it may be asleep (see the error above)." >&2
    exit 1
  }
done

if [ -n "$release" ]; then
  src=$(mktemp -d)
  trap 'rm -rf "$src"' EXIT
  tar --zstd -xf "$release/$(jq -r .archive "$release/manifest.json")" -C "$src"
else
  build-deck
  src="$(jj root)/dist/deck/tsb"
fi

remote=".local/share/tsb"
for host in "${hosts[@]}"; do
  ssh "${ssh_opts[@]}" "$host" "rm -rf $remote/versions/$TSB_BUILD.part && mkdir -p $remote/versions/$TSB_BUILD.part"
  # Compressed: the Decks' Wi-Fi can be slow, and this is a quarter of the size.
  scp "${ssh_opts[@]}" -C -q -r "$src/." "$host:$remote/versions/$TSB_BUILD.part/"
  # tsb.desktop is only for adding the game to Steam the first time; an
  # existing one is left alone.
  ssh "${ssh_opts[@]}" "$host" "set -e; cd $remote
    if [ \"\$(readlink current)\" = versions/$TSB_BUILD ]; then
      rm -rf versions/$TSB_BUILD.part; echo 'already on build $TSB_BUILD'; exit 0
    fi
    rm -rf versions/$TSB_BUILD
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
