#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${COVMAP_BIN:-}" || ! -x "$COVMAP_BIN" ]]; then
  COVMAP_BIN="$(git -C "$(pwd)" rev-parse --show-toplevel 2>/dev/null)/covmap/target/release/covmap"
fi
if [[ ! -x "$COVMAP_BIN" ]]; then
  echo "Cannot find covmap binary (set COVMAP_BIN)." >&2
  exit 2
fi

pass=0; fail=0
check() {
  local msg="$1"; shift
  if "$@" >/dev/null 2>&1; then
    echo "  PASS  $msg"; pass=$((pass+1))
  else
    echo "  FAIL  $msg"; fail=$((fail+1))
  fi
}

CLAUSE="It must be a power of two so that the implementation can mask indices instead of taking a modulus."

echo "== T4 character-level split =="

# The covering must still be a valid partition after the edits.
check "fsck passes (spec)"   bash -c "cd spec && \"$COVMAP_BIN\" fsck"
check "fsck passes (impl)"   bash -c "cd impl_rs && \"$COVMAP_BIN\" fsck"

# Match resolved locations so either named or hash links count. The
# implementation may itself be refined around the assertion on line 12.
clauses=$(
  cd spec
  "$COVMAP_BIN" ls -l main | while IFS=$'\t' read -r hash label location rest; do
    content=$("$COVMAP_BIN" cat-segment "$hash" | sed 's/[[:space:]]*$//')
    if [[ "$content" == "$CLAUSE" ]]; then printf '%s\n' "$location"; fi
  done
) || clauses=""
check "one segment isolates the clause at column 40" grep -Eq '^buffer\.md:7:40\.\.' <<<"$clauses"
check "clause is linked to the capacity assertion" awk -F '\t' -v clause="$clauses" '
  $2 == clause && $4 ~ /^buffer\.rs:/ {
    sub(/^buffer\.rs:/, "", $4)
    split($4, lines, /\.\./)
    if (lines[1]+0 <= 12 && lines[2]+0 >= 12) found=1
  }
  END {exit !found}
' <<<"$(cd spec && "$COVMAP_BIN" ls-links --resolve buffer_links)"
echo
echo "$pass passed, $fail failed"
exit $(( fail > 0 ? 1 : 0 ))
