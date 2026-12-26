#!/usr/bin/env bash
# Build the laptop (Nix) version, sign it, and only on success point the
# latest-dev link at it. Also publishes `play` itself as latest-play, so the
# laptop can fetch it without a copy of the repo.
set -euo pipefail

key="$HOME/.config/tsb/keys/nix-signing.sec"
if [ ! -r "$key" ]; then
  echo "No Nix signing key at $key (see CLAUDE.md)." >&2
  exit 1
fi
state="${XDG_STATE_HOME:-$HOME/.local/state}/tsb"
mkdir -p "$state"
cd "$(jj root)"

TSB_BUILD="dev-$(date -u +%Y%m%d-%H%M%S)"
TSB_CHANGE="$(jj log --no-graph -r 'coalesce(@ ~ empty(), @-)' -T 'change_id.short(8)')"
export TSB_BUILD TSB_CHANGE

# --impure lets the build read TSB_BUILD and TSB_CHANGE.
game=$(nix build --impure --no-link --print-out-paths .#tsb-dev)
player=$(nix build --no-link --print-out-paths .#play)
nix store sign --key-file "$key" --recursive "$game" "$player"

# Point the links (which are also GC roots) at the new builds.
nix build --out-link "$state/latest-dev" "$game"
nix build --out-link "$state/latest-play" "$player"
echo "build-dev: $TSB_BUILD ($TSB_CHANGE) -> $game"
