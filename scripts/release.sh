#!/usr/bin/env bash
# Build, check, package and sign a release (PLAN.md section 6).
#   release              everything except publishing; result in dist/release/N
#   release --publish    the same, then publish it on GitHub
#   release --trial N    package the working copy as build N for a local trial;
#                        skips the pushed-revision and test steps, never publishes
set -euo pipefail

repo=chrisboyce/the-stealth-brothers
token_file="$HOME/.config/tsb/keys/github-token"
publish=0 trial=""
case "${1:-}" in
  "") ;;
  --publish) publish=1 ;;
  --trial) trial="${2:?--trial needs a build number}" ;;
  *) echo "usage: release [--publish | --trial N]" >&2; exit 2 ;;
esac

root=$(jj root)
cd "$root"
step() { printf '\n== %s\n' "$*"; }
stop() { echo "stopped: $*" >&2; exit 1; }

if [ $publish = 1 ]; then
  [ -s "$token_file" ] || stop "no GitHub token in $token_file"
fi
if [ -s "$token_file" ]; then
  GH_TOKEN=$(cat "$token_file")
  export GH_TOKEN
fi
export GH_PROMPT_DISABLED=1

if [ -n "$trial" ]; then
  build=$trial
  revision="trial"
else
  step "The source is committed and pushed"
  [ "$(jj log --no-graph -r @ -T 'if(empty, "empty", "changed")')" = empty ] ||
    stop "the working copy has changes that are not committed"
  revision=$(jj log --no-graph -r @- -T 'commit_id ++ "\n"')
  [ "$(wc -l <<<"$revision")" = 1 ] || stop "the working copy has more than one parent"
  # Ask GitHub itself, not the local idea of it.
  pushed=$(gh api "repos/$repo/git/ref/heads/main" --jq .object.sha)
  [ "$revision" = "$pushed" ] || stop "main on GitHub is $pushed, but this is $revision; push first"
  echo "ok   $revision is main on GitHub"

  last=$(gh api --paginate "repos/$repo/releases" --jq '.[].tag_name' | sed -n 's/^build-\([0-9]*\)$/\1/p' | sort -n | tail -1)
  build=$((${last:-0} + 1))
  echo "ok   next build number is $build"

  step "Tests and secret scan"
  nix develop -c bash -c 'cargo fmt --check && cargo clippy --workspace --all-targets --locked -- -D warnings && cargo test --workspace --locked --quiet'
  secret-scan
fi

step "Build for the Deck"
TSB_UPDATE_KEY=$(xtask pubkey)
TSB_BUILD=$build
export TSB_UPDATE_KEY TSB_BUILD
build-deck
expected="build $build change "
version=$(cat dist/deck/version.txt)
[[ "$version" = "$expected"*" updates $TSB_UPDATE_KEY" ]] || stop "the game says it is '$version'"
echo "ok   the game knows its build number and the update key"

step "Package and sign"
out="dist/release/$build"
rm -rf "$out"
xtask package --build "$build" --revision "$revision" --dir dist/deck/tsb --out "$out"
archive="$out/$(jq -r .archive "$out/manifest.json")"

if [ $publish = 0 ]; then
  printf '\nNot published. The release is in %s\n' "$out"
  exit 0
fi

step "Publish"
# A draft first, so nobody sees a release with files missing.
tag="build-$build"
gh release create "$tag" --repo "$repo" --draft --target "$revision" \
  --title "Build $build" --notes "Built from $revision." \
  "$archive" "$out/manifest.json" "$out/manifest.json.sig"
gh release edit "$tag" --repo "$repo" --draft=false --latest
echo "published https://github.com/$repo/releases/tag/$tag"
