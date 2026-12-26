#!/usr/bin/env bash
# Runs inside Valve's sniper SDK container. Called by `nix run .#build-deck`.
# The Rust toolchain is the flake's, mounted read-only from /nix/store; linking
# goes through the container's own cc, so the binary uses sniper's glibc.
set -euo pipefail

cd /src
rustc --version
cargo build --release --locked -p tsb

rm -rf /out/tsb
mkdir -p /out/tsb
cp "$CARGO_TARGET_DIR/release/tsb" /out/tsb/tsb
echo "built /out/tsb/tsb"
