#!/usr/bin/env bash
# Runs inside Valve's sniper SDK container. Called by `nix run .#build-deck`.
# The Rust toolchain is the flake's, mounted read-only from /nix/store; linking
# goes through the container's own cc, so the binary uses sniper's glibc.
set -euo pipefail

cd /src
rustc --version
cargo build --release --locked -p tsb
cargo build --release --locked -p tsb-launcher --target x86_64-unknown-linux-musl

rm -rf /out/tsb
mkdir -p /out/tsb
cp "$CARGO_TARGET_DIR/release/tsb" /out/tsb/tsb
cp "$CARGO_TARGET_DIR/x86_64-unknown-linux-musl/release/launcher" /out/tsb/launcher
echo "built /out/tsb/tsb"
