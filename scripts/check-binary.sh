#!/usr/bin/env bash
# Binary checks from PLAN.md section 6.
#   check-binary <file>           game: standard loader, no /nix/store, glibc <= 2.31
#   check-binary --static <file>  launcher: fully static, no /nix/store
set -euo pipefail
static=0
if [ "${1:-}" = "--static" ]; then static=1; shift; fi
bin="$1"
fail=0
echo "checking $(basename "$bin")"

interp=$(readelf -l "$bin" | sed -n 's/.*Requesting program interpreter: \(.*\)]/\1/p')
needed=$(readelf -d "$bin" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p' | tr '\n' ' ')

if grep -aq /nix/store "$bin"; then
  echo "FAIL contains /nix/store paths"; fail=1
else
  echo "ok   no /nix/store paths"
fi

if [ $static = 1 ]; then
  if [ -z "$interp" ] && [ -z "$needed" ]; then
    echo "ok   statically linked"
  else
    echo "FAIL not static: interpreter '$interp', needs: $needed"; fail=1
  fi
  exit $fail
fi

if [ "$interp" = "/lib64/ld-linux-x86-64.so.2" ]; then
  echo "ok   loader $interp"
else
  echo "FAIL loader '$interp'"; fail=1
fi

max=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)
if [ "$(printf '%s\n2.31\n' "$max" | sort -V | tail -1)" = "2.31" ]; then
  echo "ok   glibc $max <= 2.31"
else
  echo "FAIL glibc $max > 2.31"; fail=1
fi

echo "     needs: $needed"
exit $fail
