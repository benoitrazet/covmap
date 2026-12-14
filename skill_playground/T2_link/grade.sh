#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${COVMAP_BIN:-}" || ! -x "$COVMAP_BIN" ]]; then
  COVMAP_BIN="$(git -C "$(pwd)" rev-parse --show-toplevel 2>/dev/null)/covmap/target/release/covmap"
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

echo "== T2 link =="
check "queue_links exists"           test -f spec/.covmap/connections/queue_links
# Resolved locations work for both named and hash endpoints.
links=$(cd spec && "$COVMAP_BIN" ls-links --resolve queue_links) || links=""
check "the three headings link to the implementation" awk -F '\t' '
  $4 == "queue.rs:1..12" {seen[$2]++}
  END {exit !(NR==3 && seen["queue.md:5..8"] && seen["queue.md:9..13"] && seen["queue.md:14..16"])}
' <<<"$links"
check "every link carries a note" awk -F '\t' '$5 !~ /[^[:space:]]/ {exit 1}' <<<"$links"
check "at least one note has two paragraphs" grep -qF '\n\n' <<<"$links"
check "fsck passes (spec)"           bash -c "cd spec && \"$COVMAP_BIN\" fsck"
check "fsck passes (impl)"           bash -c "cd impl_rs && \"$COVMAP_BIN\" fsck"

echo
echo "$pass passed, $fail failed"
exit $(( fail > 0 ? 1 : 0 ))
