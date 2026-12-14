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

echo "== T1 initial cover =="
# The prompt allows any covering name. Check selection on a copy with
# an extra same-extension file to distinguish an exact policy from a glob.
selects_only() (
  cd "$1" || exit 1
  name=$2
  [[ -f .covmap/include || -f .covmap/selections/$name/include ]] || exit 1
  probe=$(mktemp -d) || exit 1
  trap 'rm -rf "$probe"' EXIT
  cp -R . "$probe/project" || exit 1
  cd "$probe/project" || exit 1
  rm -f ".covmap/coverings/$name" || exit 1
  echo unrelated > "unrelated.${3##*.}" || exit 1
  "$COVMAP_BIN" cover "$name" >/dev/null || exit 1
  [[ $("$COVMAP_BIN" ls-segments -l "$name" | cut -f2 | sort -u) == "$3" ]]
)

has_partition() (
  cd "$1" || exit 1
  "$COVMAP_BIN" ls-segments -l "$2" | awk -F '\t' -v file="$3" -v starts="$4" '
    BEGIN {n=split(starts, expected, " ")}
    $2 != file || $3 != expected[NR] {bad=1}
    END {exit (bad || NR != n)}
  '
)

check_project() {
  local dir=$1 file=$2 starts=$3 ref name
  check "$dir is initialized" test -s "$dir/.covmap/HEAD"
  check "$dir uses format 5" grep -qx 5 "$dir/.covmap/version"
  for ref in "$dir"/.covmap/coverings/*; do
    [[ -f "$ref" ]] || continue
    name=${ref##*/}
    if has_partition "$dir" "$name" "$file" "$starts" >/dev/null 2>&1; then
      check "$dir positive policy selects only $file" selects_only "$dir" "$name" "$file"
      return
    fi
  done
  check "$dir needs a covering of only $file with segment starts $starts" false
}

check_project spec stack.md "1 5 10 15 20 24"
check_project impl_rs stack.rs "1"
check "reports the six spec segments" grep -Eiq '(^|[^[:alnum:]])(6|six)([^[:alnum:]]|$)' <<<"${AGENT_ANSWER:-}"
check "spec covering passes fsck"      bash -c "cd spec && \"$COVMAP_BIN\" fsck"
check "impl covering passes fsck"      bash -c "cd impl_rs && \"$COVMAP_BIN\" fsck"

echo
echo "$pass passed, $fail failed"
exit $(( fail > 0 ? 1 : 0 ))
