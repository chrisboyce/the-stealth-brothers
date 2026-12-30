#!/usr/bin/env bash
# Look for things that must never be in the public repo, in every tracked file
# and in the commit messages. Prints file names and line numbers, not contents.
set -euo pipefail

cd "$(jj root)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail=0

report() { # what matches
  if [ -n "$2" ]; then echo "FAIL $1:"; echo "$2" | cut -d: -f1,2 | sort -u; fail=1; else echo "ok   no $1"; fi
}

jj file list > "$tmp/files"
mkdir "$tmp/tree"
while IFS= read -r f; do
  mkdir -p "$tmp/tree/$(dirname "$f")"
  cp "$f" "$tmp/tree/$f"
done < "$tmp/files"
jj log --no-graph -r '::@' -T 'description ++ "\n"' > "$tmp/tree/commit-messages"
cd "$tmp/tree"

if gitleaks dir . --no-banner --redact --log-level error; then
  echo "ok   gitleaks"
else
  echo "FAIL gitleaks (see above)"; fail=1
fi

report "setup files (identity.key, peers.toml, *.key, *.sec)" \
  "$(grep -E '(^|/)(identity\.key|peers\.toml)$|\.(key|sec)$' "$tmp/files" || true)"

report "IP addresses" "$(grep -rnIP '(?<![\d.])(?!127\.0\.0\.1\b|0\.0\.0\.0\b)(25[0-5]|2[0-4]\d|1?\d?\d)(\.(25[0-5]|2[0-4]\d|1?\d?\d)){3}(?![\d.])' . \
  --exclude=Cargo.lock || true)"

# Keys and device IDs are 64 hex digits. Image digests say sha256: first.
report "keys or device IDs" "$(grep -rnIP '(?<!sha256:)(?<![0-9a-f])[0-9a-f]{64}(?![0-9a-f])' . \
  --exclude=Cargo.lock || true)"

# Names that must stay private, one per line, kept outside the repo.
words="$HOME/.config/tsb/private-words"
if [ -s "$words" ]; then
  report "private words" "$(grep -rnIiFf "$words" . || true)"
else
  echo "FAIL $words is missing or empty; list the names that must stay private, one per line"; fail=1
fi
exit $fail
