#!/usr/bin/env bash
# Build the Deck binary inside Valve's pinned sniper SDK container.
# Output: dist/deck/tsb/ in the repo (ignored by version control).
set -euo pipefail

# TSB_TOOLCHAIN is set by the flake app to the pinned Rust toolchain.
: "${TSB_TOOLCHAIN:?run this through nix run .#build-deck}"

IMAGE="registry.gitlab.steamos.cloud/steamrt/sniper/sdk:3.0.20261209.273065@sha256:538467fc0dac5d84a4ebea9ca6533605bc2e0afba3b0707b5ac4bb37fbbd19d1"

root=$(jj root)
cache="${XDG_CACHE_HOME:-$HOME/.cache}/tsb/deck-build"
out="$root/dist/deck"
mkdir -p "$cache/cargo" "$cache/target" "$out"

TSB_BUILD="${TSB_BUILD:-dev}"
TSB_CHANGE="${TSB_CHANGE:-$(jj log --no-graph -r @ -T 'change_id.short(8)' --ignore-working-copy)}"
export TSB_BUILD TSB_CHANGE

podman run --rm --userns=keep-id \
  -v "$root:/src:ro" \
  -v /nix/store:/nix/store:ro \
  -v "$cache/cargo:/cargo" \
  -v "$cache/target:/target" \
  -v "$out:/out" \
  -e "PATH=$TSB_TOOLCHAIN/bin:/usr/local/bin:/usr/bin:/bin" -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/target \
  -e TSB_BUILD -e TSB_CHANGE \
  "$IMAGE" bash /src/scripts/deck-build-inner.sh

check-binary "$out/tsb/tsb"
