#!/usr/bin/env bash
# Build the Deck binary inside Valve's pinned sniper SDK container.
# Output: dist/deck/tsb/ in the repo (ignored by version control).
# With TSB_UPDATE_KEY set (the public half of the signing key), the game can
# update itself, and TSB_BUILD must be a number.
set -euo pipefail

# TSB_TOOLCHAIN is set by the flake app to the pinned Rust toolchain.
: "${TSB_TOOLCHAIN:?run this through nix run .#build-deck}"

IMAGE="localhost/tsb-sniper-sdk:3.0.20261209.273065"  # pinned by digest in fetch-sniper

fetch-sniper

root=$(jj root)
cache="${XDG_CACHE_HOME:-$HOME/.cache}/tsb/deck-build"
out="$root/dist/deck"
mkdir -p "$cache/cargo" "$cache/target" "$out"

TSB_BUILD="${TSB_BUILD:-dev}"
TSB_CHANGE="${TSB_CHANGE:-$(jj log --no-graph -r 'coalesce(@ ~ empty(), @-)' -T 'change_id.short(8)')}"
TSB_UPDATE_KEY="${TSB_UPDATE_KEY:-}"
export TSB_BUILD TSB_CHANGE TSB_UPDATE_KEY

podman run --rm --userns=keep-id \
  -v "$root:/src:ro" \
  -v /nix/store:/nix/store:ro \
  -v "$cache/cargo:/cargo" \
  -v "$cache/target:/target" \
  -v "$out:/out" \
  -e "PATH=$TSB_TOOLCHAIN/bin:/usr/local/bin:/usr/bin:/bin" -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/target \
  -e "RUSTFLAGS=--remap-path-prefix=$TSB_TOOLCHAIN=/rust-toolchain" \
  -e TSB_BUILD -e TSB_CHANGE -e TSB_UPDATE_KEY \
  "$IMAGE" bash /src/scripts/deck-build-inner.sh

check-binary "$out/tsb/tsb"
check-binary --static "$out/tsb/launcher"
