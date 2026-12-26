#!/usr/bin/env bash
# Binary checks from PLAN.md section 6: standard loader, no /nix/store,
# glibc 2.31 or lower. Prints the libraries it needs for review.
set -euo pipefail
bin="$1"
fail=0

interp=$(readelf -l "$bin" | sed -n 's/.*Requesting program interpreter: \(.*\)]/\1/p')
if [ "$interp" = "/lib64/ld-linux-x86-64.so.2" ]; then
  echo "ok   loader $interp"
else
  echo "FAIL loader '$interp'"; fail=1
fi

if grep -aq /nix/store "$bin"; then
  echo "FAIL contains /nix/store paths"; fail=1
else
  echo "ok   no /nix/store paths"
fi

max=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
if [ "$(printf '%s\n2.31\n' "$max" | sort -V | tail -1)" = "2.31" ]; then
  echo "ok   glibc $max <= 2.31"
else
  echo "FAIL glibc $max > 2.31"; fail=1
fi

echo "     needs: $(readelf -d "$bin" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p' | tr '\n' ' ')"
exit $fail
