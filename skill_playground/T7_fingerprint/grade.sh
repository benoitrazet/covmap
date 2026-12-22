#!/usr/bin/env bash
set -eu
pass=0
fail=0
check() {
  if "${@:2}"; then
    echo "  PASS  $1"; pass=$((pass + 1))
  else
    echo "  FAIL  $1"; fail=$((fail + 1))
  fi
}

impl=$(cd impl_rs && "$COVMAP_BIN" ls-segments)
cd spec
check "covering matches the reorganized source" grep -q 'drift: clean' <<<"$("$COVMAP_BIN" status)"
check "named segment covers the moved audit section" awk -F '\t' '
  $5=="@audit-retention" && $3 ~ /^policy\.md:1[23]\.\.15$/ {found=1}
  END {exit !found}
' <<<"$("$COVMAP_BIN" ls -l main)"
check "original implementation link and note survive" test \
  "$("$COVMAP_BIN" ls-links policy_links)" = "$(printf '@audit-retention\t%s\taudit log retention' "$impl")"
check "integrity verification succeeds" "$COVMAP_BIN" fsck
echo "$pass passed, $fail failed"
exit $((fail > 0))
