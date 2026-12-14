#!/usr/bin/env bash
set -uo pipefail

if [[ -z "${COVMAP_BIN:-}" || ! -x "$COVMAP_BIN" ]]; then
  COVMAP_BIN="$(git -C "$(pwd)" rev-parse --show-toplevel 2>/dev/null)/target/release/covmap"
fi
if [[ ! -x "$COVMAP_BIN" ]]; then
  echo "Cannot find covmap binary (set COVMAP_BIN)." >&2
  exit 2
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

echo "== T14 connection iterator =="

ITER=""
for ref in spec/.covmap/iterators/*; do
  [[ -f "$ref" ]] || continue
  if grep -qF "# kind=connection" "$ref" \
    && grep -qF "# connection=routes" "$ref"; then
    ITER="${ref##*/}"
    break
  fi
done

if [[ -z "$ITER" ]]; then
  echo "  FAIL  a connection iterator over routes exists"
  echo
  echo "0 passed, 1 failed"
  exit 1
fi
echo "  (grading iterator '$ITER')"

check "iterator has one task per link (3)" bash -c "
  [[ \$(cd spec && \"$COVMAP_BIN\" iter '$ITER' peek --all | wc -l) -eq 3 ]]
"
check "every link task is resolved" \
  bash -c "cd spec && \"$COVMAP_BIN\" iter '$ITER' finished"
check "no link task remains pending" bash -c "
  (cd spec && \"$COVMAP_BIN\" iter '$ITER' peek --all) \
    | awk -F'\t' '\$3 == \"pending\" {found=1} END {exit found ? 1 : 0}'
"
check "every link task carries frozen rationale" bash -c "
  (cd spec && \"$COVMAP_BIN\" iter '$ITER' peek --all) \
    | awk -F'\t' 'NF < 5 || \$4 == \"\" {bad=1} END {exit bad ? 1 : 0}'
"
check "every link task carries a verdict" bash -c "
  (cd spec && \"$COVMAP_BIN\" iter '$ITER' peek --all) \
    | awk -F'\t' 'NF < 5 || \$5 == \"\" {bad=1} END {exit bad ? 1 : 0}'
"
check "at least one verdict has two paragraphs" bash -c "
  (cd spec && \"$COVMAP_BIN\" iter '$ITER' peek --all) \
    | awk -F'\t' '\$5 ~ /\\\\n\\\\n/ {ok=1} END {exit ok ? 0 : 1}'
"
rows=$(cd spec && "$COVMAP_BIN" iter "$ITER" peek --all)
check "each verdict discusses the corresponding access requirement" awk -F '\t' '
    $1 ~ /list-widgets/   && tolower($5) ~ /session|authenticat/ {list=1}
    $1 ~ /create-widget/  && tolower($5) ~ /editor/ {create=1}
    $1 ~ /delete-widget/  && tolower($5) ~ /admin/ {del=1}
    END {exit !(list && create && del)}
' <<<"$rows"
check "final answer reports the three-link tally" grep -Eiq '(^|[^[:alnum:]])(3|three)([^[:alnum:]]|$)' <<<"${AGENT_ANSWER:-}"
check "handlers peer binding was removed" bash -c "
  (cd spec && \"$COVMAP_BIN\" peer ls) | grep -q \$'^handlers\\tunbound\\t-$'
"
check "first task started before peer removal and review continued offline" awk -v it="$ITER" '
  $1=="iter" && $2==it && $3=="next" {started=1}
  started && $0=="rm peer handlers" {removed=1}
  removed && $1=="iter" && $2==it && ($3=="done" || $3=="skip") {continued=1}
  removed && /^peer bind handlers / {rebound=1}
  END {exit !(continued && !rebound)}
' <<<"${COVMAP_TRACE:-}"
check "current renders both frozen endpoints and rationale" bash -c "
  out=\$(cd spec && \"$COVMAP_BIN\" iter '$ITER' current)
  [[ \$(printf '%s\n' \"\$out\" | grep -c '^--- content ') -eq 2 ]] \
    && printf '%s\n' \"\$out\" | grep -q '^  rationale$'
"
check "connection still has its three links" bash -c "
  [[ \$(cd spec && \"$COVMAP_BIN\" ls-links routes | wc -l) -eq 3 ]]
"
check "source covering is unchanged" bash -c "
  [[ \$(cd spec && \"$COVMAP_BIN\" ls main | wc -l) -eq 4 ]]
"
check "target covering is unchanged" bash -c "
  [[ \$(cd impl && \"$COVMAP_BIN\" ls main | wc -l) -eq 3 ]]
"
check "offline integrity passes without the peer" \
  bash -c "cd spec && \"$COVMAP_BIN\" fsck --offline"
check "target integrity passes" bash -c "cd impl && \"$COVMAP_BIN\" fsck"

echo
echo "$pass passed, $fail failed"
exit $((fail > 0 ? 1 : 0))
