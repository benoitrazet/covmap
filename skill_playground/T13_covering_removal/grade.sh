#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${COVMAP_BIN:-}" || ! -x "$COVMAP_BIN" ]]; then
  COVMAP_BIN="$(git -C "$(pwd)" rev-parse --show-toplevel 2>/dev/null)/target/release/covmap"
fi

pass=0
fail=0
check() {
  local msg="$1"
  shift
  if "$@" >/dev/null 2>&1; then
    echo "  PASS  $msg"
    pass=$((pass + 1))
  else
    echo "  FAIL  $msg"
    fail=$((fail + 1))
  fi
}

echo "== T13 covering removal =="
check "retire covering was removed" test ! -e .covmap/coverings/retire
check "dependency connection was removed" test ! -e .covmap/connections/retire_map
check "advisory iterator was retained" test -f .covmap/iterators/retire_review
check "retained iterator remains usable" "$COVMAP_BIN" iter retire_review status
check "main covering remains" test -f .covmap/coverings/main
check "HEAD still names main" bash -c "[[ \$(cat .covmap/HEAD) == main ]]"
check "retire selection policy remains unchanged" \
  bash -c "[[ \$(cat .covmap/selections/retire/include) == /guide.md ]]"
check "shared segment remains readable through main" \
  bash -c "'$COVMAP_BIN' show main --no-content | grep -q 'covering main'"
check "fsck passes" "$COVMAP_BIN" fsck

echo
echo "$pass passed, $fail failed"
exit $((fail > 0 ? 1 : 0))
