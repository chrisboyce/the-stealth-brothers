#!/usr/bin/env bash
# Fetch the pinned sniper SDK image with resumable downloads and import it into
# podman as $LOCAL. `podman pull` restarts large blobs from zero when the
# connection drops, which made it unusable here.
set -euo pipefail

REPO=steamrt/sniper/sdk
VERSION=3.0.20261209.273065
DIGEST=sha256:538467fc0dac5d84a4ebea9ca6533605bc2e0afba3b0707b5ac4bb37fbbd19d1
REGISTRY=https://registry.gitlab.steamos.cloud
LOCAL="localhost/tsb-sniper-sdk:$VERSION"

if podman image exists "$LOCAL"; then exit 0; fi

dir="${XDG_CACHE_HOME:-$HOME/.cache}/tsb/sniper-$VERSION"
mkdir -p "$dir"

token() {
  curl -fsS --connect-timeout 20 --max-time 60 \
    "https://gitlab.steamos.cloud/jwt/auth?service=container_registry&scope=repository:$REPO:pull" |
    sed -n 's/.*"token":"\([^"]*\)".*/\1/p'
}

verify() { # file sha256:hex
  [ -f "$1" ] && [ "sha256:$(sha256sum "$1" | cut -d' ' -f1)" = "$2" ]
}

# Download one blob, resuming after drops. A connect timeout plus a stall
# timeout (under 10 kB/s for 60 s) rather than one timeout for the whole thing.
fetch() { # url-path dest digest [accept]
  local path=$1 dest=$2 digest=$3 accept=${4:-*/*} tries=0
  until verify "$dest" "$digest"; do
    tries=$((tries + 1))
    if [ $tries -gt 30 ]; then echo "giving up on $dest" >&2; return 1; fi
    if [ -f "$dest" ] && [ -f "$dest.done" ]; then rm -f "$dest" "$dest.done"; fi
    curl -fL --connect-timeout 20 --speed-limit 10000 --speed-time 60 \
      --continue-at - -o "$dest" \
      -H "Authorization: Bearer $(token)" -H "Accept: $accept" \
      "$REGISTRY/v2/$REPO/$path" && touch "$dest.done" ||
      { echo "download interrupted, resuming ($tries)" >&2; sleep 5; }
  done
  rm -f "$dest.done"
}

fetch "manifests/$DIGEST" "$dir/manifest.json" "$DIGEST" \
  "application/vnd.docker.distribution.manifest.v2+json"

for d in $(grep -o '"digest": *"sha256:[0-9a-f]*"' "$dir/manifest.json" | grep -o 'sha256:[0-9a-f]*'); do
  echo "fetching $d"
  fetch "blobs/$d" "$dir/${d#sha256:}" "$d"
done

echo "Directory Transport Version: 1.1" > "$dir/version"
id=$(podman pull -q "dir:$dir" | tail -1)
podman tag "$id" "$LOCAL"
echo "imported $LOCAL"
