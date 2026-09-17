#!/usr/bin/env bash
# Smoke test for covmap. Exercises:
#   init -> cover -> atomic multi-cut -> merge -> connect -> link -> fsck
#   -> review surfaces -> label -> drift -> prune -> rename repair -> typed removal
#   -> dependency-aware covering removal
#
# Operates in a temp dir; never modifies the checked-in fixtures.
# Set KEEP=1 to preserve the workdir for inspection.

set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"

COVMAP_BIN="$ROOT/target/release/covmap"
if [[ ! -x "$COVMAP_BIN" ]]; then
  echo "==> building covmap (release)"
  ( cd "$ROOT" && cargo build --release >/dev/null )
fi

if [[ "${KEEP:-0}" == "1" ]]; then
  WORK="$HERE/_out"
  rm -rf "$WORK"
  mkdir -p "$WORK"
else
  WORK="$(mktemp -d)"
  trap 'rm -rf "$WORK"' EXIT
fi
cp -R "$HERE/spec" "$HERE/impl_rs" "$WORK/"

hr() { printf "\n===== %s =====\n" "$1"; }
object_file() {
  local repo="$1" hash="$2"
  printf '%s/.covmap/objects/%s/%s' "$repo" "${hash:0:2}" "${hash:2}"
}

# Each "repo" gets its own .covmap/.
hr "init repo A (spec)"
( cd "$WORK/spec" && "$COVMAP_BIN" init )
hr "init repo B (impl_rs)"
( cd "$WORK/impl_rs" && "$COVMAP_BIN" init )

hr "cover both (one whole-file unknown segment per file)"
( cd "$WORK/spec" && "$COVMAP_BIN" cover )
( cd "$WORK/impl_rs" && "$COVMAP_BIN" cover )
[[ $(cat "$WORK/spec/.covmap/version") == "5" ]] \
  || { echo "  FAIL: init did not create format 5"; exit 1; }
cmp -s "$WORK/spec/.covmap/.gitignore" <(printf '%s' \
"# Local and reconstructible covmap state.
# Commit selection policy, coverings, connections, and covmap metadata.
/local/
/objects/
/iterators/
/*.html
\#covmap-tmp-*.tmp
") || { echo "  FAIL: generated .covmap/.gitignore differs from policy"; exit 1; }

hr "tmp-suffixed covering refs remain Git-trackable"
TMP_POLICY="$WORK/tmp_policy"
mkdir -p "$TMP_POLICY"
printf 'tracked\n' > "$TMP_POLICY/source.txt"
( cd "$TMP_POLICY" && "$COVMAP_BIN" init >/dev/null \
  && printf '/source.txt\n' > .covmap/include \
  && "$COVMAP_BIN" cover release.tmp >/dev/null \
  && : > '.covmap/coverings/#covmap-tmp-release.tmp.tmp' \
  && git init -q \
  && git add .covmap )
TMP_STAGED=$( cd "$TMP_POLICY" && git diff --cached --name-only )
printf '%s\n' "$TMP_STAGED" | grep -qxF '.covmap/coverings/release.tmp' \
  || { echo "  FAIL: tmp-suffixed covering ref was not staged"; exit 1; }
if printf '%s\n' "$TMP_STAGED" | grep -qF '#covmap-tmp-release.tmp.tmp'; then
  echo "  FAIL: reserved atomic temp file was staged"
  exit 1
fi

hr "default Git publication policy stages refs but not local state"
( cd "$WORK/spec" && mkdir -p .covmap/objects/aa .covmap/iterators .covmap/local \
  && : > .covmap/objects/aa/.partial.tmp \
  && : > .covmap/iterators/session \
  && : > .covmap/local/peers \
  && : > .covmap/report.html )
( cd "$WORK/spec" && git init -q && git add .covmap )
STAGED=$( cd "$WORK/spec" && git diff --cached --name-only )
for path in .covmap/.gitignore .covmap/HEAD .covmap/version .covmap/coverings/main; do
  printf '%s\n' "$STAGED" | grep -qxF "$path" \
    || { echo "  FAIL: durable artifact '$path' was not staged"; exit 1; }
done
if printf '%s\n' "$STAGED" | grep -qE '^\.covmap/(objects|iterators|local)/'; then
  echo "  FAIL: local covmap state was staged"
  exit 1
fi
if ( cd "$WORK/spec" && git ls-files .covmap/report.html .covmap/objects/aa/.partial.tmp \
  .covmap/iterators/session .covmap/local/peers | grep -q . ); then
  echo "  FAIL: generated report, nested temp, iterator, or binding was staged"
  exit 1
fi
rm -f "$WORK/spec/.covmap/iterators/session"
ERROR_HASH=$( cd "$WORK/spec" && "$COVMAP_BIN" ls-segments -l main | awk -F '\t' '$2 == "errors.md" { print $1 }' )
WIDGET_HASH=$( cd "$WORK/spec" && "$COVMAP_BIN" ls-segments -l main | awk -F '\t' '$2 == "widget.md" { print $1 }' )

hr "status (spec) — should report drift: clean"
( cd "$WORK/spec" && "$COVMAP_BIN" status )

hr "missing live objects are reconstructible cache misses"
rm -rf "$WORK/spec/.covmap/objects"/*
( cd "$WORK/spec" && "$COVMAP_BIN" fsck )
( cd "$WORK/spec" && "$COVMAP_BIN" fsck --offline )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "0" ]] \
  || { echo "  FAIL: ordinary fsck unexpectedly populated the cache"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" rev-parse "${ERROR_HASH:0:8}" | grep -qF "$ERROR_HASH" )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "0" ]] \
  || { echo "  FAIL: live hash resolution unexpectedly populated the cache"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" show "${ERROR_HASH:0:8}" \
  | grep -Eq '^[[:space:]]*1 \| # Errors$' )
[[ -f "$(object_file "$WORK/spec" "$ERROR_HASH")" ]] \
  || { echo "  FAIL: bare-hash show did not default to content or warm its live object"; exit 1; }
BARE_COMPACT=$( cd "$WORK/spec" && "$COVMAP_BIN" show "${ERROR_HASH:0:8}" --no-content )
! printf '%s\n' "$BARE_COMPACT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: bare-hash --no-content emitted content"; exit 1; }
rm -rf "$WORK/spec/.covmap/objects"/*
( cd "$WORK/spec" && "$COVMAP_BIN" cat-segment "${ERROR_HASH:0:8}" | grep -qF "# Errors" )
[[ -f "$(object_file "$WORK/spec" "$ERROR_HASH")" ]] \
  || { echo "  FAIL: cat-segment did not reconstruct a live hash"; exit 1; }
rm -rf "$WORK/spec/.covmap/objects"/*
( cd "$WORK/spec" && "$COVMAP_BIN" grep Counter >/dev/null )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "2" ]] \
  || { echo "  FAIL: grep did not reconstruct live covering content"; exit 1; }
rm -rf "$WORK/spec/.covmap/objects"/*
( cd "$WORK/spec" && "$COVMAP_BIN" ls -l main >/dev/null )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "2" ]] \
  || { echo "  FAIL: ls did not opportunistically warm live objects"; exit 1; }
rm -rf "$WORK/spec/.covmap/objects"/*
( cd "$WORK/spec" && "$COVMAP_BIN" status | grep -F "drift: clean" >/dev/null )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "2" ]] \
  || { echo "  FAIL: status did not opportunistically warm live objects"; exit 1; }
rm -rf "$WORK/spec/.covmap/objects"/*
# Directory mode bits do not make a cache unwritable when CI runs as root.
# A regular file at the cache path makes nested publication fail portably.
mv "$WORK/spec/.covmap/objects" "$WORK/spec/.covmap/objects.available"
: > "$WORK/spec/.covmap/objects"
( cd "$WORK/spec" && "$COVMAP_BIN" status | grep -F "drift: clean" >/dev/null )
[[ -f "$WORK/spec/.covmap/objects" ]] \
  || { echo "  FAIL: best-effort warming replaced the unavailable cache"; exit 1; }
rm "$WORK/spec/.covmap/objects"
mv "$WORK/spec/.covmap/objects.available" "$WORK/spec/.covmap/objects"
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "0" ]] \
  || { echo "  FAIL: unavailable-cache warming unexpectedly wrote objects"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" iter cache_probe new main )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "2" ]] \
  || { echo "  FAIL: iter new did not retain both missing task objects"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" rm iterator cache_probe | grep -qF "removed iterator 'cache_probe' (source untouched)" )
rm -rf "$WORK/spec/.covmap/objects"/*
( cd "$WORK/spec" && "$COVMAP_BIN" fsck --offline --hydrate )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "2" ]] \
  || { echo "  FAIL: offline fsck did not hydrate both live objects"; exit 1; }
rm -rf "$WORK/spec/.covmap/objects"/*
( cd "$WORK/spec" && "$COVMAP_BIN" hydrate main )
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "2" ]] \
  || { echo "  FAIL: hydrate did not restore both live objects"; exit 1; }
mv "$WORK/spec/errors.md" "$WORK/spec/errors.md.unavailable"
MISSING_STATUS=$( cd "$WORK/spec" && "$COVMAP_BIN" status )
printf '%s\n' "$MISSING_STATUS" | grep -qxF "    missing/binary: errors.md" \
  || { echo "  FAIL: status did not name the unreadable file"; exit 1; }
if MISSING_SOURCE_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" fsck 2>&1 ); then
  mv "$WORK/spec/errors.md.unavailable" "$WORK/spec/errors.md"
  echo "  FAIL: fsck accepted unavailable covered source backed by a valid cache"
  exit 1
fi
mv "$WORK/spec/errors.md.unavailable" "$WORK/spec/errors.md"
printf '%s\n' "$MISSING_SOURCE_OUT" | grep -qF "cannot read source 'errors.md'" \
  || { echo "  FAIL: unavailable-source diagnostic was not explicit"; exit 1; }

hr "ls -l (spec HEAD): two whole-file segments"
( cd "$WORK/spec" && "$COVMAP_BIN" ls -l )

# Refine widget.md atomically at every heading boundary. Cuts are deliberately
# unsorted; output and covering order must still follow file position.
hr "refine widget.md with one atomic multi-cut"
echo "  starting hash: $WIDGET_HASH"
rm -f "$(object_file "$WORK/spec" "$WIDGET_HASH")"
( cd "$WORK/spec" && "$COVMAP_BIN" split main:widget.md 26 10 18 6 22 14 )

# Geometry and status metadata compose explicitly.
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:1  preamble )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:6  Counter )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:10 Increment )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:14 Decrement )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:18 Reset )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:22 Identity )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:26 Status )

hr "file-addressed existing cuts are idempotent and do not rewrite the ref"
REF_INODE_BEFORE=$(ls -i "$WORK/spec/.covmap/coverings/main" | awk '{print $1}')
IDEMPOTENT_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" split main:widget.md 10 14 22 )
printf '%s\n' "$IDEMPOTENT_OUT"
REF_INODE_AFTER=$(ls -i "$WORK/spec/.covmap/coverings/main" | awk '{print $1}')
[[ "$REF_INODE_BEFORE" == "$REF_INODE_AFTER" ]] \
  || { echo "  FAIL: all-existing multi-cut rewrote the covering ref"; exit 1; }
[[ $(printf '%s\n' "$IDEMPOTENT_OUT" | grep -c "already satisfied") == "3" ]] \
  || { echo "  FAIL: existing cuts were not reported separately"; exit 1; }

hr "legacy split labels are rejected atomically with a metadata hint"
REF_HASH_BEFORE=$(shasum "$WORK/spec/.covmap/coverings/main" | awk '{print $1}')
if LEGACY_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" split main:widget.md 12 FormerTop 2>&1 ); then
  echo "  FAIL: label-bearing legacy split unexpectedly succeeded"
  exit 1
fi
REF_HASH_AFTER=$(shasum "$WORK/spec/.covmap/coverings/main" | awk '{print $1}')
[[ "$REF_HASH_BEFORE" == "$REF_HASH_AFTER" ]] \
  || { echo "  FAIL: rejected multi-cut changed the covering ref"; exit 1; }
printf '%s\n' "$LEGACY_OUT" | grep -qF "Apply metadata afterward" \
  || { echo "  FAIL: legacy-label error omitted metadata composition guidance"; exit 1; }
[[ $(cat "$WORK/spec/.covmap/version") == "5" ]] \
  || { echo "  FAIL: atomic multi-cut changed the repository format"; exit 1; }

hr "ls -l after splits (should be 7 widget.md segments + 1 errors.md segment)"
( cd "$WORK/spec" && "$COVMAP_BIN" ls -l )

hr "merge Increment + Decrement back, then split again at line 14"
INC=$( cd "$WORK/spec" && "$COVMAP_BIN" grep -l -c main "Increment" | head -1 )
DEC=$( cd "$WORK/spec" && "$COVMAP_BIN" grep -l -c main "Decrement" | head -1 )
rm -f "$(object_file "$WORK/spec" "$INC")" "$(object_file "$WORK/spec" "$DEC")"
( cd "$WORK/spec" && "$COVMAP_BIN" merge "main:$INC" "main:$DEC" "Inc+Dec" )
( cd "$WORK/spec" && "$COVMAP_BIN" ls -l )
# split it back at line 14
H=$( cd "$WORK/spec" && "$COVMAP_BIN" grep -l -c main "Inc+Dec" | head -1 )
( cd "$WORK/spec" && "$COVMAP_BIN" split "main:$H" 14 )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:10 Increment )
( cd "$WORK/spec" && "$COVMAP_BIN" label main:widget.md:14 Decrement )

hr "grep 'increment' in spec"
( cd "$WORK/spec" && "$COVMAP_BIN" grep increment )

hr "connect spec/main -> impl_rs/main"
( cd "$WORK/spec" && "$COVMAP_BIN" peer bind impl ../impl_rs )
( cd "$WORK/spec" && "$COVMAP_BIN" peer ls | grep -q $'^impl\tbound\t' )
( cd "$WORK/spec" && "$COVMAP_BIN" connect main impl:main widget_links )
grep -qF "# target_peer=impl" "$WORK/spec/.covmap/connections/widget_links" \
  || { echo "  FAIL: connection did not store the peer alias"; exit 1; }
if grep -qF "$WORK/impl_rs" "$WORK/spec/.covmap/connections/widget_links"; then
  echo "  FAIL: connection leaked an absolute checkout path"
  exit 1
fi

hr "link Increment + Decrement -> widget.rs"
INC=$( cd "$WORK/spec"    && "$COVMAP_BIN" grep -l -c main "### Increment" | head -1 )
DEC=$( cd "$WORK/spec"    && "$COVMAP_BIN" grep -l -c main "### Decrement" | head -1 )
RS=$(  cd "$WORK/impl_rs" && "$COVMAP_BIN" ls-segments | head -1 )
INCREMENT_NOTE_FIRST="The increment contract maps to the shared widget implementation segment and keeps this rationale readable during connection review."
INCREMENT_NOTE_SECOND="Validated against the shared increment and decrement implementation."
INCREMENT_NOTE=$'The increment contract maps to the shared widget implementation segment and keeps this rationale readable during connection review.\n\nValidated against the shared increment and decrement implementation.'
INCREMENT_PLUMBING='The increment contract maps to the shared widget implementation segment and keeps this rationale readable during connection review.\n\nValidated against the shared increment and decrement implementation.'
echo "  inc:  $INC"
echo "  dec:  $DEC"
echo "  impl: $RS"
# The Increment endpoint is given with a redundant `main:` covering prefix
# (naming the source covering) — link accepts and strips it, like every
# other segment-address command. Decrement uses the bare hash.
( cd "$WORK/spec" && "$COVMAP_BIN" link widget_links "main:$INC" "$RS" \
  -m "$INCREMENT_NOTE_FIRST" -m "$INCREMENT_NOTE_SECOND" )
grep -qF "# note 3" "$WORK/spec/.covmap/connections/widget_links" \
  || { echo "  FAIL: format-5 link note stanza was not written"; exit 1; }
# Name the target after the first link. The first stored endpoint remains the
# resolving hash; the second is stored as @impl-widget. Degree must combine
# both spellings into one target node.
( cd "$WORK/impl_rs" && "$COVMAP_BIN" name "main:$RS" impl-widget )
if ( cd "$WORK/spec" \
  && "$COVMAP_BIN" link widget_links "$DEC" @impl-widget "positional note" >/dev/null 2>&1 ); then
  echo "  FAIL: link accepted a positional note"
  exit 1
fi
( cd "$WORK/spec" \
  && "$COVMAP_BIN" link widget_links "$DEC" @impl-widget -m one -m two >/dev/null )
( cd "$WORK/spec" && "$COVMAP_BIN" ls-links widget_links | grep -qF 'one\n\ntwo' ) \
  || { echo "  FAIL: repeated link messages did not form paragraphs"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" link widget_links "$DEC" @impl-widget -m "fn decrement" )

hr "uniform repeated message input across annotate, link, and iterator"
( cd "$WORK/spec" && "$COVMAP_BIN" annotate "main:$INC" \
  -m "increment segment rationale" -m "kept separate for review" >/dev/null )
[[ $(cd "$WORK/spec" && "$COVMAP_BIN" annotate "main:$INC") == \
  $'increment segment rationale\n\nkept separate for review' ]] \
  || { echo "  FAIL: repeated annotate messages did not form paragraphs"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" iter message_probe new main >/dev/null )
( cd "$WORK/spec" && "$COVMAP_BIN" iter message_probe next >/dev/null )
( cd "$WORK/spec" && "$COVMAP_BIN" iter message_probe done \
  -m "iterator verdict" -m "validation details" >/dev/null )
ITER_AUDIT=$(cd "$WORK/spec" && "$COVMAP_BIN" iter message_probe peek --all)
[[ $(printf '%s\n' "$ITER_AUDIT" | wc -l | tr -d ' ') == \
  $(cd "$WORK/spec" && "$COVMAP_BIN" ls main | wc -l | tr -d ' ') ]] \
  || { echo "  FAIL: iterator plumbing changed row cardinality"; exit 1; }
printf '%s\n' "$ITER_AUDIT" | grep -qF 'iterator verdict\n\nvalidation details' \
  || { echo "  FAIL: repeated iterator messages were not escaped on one line"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" rm iterator message_probe >/dev/null )

hr "connection iterator freezes two-sided links and rationale"
( cd "$WORK/spec" \
  && "$COVMAP_BIN" iter mapping_probe new connection widget_links --order source )
grep -qF "# kind=connection" "$WORK/spec/.covmap/iterators/mapping_probe" \
  || { echo "  FAIL: connection iterator ref omitted its kind"; exit 1; }
[[ $(grep -c $'^link\t' "$WORK/spec/.covmap/iterators/mapping_probe") == "2" ]] \
  || { echo "  FAIL: connection iterator did not freeze one task per link"; exit 1; }
MAPPING_PEEK=$( cd "$WORK/spec" && "$COVMAP_BIN" iter mapping_probe peek --all )
[[ $(printf '%s\n' "$MAPPING_PEEK" | wc -l | tr -d ' ') == "2" ]] \
  && printf '%s\n' "$MAPPING_PEEK" | grep -qF "$INCREMENT_PLUMBING" \
  || { echo "  FAIL: connection iterator audit omitted frozen rationale"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" iter mapping_probe choose "$INC" @impl-widget )
MAPPING_CURRENT=$( cd "$WORK/spec" && "$COVMAP_BIN" iter mapping_probe current )
[[ $(printf '%s\n' "$MAPPING_CURRENT" | grep -c -- '^--- content ') == "2" ]] \
  && printf '%s\n' "$MAPPING_CURRENT" | grep -qF "rationale" \
  && printf '%s\n' "$MAPPING_CURRENT" | grep -qF "$INCREMENT_NOTE_FIRST" \
  || { echo "  FAIL: connection iterator current omitted endpoint content or rationale"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" iter mapping_probe done -m "mapping verified" >/dev/null )

hr "unbound peer degrades inspection but blocks target mutation"
( cd "$WORK/spec" && "$COVMAP_BIN" connect main impl:main disposable_peer_ref )
( cd "$WORK/spec" && "$COVMAP_BIN" rm peer impl | grep -qF "removed peer binding 'impl'" )
FROZEN_WITHOUT_PEER=$( cd "$WORK/spec" && "$COVMAP_BIN" iter mapping_probe current )
[[ $(printf '%s\n' "$FROZEN_WITHOUT_PEER" | grep -c -- '^--- content ') == "2" ]] \
  && printf '%s\n' "$FROZEN_WITHOUT_PEER" | grep -q -- '^--- content target ' \
  || { echo "  FAIL: frozen connection iterator consulted the removed peer"; exit 1; }
UNBOUND_STATUS=$( cd "$WORK/spec" && "$COVMAP_BIN" status )
printf '%s\n' "$UNBOUND_STATUS" | grep -qF "unavailable: peer 'impl' is not bound"
printf '%s\n' "$UNBOUND_STATUS" | grep -qF "0 source-broken, target unchecked"
printf '%s\n' "$UNBOUND_STATUS" | grep -qxF "    source: files:2, segments:8, linked:2"
printf '%s\n' "$UNBOUND_STATUS" | grep -qxF "    target: (covering unavailable)"
UNBOUND_CONNECTION=$( cd "$WORK/spec" && "$COVMAP_BIN" show widget_links )
UNBOUND_SEGMENT=$( cd "$WORK/spec" && "$COVMAP_BIN" show "main:$INC" )
if ! UNBOUND_LINK=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show widget_links "$INC" "$RS" ); then
  echo "  FAIL: unavailable-target single-link inspection returned nonzero"
  exit 1
fi
printf '%s\n' "$UNBOUND_CONNECTION" | grep -qxF "  source: files:2, segments:8, linked:2"
printf '%s\n' "$UNBOUND_CONNECTION" | grep -qxF "  target: unchecked"
printf '%s\n' "$UNBOUND_SEGMENT" | grep -qF "(unchecked)"
printf '%s\n' "$UNBOUND_LINK" | grep -qF "target unchecked" \
  && printf '%s\n' "$UNBOUND_LINK" | grep -q -- '^--- content source main:' \
  && ! printf '%s\n' "$UNBOUND_LINK" | grep -q -- '^--- content target ' \
  || { echo "  FAIL: unavailable target did not preserve successful source-only link inspection"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" ls-links widget_links >/dev/null )
RESOLVE_ERR="$WORK/resolve.err"
( cd "$WORK/spec" && "$COVMAP_BIN" ls-links --resolve widget_links 2>"$RESOLVE_ERR" \
  | awk -F '\t' 'NF == 5 && $3 == "" && $4 == "" { ok++ } END { exit ok == 2 ? 0 : 1 }' )
grep -qF "peer 'impl' is unavailable" "$RESOLVE_ERR" \
  || { echo "  FAIL: resolved plumbing did not warn about the unbound peer"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" rm connection disposable_peer_ref )
[[ ! -e "$WORK/spec/.covmap/connections/disposable_peer_ref" ]] \
  || { echo "  FAIL: connection removal required an external peer binding"; exit 1; }
if ( cd "$WORK/spec" && "$COVMAP_BIN" link widget_links "$INC" "$RS" >/dev/null 2>&1 ); then
  echo "  FAIL: link accepted an unbound target peer"
  exit 1
fi
( cd "$WORK/spec" && "$COVMAP_BIN" peer bind impl ../impl_rs )
( cd "$WORK/spec" && "$COVMAP_BIN" rm iterator mapping_probe >/dev/null )

hr "portable connection survives clones at different checkout paths"
( cd "$WORK/spec" && git add errors.md widget.md .covmap \
  && git -c user.name=covmap -c user.email=covmap@example.invalid commit -qm "fixture" )
( cd "$WORK/impl_rs" && git init -q && git add widget.rs .covmap \
  && git -c user.name=covmap -c user.email=covmap@example.invalid commit -qm "fixture" )
mkdir -p "$WORK/review/deps"
git clone -q "$WORK/spec" "$WORK/review/spec-clone"
git clone -q "$WORK/impl_rs" "$WORK/review/deps/implementation"
cmp "$WORK/spec/.covmap/connections/widget_links" \
    "$WORK/review/spec-clone/.covmap/connections/widget_links"
[[ ! -e "$WORK/review/spec-clone/.covmap/local/peers" ]] \
  || { echo "  FAIL: clone unexpectedly contained local peer bindings"; exit 1; }
[[ $(find "$WORK/review/spec-clone/.covmap/objects" -type f 2>/dev/null | wc -l | tr -d ' ') == "0" ]] \
  || { echo "  FAIL: clone unexpectedly contained cached objects"; exit 1; }
( cd "$WORK/review/spec-clone" && "$COVMAP_BIN" fsck --offline --hydrate )
( cd "$WORK/review/spec-clone" && "$COVMAP_BIN" peer bind impl ../deps/implementation )
( cd "$WORK/review/spec-clone" && "$COVMAP_BIN" fsck )
cmp "$WORK/spec/.covmap/connections/widget_links" \
    "$WORK/review/spec-clone/.covmap/connections/widget_links"
[[ -z $(cd "$WORK/review/spec-clone" && git status --short) ]] \
  || { echo "  FAIL: hydration or peer binding dirtied the clone"; exit 1; }

hr "re-link with a new note updates it in place (not a no-op)"
( cd "$WORK/spec" && "$COVMAP_BIN" link widget_links "$DEC" "$RS" -m "fn decrement (revised)" )
( cd "$WORK/spec" && "$COVMAP_BIN" ls-links widget_links | grep -q "fn decrement (revised)" \
  && echo "  note updated OK" || { echo "  FAIL: note not updated"; exit 1; } )
( cd "$WORK/spec" && "$COVMAP_BIN" link widget_links "$DEC" "$RS" -m "" )
if ( cd "$WORK/spec" && "$COVMAP_BIN" ls-links widget_links | grep -q "fn decrement" ); then
  echo "  FAIL: explicit empty link message did not clear the note"
  exit 1
fi

hr "review surfaces: region union, resolved degree, wrapped notes, stable plumbing"
SHOW_HELP=$( "$COVMAP_BIN" show --help )
TOP_HELP=$( "$COVMAP_BIN" help 2>&1 )
if printf '%s\n' "$TOP_HELP" | grep -qE '^[[:space:]]+diff([[:space:]]|$)'; then
  echo "  FAIL: top-level help still advertises diff"
  exit 1
fi
for invocation in "diff" "diff main main" "diff --help" "help diff"; do
  read -r -a command_args <<< "$invocation"
  if REMOVED_DIFF_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" "${command_args[@]}" 2>&1 ); then
    echo "  FAIL: removed command accepted: $invocation"
    exit 1
  else
    REMOVED_DIFF_STATUS=$?
  fi
  [[ "$REMOVED_DIFF_STATUS" == "2" ]] \
    && printf '%s\n' "$REMOVED_DIFF_OUT" | grep -qxF "unknown command: diff" \
    || { echo "  FAIL: expected unknown-command error for: $invocation"; exit 1; }
done
printf '%s\n' "$SHOW_HELP" | grep -qF "segment, covering, region, link, or connection" \
  && printf '%s\n' "$TOP_HELP" | grep -qF "segment, covering, region, link, or connection" \
  || { echo "  FAIL: focused and top-level show help disagree"; exit 1; }
LS_HELP=$( "$COVMAP_BIN" ls --help )
printf '%s\n' "$LS_HELP" | grep -qF "list segments, optionally narrowed to regions" \
  && printf '%s\n' "$TOP_HELP" | grep -qF "list segments, optionally narrowed to regions" \
  || { echo "  FAIL: focused and top-level ls help disagree"; exit 1; }
HTML_HELP=$( "$COVMAP_BIN" html --help )
printf '%s\n' "$HTML_HELP" | grep -qF "render a static HTML browser" \
  && printf '%s\n' "$HTML_HELP" | grep -qF "auto-selected if only one exists" \
  && printf '%s\n' "$HTML_HELP" | grep -qF -- "--covering and --connection are mutually exclusive" \
  || { echo "  FAIL: focused html help omitted selection behavior"; exit 1; }
ITER_HELP=$( "$COVMAP_BIN" iter --help )
for expected in "new <C>" "new connection <K>" "next/current" "done/skip" "choose <addr>" "choose <source> <target>" "rewind [<addr>]" "status | finished" "covmap rm iterator <I>"; do
  printf '%s\n' "$ITER_HELP" | grep -qF "$expected" \
    || { echo "  FAIL: focused iterator help omitted '$expected'"; exit 1; }
done
if CONNECTION_ARITY_ERROR=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show widget_links aaa 2>&1 ); then
  echo "  FAIL: show connection accepted one endpoint"
  exit 1
fi
[[ "$CONNECTION_ARITY_ERROR" == *"expected no endpoints or exactly <A> <B>; got 1 endpoint argument(s)"* ]] \
  || { echo "  FAIL: show connection did not explain its endpoint arity"; exit 1; }

MULTI_LS=$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l main errors.md widget.md:10..20 widget.md:14..20 )
printf '%s\n' "$MULTI_LS"
[[ $(printf '%s\n' "$MULTI_LS" | wc -l | tr -d ' ') == "4" ]] \
  || { echo "  FAIL: overlapping multi-region ls duplicated or omitted segments"; exit 1; }
[[ $(printf '%s\n' "$MULTI_LS" | grep -c 'errors.md') == "1" \
  && $(printf '%s\n' "$MULTI_LS" | grep -c 'widget.md') == "3" ]] \
  && ! printf '%s\n' "$MULTI_LS" | grep -q 'widget.md:1..5' \
  || { echo "  FAIL: multi-region ls did not restrict the union"; exit 1; }

REGION_CONTENT=$( cd "$WORK/spec" && "$COVMAP_BIN" show main:widget.md:10..17 )
[[ $(printf '%s\n' "$REGION_CONTENT" | grep -c -- '^--- content ') == "2" ]] \
  && printf '%s\n' "$REGION_CONTENT" | grep -Eq '^10 \| ### Increment$' \
  && printf '%s\n' "$REGION_CONTENT" | grep -Eq '^14 \| ### Decrement$' \
  || { echo "  FAIL: region show did not default to one content block per segment"; exit 1; }
REGION_STRADDLING=$( cd "$WORK/spec" && "$COVMAP_BIN" show main:widget.md:11..15 )
[[ $(printf '%s\n' "$REGION_STRADDLING" | grep -c -- '^--- content ') == "2" ]] \
  && printf '%s\n' "$REGION_STRADDLING" | grep -Eq '^[[:space:]]*10 \| ### Increment$' \
  && printf '%s\n' "$REGION_STRADDLING" | grep -Eq '^[[:space:]]*16 \| `decrement` decreases' \
  || { echo "  FAIL: straddling region clipped intersecting segments to query boundaries"; exit 1; }
REGION_COMPACT=$( cd "$WORK/spec" && "$COVMAP_BIN" show main:widget.md:10..17 --no-content )
! printf '%s\n' "$REGION_COMPACT" | grep -q -- '^--- content ' \
  && printf '%s\n' "$REGION_COMPACT" | grep -q -- '    -> ' \
  || { echo "  FAIL: region --no-content did not retain compact relationships"; exit 1; }
LABEL_CONTENT=$( cd "$WORK/spec" && "$COVMAP_BIN" show --label Increment main --content-plain )
[[ $(printf '%s\n' "$LABEL_CONTENT" | grep -c -- '^--- content ') == "1" ]] \
  && printf '%s\n' "$LABEL_CONTENT" | grep -qE '^### Increment$' \
  && ! printf '%s\n' "$LABEL_CONTENT" | grep -qF '10 | ### Increment' \
  || { echo "  FAIL: label show did not emit plain segment content"; exit 1; }
LABEL_COMPACT=$( cd "$WORK/spec" && "$COVMAP_BIN" show --label Increment main )
! printf '%s\n' "$LABEL_COMPACT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: label lens stopped being compact by default"; exit 1; }
SEGMENT_CONTENT=$( cd "$WORK/spec" && "$COVMAP_BIN" show "main:$INC" )
printf '%s\n' "$SEGMENT_CONTENT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: focused segment did not default to numbered content"; exit 1; }
SEGMENT_COMPACT=$( cd "$WORK/spec" && "$COVMAP_BIN" show "main:$INC" --no-content )
! printf '%s\n' "$SEGMENT_COMPACT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: focused segment --no-content emitted content"; exit 1; }
LINK_CONTENT=$( cd "$WORK/spec" && "$COVMAP_BIN" show widget_links "$INC" "$RS" )
[[ $(printf '%s\n' "$LINK_CONTENT" | grep -c -- '^--- content ') == "2" ]] \
  && printf '%s\n' "$LINK_CONTENT" | grep -q -- '^--- content source main:' \
  && printf '%s\n' "$LINK_CONTENT" | grep -q -- '^--- content target main:@impl-widget ---$' \
  || { echo "  FAIL: single-link show did not emit role-qualified endpoint content"; exit 1; }
LINK_PLAIN=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show widget_links "$INC" "$RS" --content-plain )
[[ $(printf '%s\n' "$LINK_PLAIN" | grep -c -- '^--- content ') == "2" ]] \
  && printf '%s\n' "$LINK_PLAIN" | grep -qE '^### Increment$' \
  && printf '%s\n' "$LINK_PLAIN" | grep -qE '^pub struct Widget \{$' \
  && ! printf '%s\n' "$LINK_PLAIN" | grep -qF '10 | ### Increment' \
  || { echo "  FAIL: single-link --content-plain did not emit raw endpoint bytes"; exit 1; }
LINK_COMPACT=$( cd "$WORK/spec" && "$COVMAP_BIN" show widget_links "$INC" "$RS" --no-content )
! printf '%s\n' "$LINK_COMPACT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: single-link --no-content emitted content"; exit 1; }
if CONTENT_FLAG_ERROR=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show main:widget.md:10..17 --content plain 2>&1 ); then
  echo "  FAIL: show accepted plain as a stray positional content value"
  exit 1
fi
[[ "$CONTENT_FLAG_ERROR" == *"use --content-plain"* ]] \
  || { echo "  FAIL: show did not point the old plain spelling to --content-plain"; exit 1; }
if CONTENT_CONFLICT=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show "main:$INC" --no-content --content 2>&1 ); then
  echo "  FAIL: show accepted conflicting content modes"
  exit 1
fi
printf '%s\n' "$CONTENT_CONFLICT" | grep -qF "content format specified more than once" \
  || { echo "  FAIL: show content-mode conflict was not diagnosed"; exit 1; }
if SUMMARY_CONTENT=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show widget_links --content --all 2>&1 ); then
  echo "  FAIL: connection summary accepted a positive content mode"
  exit 1
fi
printf '%s\n' "$SUMMARY_CONTENT" \
  | grep -qF "show connection 'widget_links': --content is not valid for a connection summary" \
  || { echo "  FAIL: summary content error did not win over valid --all"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" show widget_links --no-content --all >/dev/null )
if COVERING_CONTENT=$( cd "$WORK/spec" && "$COVMAP_BIN" show main --content 2>&1 ); then
  echo "  FAIL: covering summary accepted a positive content mode"
  exit 1
fi
printf '%s\n' "$COVERING_CONTENT" \
  | grep -qF "show covering 'main': --content is not valid for a covering summary" \
  || { echo "  FAIL: covering summary content error was not explicit"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" show main --no-content >/dev/null )
if REGION_ALL=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show main:widget.md:10..17 --all 2>&1 ); then
  echo "  FAIL: region view accepted connection-only --all"
  exit 1
fi
printf '%s\n' "$REGION_ALL" | grep -qF -- "--all is only valid for a connection summary" \
  || { echo "  FAIL: region --all rejection was not explicit"; exit 1; }

( cd "$WORK/spec" && "$COVMAP_BIN" iter content_probe new main --label Increment >/dev/null )
ITER_NEXT=$( cd "$WORK/spec" && "$COVMAP_BIN" iter content_probe next )
printf '%s\n' "$ITER_NEXT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: iterator next did not default to frozen content"; exit 1; }
ITER_CURRENT=$( cd "$WORK/spec" && "$COVMAP_BIN" iter content_probe current )
printf '%s\n' "$ITER_CURRENT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: iterator current did not default to frozen content"; exit 1; }
ITER_CURRENT_COMPACT=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" iter content_probe current --no-content )
! printf '%s\n' "$ITER_CURRENT_COMPACT" | grep -q -- '^--- content ' \
  || { echo "  FAIL: iterator current --no-content emitted content"; exit 1; }
ITER_PEEK=$( cd "$WORK/spec" && "$COVMAP_BIN" iter content_probe peek )
! printf '%s\n' "$ITER_PEEK" | grep -q -- '^--- content ' \
  || { echo "  FAIL: iterator peek stopped being compact by default"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" rm iterator content_probe >/dev/null )

REGION_LINKED=$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l main widget.md:10..13 --linked )
[[ $(printf '%s\n' "$REGION_LINKED" | wc -l | tr -d ' ') == "1" \
  && "$REGION_LINKED" == *$'\tIncrement\twidget.md:10..13\t'* ]] \
  || { echo "  FAIL: linked filter did not intersect the region union"; exit 1; }
REGION_LABEL=$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l main widget.md:14..17 --label Increment )
[[ -z "$REGION_LABEL" ]] \
  || { echo "  FAIL: label filter did not intersect the region union"; exit 1; }
IMPLICIT_LINKED=$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l --linked )
[[ "$IMPLICIT_LINKED" == "$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l main --linked )" ]] \
  || { echo "  FAIL: implicit HEAD changed linked-filter results"; exit 1; }

if BAD_REGION=$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l main widget.md:20..10 2>&1 ); then
  echo "  FAIL: reversed region unexpectedly succeeded"
  exit 1
fi
printf '%s\n' "$BAD_REGION" | grep -qF "invalid region 'widget.md:20..10'" \
  || { echo "  FAIL: invalid region did not name the offending token"; exit 1; }

if BAD_RANGE=$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l main widget.md:10 2>&1 ); then
  echo "  FAIL: single-line region unexpectedly succeeded"
  exit 1
fi
printf '%s\n' "$BAD_RANGE" | grep -qF "a line range must use a..b" \
  || { echo "  FAIL: single-line region error misdiagnosed the range"; exit 1; }

if BAD_COVERING=$( cd "$WORK/spec" && "$COVMAP_BIN" ls -l typo 2>&1 ); then
  echo "  FAIL: unknown covering/region unexpectedly succeeded"
  exit 1
fi
printf '%s\n' "$BAD_COVERING" | grep -qF "'typo' is neither an existing covering nor a covered file" \
  || { echo "  FAIL: covering typo did not explain the ambiguity"; exit 1; }

SHOW_WIDGET_LINKS=$( cd "$WORK/spec" && "$COVMAP_BIN" show widget_links )
printf '%s\n' "$SHOW_WIDGET_LINKS"
printf '%s\n' "$SHOW_WIDGET_LINKS" | grep -qF "degree max-out 1, max-in 2" \
  || { echo "  FAIL: connection degree did not combine hash and @name target spellings"; exit 1; }
printf '%s\n' "$SHOW_WIDGET_LINKS" | grep -qF "2 <- unknown widget.rs:1..28" \
  || { echo "  FAIL: resolved fan-in hub was not reported"; exit 1; }
printf '%s\n' "$SHOW_WIDGET_LINKS" | grep -qF "    The increment contract maps to the shared widget implementation segment" \
  || { echo "  FAIL: long link note was not wrapped beneath the endpoint pair"; exit 1; }
printf '%s\n' "$SHOW_WIDGET_LINKS" | grep -qF "    Validated against the shared increment and decrement implementation." \
  || { echo "  FAIL: multiline link note paragraph was not rendered"; exit 1; }

RESOLVED_PLUMBING=$( cd "$WORK/spec" && "$COVMAP_BIN" ls-links --resolve widget_links )
[[ $(printf '%s\n' "$RESOLVED_PLUMBING" | wc -l | tr -d ' ') == "2" ]] \
  || { echo "  FAIL: resolved plumbing changed row cardinality"; exit 1; }
printf '%s\n' "$RESOLVED_PLUMBING" | grep -qF "$INCREMENT_PLUMBING" \
  || { echo "  FAIL: resolved plumbing changed the long note"; exit 1; }
STATUS_REVIEW=$( cd "$WORK/spec" && "$COVMAP_BIN" status )
if printf '%s\n' "$STATUS_REVIEW" | grep -q "degree"; then
  echo "  FAIL: status gained degree detail"
  exit 1
fi

hr "fsck (clean)"
( cd "$WORK/spec" && "$COVMAP_BIN" fsck )

hr "label the Increment segment as 'mapped'"
( cd "$WORK/spec" && "$COVMAP_BIN" label "main:$INC" mapped )

INC_AFTER=$( cd "$WORK/spec" && "$COVMAP_BIN" rev-parse "main:$INC" )
[[ "$INC_AFTER" == "$INC" ]] \
  && echo "  hash unchanged after relabel" \
  || { echo "  FAIL: relabel changed $INC to $INC_AFTER"; exit 1; }

if BROKEN_AFTER_LABEL=$( cd "$WORK/spec" && "$COVMAP_BIN" fsck --broken-links ); then
  [[ -z "$BROKEN_AFTER_LABEL" ]] \
    && echo "  existing hash-addressed link still resolves" \
    || { echo "  FAIL: fsck succeeded but reported a broken link"; printf '%s\n' "$BROKEN_AFTER_LABEL"; exit 1; }
else
  echo "  FAIL: relabel broke a link"
  printf '%s\n' "$BROKEN_AFTER_LABEL"
  exit 1
fi

hr "rev-parse <hash-prefix>"
SHORT="${INC:0:8}"
( cd "$WORK/spec" && "$COVMAP_BIN" rev-parse "$SHORT" || true )

hr "simulate spec drift — edit Decrement section"
python3 - <<PY
from pathlib import Path
p = Path("$WORK/spec/widget.md")
t = p.read_text()
t = t.replace(
    "decreases the counter by one. The counter is allowed to go negative.",
    "decreases the counter by one, but refuses to go below zero.",
)
p.write_text(t)
PY

hr "status (should report drift: 1 file edited)"
STATUS_AFTER_EDIT=$( cd "$WORK/spec" && "$COVMAP_BIN" status )
printf '%s\n' "$STATUS_AFTER_EDIT"
grep -Fq "    edited: widget.md" <<<"$STATUS_AFTER_EDIT" \
  || { echo "  FAIL: status did not name the edited file"; exit 1; }

hr "fsck --broken-links (none: relabeling preserved Increment, Decrement is only drifted)"
if BROKEN_AFTER_EDIT=$( cd "$WORK/spec" && "$COVMAP_BIN" fsck --broken-links ); then
  [[ -z "$BROKEN_AFTER_EDIT" ]] \
    && echo "  no broken links" \
    || { echo "  FAIL: fsck succeeded but reported a broken link"; printf '%s\n' "$BROKEN_AFTER_EDIT"; exit 1; }
else
  echo "  FAIL: drift alone broke a link"
  printf '%s\n' "$BROKEN_AFTER_EDIT"
  exit 1
fi

hr "iter new refuses a drifted cache miss with recovery guidance"
rm -f "$(object_file "$WORK/spec" "$DEC")"
if CAT_DRIFT=$( cd "$WORK/spec" && "$COVMAP_BIN" cat-segment "${DEC:0:8}" 2>&1 ); then
  echo "  FAIL: cat-segment returned drifted source for a missing live object"
  exit 1
fi
printf '%s\n' "$CAT_DRIFT" | grep -qF "resolved but recorded bytes are unavailable" \
  || { echo "  FAIL: cat-segment did not distinguish a live hash from missing bytes"; exit 1; }
if SHOW_DRIFT=$( cd "$WORK/spec" && "$COVMAP_BIN" show "main:$DEC" 2>&1 ); then
  echo "  FAIL: focused show succeeded without recorded bytes"
  exit 1
fi
printf '%s\n' "$SHOW_DRIFT" | grep -qF "segment $DEC" \
  && printf '%s\n' "$SHOW_DRIFT" | grep -qF "content unavailable" \
  || { echo "  FAIL: focused content failure did not preserve context and diagnose the error"; exit 1; }
if REGION_DRIFT=$( cd "$WORK/spec" \
  && "$COVMAP_BIN" show main:widget.md:10..17 2>&1 ); then
  echo "  FAIL: region show succeeded with unavailable selected content"
  exit 1
fi
printf '%s\n' "$REGION_DRIFT" | grep -Eq '^[[:space:]]*10 \| ### Increment$' \
  && printf '%s\n' "$REGION_DRIFT" | grep -qF "widget.md:14..17" \
  && printf '%s\n' "$REGION_DRIFT" | grep -qF "content unavailable" \
  || { echo "  FAIL: region content failure suppressed context or later output"; exit 1; }
if ITER_DRIFT=$( cd "$WORK/spec" && "$COVMAP_BIN" iter drift_probe new main --label Decrement 2>&1 ); then
  echo "  FAIL: iter new froze a task whose recorded bytes were unavailable"
  exit 1
fi
printf '%s\n' "$ITER_DRIFT" | grep -qF "recorded bytes unavailable" \
  && printf '%s\n' "$ITER_DRIFT" | grep -qF 'run `covmap hydrate`' \
  || { echo "  FAIL: iter new did not explain missing-recorded-byte recovery"; exit 1; }
[[ ! -e "$WORK/spec/.covmap/iterators/drift_probe" ]] \
  || { echo "  FAIL: failed iter new left a frozen worklist"; exit 1; }

hr "recut Decrement (the old hash-addressed endpoint now breaks)"
RECUT_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" recut "main:$DEC" )
printf '  %s\n' "$RECUT_OUT"
DEC_AFTER="${RECUT_OUT##* -> }"
[[ "$DEC_AFTER" != "$DEC" ]] \
  || { echo "  FAIL: content-changing recut preserved $DEC"; exit 1; }

EXPECTED_BROKEN=$(printf 'widget_links\t%s\t%s' "$DEC" "@impl-widget")
if BROKEN_AFTER_RECUT=$( cd "$WORK/spec" && "$COVMAP_BIN" fsck --broken-links ); then
  echo "  FAIL: expected the stale Decrement hash endpoint to be broken"
  exit 1
else
  [[ "$BROKEN_AFTER_RECUT" == "$EXPECTED_BROKEN" ]] \
    && echo "  exactly one expected broken link reported" \
    || { echo "  FAIL: unexpected broken-link report"; printf '%s\n' "$BROKEN_AFTER_RECUT"; exit 1; }
fi

hr "prune widget_links (drops the stale Decrement link)"
PRUNE_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" prune widget_links )
printf '%s\n' "$PRUNE_OUT"
printf '%s\n' "$PRUNE_OUT" | grep -qF "prune: 1 link(s) dropped, 1 kept" \
  || { echo "  FAIL: prune did not report one dropped and one kept link"; exit 1; }

LINK_COUNT=$( cd "$WORK/spec" && "$COVMAP_BIN" ls-links widget_links | wc -l | tr -d ' ' )
[[ "$LINK_COUNT" == "1" ]] \
  && echo "  one live link remains" \
  || { echo "  FAIL: expected one live link after prune, found $LINK_COUNT"; exit 1; }

hr "same-repository connection lifecycle and rename repair"
ERROR_HASH=$( cd "$WORK/spec" && "$COVMAP_BIN" ls main | grep -F 'errors.md' | cut -f1 )
IDENTITY_HASH=$( cd "$WORK/spec" && "$COVMAP_BIN" rev-parse main:widget.md:22 )
RESET_HASH=$( cd "$WORK/spec" && "$COVMAP_BIN" rev-parse main:widget.md:18 )
( cd "$WORK/spec" && "$COVMAP_BIN" name "main:$ERROR_HASH" audit-source )
( cd "$WORK/spec" && "$COVMAP_BIN" name "main:$IDENTITY_HASH" audit-target )
( cd "$WORK/spec" && "$COVMAP_BIN" name "main:$RESET_HASH" audit-target-two )
( cd "$WORK/spec" && "$COVMAP_BIN" connect main main self_audit )

STATUS_SELF=$( cd "$WORK/spec" && "$COVMAP_BIN" status )
SHOW_SELF=$( cd "$WORK/spec" && "$COVMAP_BIN" show self_audit )
printf '%s\n' "$STATUS_SELF" | grep -qF "  self_audit  main -> main (self-map)  links:0" \
  || { echo "  FAIL: status did not identify the same-repository connection"; exit 1; }
printf '%s\n' "$SHOW_SELF" | grep -qF "main -> main (self-map)" \
  || { echo "  FAIL: show did not identify the same-repository connection"; exit 1; }

REPAIR_NOTE='literal $HOME, apostrophe '"'"', and `touch SHOULD_NOT_EXIST`'
SECOND_REPAIR_NOTE='fan-out second link'
( cd "$WORK/spec" && "$COVMAP_BIN" link self_audit @audit-source @audit-target -m "$REPAIR_NOTE" )
( cd "$WORK/spec" && "$COVMAP_BIN" link self_audit @audit-source @audit-target-two -m "$SECOND_REPAIR_NOTE" )

hr "subdivision diagnoses name narrowing and broken hash endpoints"
NAME_SPLIT=$( cd "$WORK/spec" && "$COVMAP_BIN" split main:@audit-source 8 )
printf '%s\n' "$NAME_SPLIT"
printf '%s\n' "$NAME_SPLIT" | grep -qF "name endpoint '@audit-source' will narrow from 1..10 to 1..7" \
  || { echo "  FAIL: named subdivision did not report its narrowed range"; exit 1; }
[[ $(printf '%s\n' "$NAME_SPLIT" | grep -cF "name endpoint '@audit-source' will narrow") == "1" ]] \
  || { echo "  FAIL: named subdivision repeated an identical fan-out warning"; exit 1; }
printf '%s\n' "$NAME_SPLIT" | grep -qF "inbound connections stored in another repository cannot be discovered" \
  || { echo "  FAIL: subdivision omitted the inbound-discovery limit"; exit 1; }

STATUS_HASH=$( cd "$WORK/spec" && "$COVMAP_BIN" rev-parse main:widget.md:26 )
( cd "$WORK/spec" && "$COVMAP_BIN" link self_audit "$STATUS_HASH" @audit-target-two -m "hash subdivision" )
HASH_SPLIT=$( cd "$WORK/spec" && "$COVMAP_BIN" split main:widget.md:26 28 )
printf '%s\n' "$HASH_SPLIT"
printf '%s\n' "$HASH_SPLIT" | grep -qF "hash endpoint '$STATUS_HASH' will become broken" \
  || { echo "  FAIL: hash-addressed subdivision was not diagnosed"; exit 1; }
PRUNE_SPLIT=$( cd "$WORK/spec" && "$COVMAP_BIN" prune self_audit )
printf '%s\n' "$PRUNE_SPLIT" | grep -qF "prune: 1 link(s) dropped, 2 kept" \
  || { echo "  FAIL: subdivision did not produce exactly one broken hash link"; exit 1; }

run_repair_block() {
  local output="$1"
  local script
  [[ $(printf '%s\n' "$output" | grep -c '^--- covmap repair begin ---$') == "1" \
    && $(printf '%s\n' "$output" | grep -c '^--- covmap repair end ---$') == "1" ]] \
    || { echo "  FAIL: rename did not emit exactly one repair block"; printf '%s\n' "$output"; exit 1; }
  script=$(printf '%s\n' "$output" \
    | sed -n '/^--- covmap repair begin ---$/,/^--- covmap repair end ---$/p' \
    | sed '1d;$d')
  [[ -n "$script" ]] \
    || { echo "  FAIL: rename emitted no repair block"; printf '%s\n' "$output"; exit 1; }
  ( cd "$WORK/spec" && PATH="$(dirname "$COVMAP_BIN"):$PATH" sh -eu -c "$script" )
}

SOURCE_RENAME=$( cd "$WORK/spec" && "$COVMAP_BIN" name main:@audit-source audit-source-next )
printf '%s\n' "$SOURCE_RENAME"
printf '%s\n' "$SOURCE_RENAME" | grep -qF "stored source endpoint '@audit-source' is now broken" \
  || { echo "  FAIL: source-side rename impact was not reported"; exit 1; }
run_repair_block "$SOURCE_RENAME"

TARGET_RENAME=$( cd "$WORK/spec" && "$COVMAP_BIN" name main:@audit-target audit-target-next )
printf '%s\n' "$TARGET_RENAME"
printf '%s\n' "$TARGET_RENAME" | grep -qF "stored target endpoint '@audit-target' is now broken" \
  || { echo "  FAIL: target-side rename impact was not reported"; exit 1; }
run_repair_block "$TARGET_RENAME"

[[ ! -e "$WORK/spec/SHOULD_NOT_EXIST" ]] \
  || { echo "  FAIL: repair note syntax was executed by the shell"; exit 1; }

link_note() {
  local source="$1" target="$2"
  awk -F '\t' -v source="$source" -v target="$target" '
    $1 == source && $2 == target {
      print substr($0, length($1) + length($2) + 3)
      exit
    }
  '
}

SELF_AUDIT_LINKS=$( cd "$WORK/spec" && "$COVMAP_BIN" ls-links self_audit )
ACTUAL_REPAIR_NOTE=$(printf '%s\n' "$SELF_AUDIT_LINKS" \
  | link_note @audit-source-next @audit-target-next)
[[ "$ACTUAL_REPAIR_NOTE" == "$REPAIR_NOTE" ]] \
  || { echo "  FAIL: repair changed the link note"; exit 1; }
ACTUAL_SECOND_NOTE=$(printf '%s\n' "$SELF_AUDIT_LINKS" \
  | link_note @audit-source-next @audit-target-two)
[[ "$ACTUAL_SECOND_NOTE" == "$SECOND_REPAIR_NOTE" ]] \
  || { echo "  FAIL: fan-out repair changed the second link note"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" fsck )

hr "rm link accepts exact @name endpoints"
( cd "$WORK/spec" && "$COVMAP_BIN" rm link self_audit @audit-source-next @audit-target-next | grep -qF "removed link '@audit-source-next' -> '@audit-target-next' from connection 'self_audit'" )
[[ $( cd "$WORK/spec" && "$COVMAP_BIN" ls-links self_audit | wc -l | tr -d ' ' ) == "1" ]] \
  || { echo "  FAIL: name-addressed rm link did not remove the link"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" link self_audit @audit-source-next @audit-target-next -m "$REPAIR_NOTE" )

hr "rm connection removes only the ref and warns about the default report"
( cd "$WORK/spec" && "$COVMAP_BIN" html --connection self_audit )
OBJECTS_BEFORE_CONNECTION_RM=$(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ')
COVERINGS_BEFORE_CONNECTION_RM=$(find "$WORK/spec/.covmap/coverings" -type f | wc -l | tr -d ' ')
CONNECTION_RM_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" rm connection self_audit 2>&1 )
printf '%s\n' "$CONNECTION_RM_OUT"
printf '%s\n' "$CONNECTION_RM_OUT" | grep -qF "removed connection 'self_audit': 2 link(s) from main -> main (self-map)" \
  || { echo "  FAIL: connection removal summary omitted link count or coverings"; exit 1; }
printf '%s\n' "$CONNECTION_RM_OUT" | grep -qF ".covmap/report.html may be stale" \
  || { echo "  FAIL: connection removal did not warn about the default report"; exit 1; }
[[ ! -e "$WORK/spec/.covmap/connections/self_audit" ]] \
  || { echo "  FAIL: rm connection left the ref behind"; exit 1; }
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "$OBJECTS_BEFORE_CONNECTION_RM" ]] \
  || { echo "  FAIL: rm connection changed the object store"; exit 1; }
[[ $(find "$WORK/spec/.covmap/coverings" -type f | wc -l | tr -d ' ') == "$COVERINGS_BEFORE_CONNECTION_RM" ]] \
  || { echo "  FAIL: rm connection changed a covering"; exit 1; }
if ( cd "$WORK/spec" && "$COVMAP_BIN" show self_audit >/dev/null 2>&1 ); then
  echo "  FAIL: removed connection is still showable"
  exit 1
fi

hr "rm connection refuses to delete a malformed ref"
printf '# source_covering=main\nmalformed-link\n' > "$WORK/spec/.covmap/connections/malformed"
if ( cd "$WORK/spec" && "$COVMAP_BIN" rm connection malformed >/dev/null 2>&1 ); then
  echo "  FAIL: malformed connection was silently deleted"
  exit 1
fi
[[ -e "$WORK/spec/.covmap/connections/malformed" ]] \
  || { echo "  FAIL: malformed connection ref was deleted"; exit 1; }
if MALFORMED_CONNECTION_RM_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" rm covering main 2>&1 ); then
  echo "  FAIL: rm ignored malformed connection inventory"
  exit 1
fi
printf '%s\n' "$MALFORMED_CONNECTION_RM_OUT" \
  | grep -qF "$WORK/spec/.covmap/connections/malformed" \
  || { echo "  FAIL: rm did not identify the malformed connection path"; exit 1; }
printf '%s\n' "$MALFORMED_CONNECTION_RM_OUT" | grep -qF "blocked for every covering" \
  || { echo "  FAIL: rm did not explain malformed-connection scope"; exit 1; }
printf '%s\n' "$MALFORMED_CONNECTION_RM_OUT" \
  | grep -qF "\`covmap rm connection\` also refuses malformed refs" \
  || { echo "  FAIL: rm did not explain malformed-connection recovery"; exit 1; }
rm "$WORK/spec/.covmap/connections/malformed"

hr "typed rm refuses dependencies and preserves advisory iterators"
"$COVMAP_BIN" rm --help | grep -qF "rm covering <C>" \
  || { echo "  FAIL: focused help omitted covering rm"; exit 1; }
if MISSING_RM_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" rm covering absent 2>&1 ); then
  echo "  FAIL: rm accepted a nonexistent covering"
  exit 1
fi
printf '%s\n' "$MISSING_RM_OUT" | grep -qF "no such covering 'absent'" \
  || { echo "  FAIL: rm did not report a clean missing-covering error"; exit 1; }

hr "explicit-name rm handles current and unreadable HEAD state"
EXPLICIT_RM_REPO="$WORK/explicit_rm"
mkdir -p "$EXPLICIT_RM_REPO"
printf 'explicit removal\n' > "$EXPLICIT_RM_REPO/source.txt"
( cd "$EXPLICIT_RM_REPO" && "$COVMAP_BIN" init >/dev/null \
  && printf '/source.txt\n' > .covmap/include \
  && "$COVMAP_BIN" cover >/dev/null )
EXPLICIT_HEAD_OUT=$( cd "$EXPLICIT_RM_REPO" && "$COVMAP_BIN" rm covering main 2>&1 )
printf '%s\n' "$EXPLICIT_HEAD_OUT" | grep -qF "HEAD still names removed covering 'main'" \
  || { echo "  FAIL: explicit removal of HEAD's target omitted the unborn note"; exit 1; }
( cd "$EXPLICIT_RM_REPO" && "$COVMAP_BIN" cover >/dev/null \
  && "$COVMAP_BIN" cover draft >/dev/null )
printf 'not a valid covering name\n' > "$EXPLICIT_RM_REPO/.covmap/HEAD"
if EXPLICIT_BAD_HEAD_OUT=$( cd "$EXPLICIT_RM_REPO" && "$COVMAP_BIN" rm covering draft 2>&1 ); then
  :
else
  echo "  FAIL: explicit-name rm depended on readable HEAD"
  printf '%s\n' "$EXPLICIT_BAD_HEAD_OUT"
  exit 1
fi
[[ ! -e "$EXPLICIT_RM_REPO/.covmap/coverings/draft" ]] \
  || { echo "  FAIL: explicit-name rm left its covering ref behind"; exit 1; }
printf '%s\n' "$EXPLICIT_BAD_HEAD_OUT" \
  | grep -qF "no covering-specific selection policy for 'draft' was present" \
  || { echo "  FAIL: rm implied an absent covering policy was retained"; exit 1; }
printf '%s\n' "$EXPLICIT_BAD_HEAD_OUT" | grep -qF "HEAD still names" \
  && { echo "  FAIL: unreadable HEAD produced an unsupported unborn note"; exit 1; }

( cd "$WORK/spec" && "$COVMAP_BIN" cover retired )
mkdir -p "$WORK/spec/.covmap/selections/retired"
printf '/errors.md\n' > "$WORK/spec/.covmap/selections/retired/include"
( cd "$WORK/spec" && "$COVMAP_BIN" iter retirement new retired >/dev/null )
( cd "$WORK/spec" && "$COVMAP_BIN" connect retired main retirement_map >/dev/null )
if CONNECTION_DEP_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" rm covering retired 2>&1 ); then
  echo "  FAIL: rm accepted a connection dependency"
  exit 1
fi
printf '%s\n' "$CONNECTION_DEP_OUT" | grep -qF "connection 'retirement_map' (source)" \
  || { echo "  FAIL: connection dependency diagnostic was missing"; exit 1; }
printf '%s\n' "$CONNECTION_DEP_OUT" | grep -qF "iterator 'retirement'" \
  && { echo "  FAIL: blocked rm reported an advisory iterator"; exit 1; }
[[ -e "$WORK/spec/.covmap/coverings/retired" ]] \
  || { echo "  FAIL: blocked rm changed the covering"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" rm connection retirement_map >/dev/null )

OBJECTS_BEFORE_REMOVE=$(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ')
HEAD_BEFORE_REMOVE=$(cat "$WORK/spec/.covmap/HEAD")
RM_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" rm covering retired 2>&1 )
printf '%s\n' "$RM_OUT"
printf '%s\n' "$RM_OUT" | grep -qF "removed covering 'retired'; it had 2 segment(s)" \
  || { echo "  FAIL: removal summary omitted covering and segment count"; exit 1; }
printf '%s\n' "$RM_OUT" | grep -qF "iterator 'retirement'" \
  || { echo "  FAIL: rm omitted the surviving iterator warning"; exit 1; }
printf '%s\n' "$RM_OUT" | grep -qF "remains usable after removal" \
  || { echo "  FAIL: rm did not explain iterator survival"; exit 1; }
printf '%s\n' "$RM_OUT" | grep -qF "objects and selection policy for 'retired' were retained" \
  || { echo "  FAIL: rm omitted retained-policy guidance"; exit 1; }
printf '%s\n' "$RM_OUT" \
  | grep -qF "inbound connections stored in another repository cannot be discovered" \
  || { echo "  FAIL: removal omitted the inbound-discovery limit"; exit 1; }
[[ ! -e "$WORK/spec/.covmap/coverings/retired" ]] \
  || { echo "  FAIL: rm left its ref behind"; exit 1; }
[[ -f "$WORK/spec/.covmap/selections/retired/include" ]] \
  || { echo "  FAIL: rm deleted covering-specific selection policy"; exit 1; }
[[ $(cat "$WORK/spec/.covmap/HEAD") == "$HEAD_BEFORE_REMOVE" ]] \
  || { echo "  FAIL: rm changed HEAD"; exit 1; }
[[ $(find "$WORK/spec/.covmap/objects" -type f | wc -l | tr -d ' ') == "$OBJECTS_BEFORE_REMOVE" ]] \
  || { echo "  FAIL: rm changed the object store"; exit 1; }
[[ -e "$WORK/spec/.covmap/connections/widget_links" ]] \
  || { echo "  FAIL: rm changed an unrelated connection"; exit 1; }
( cd "$WORK/spec" && "$COVMAP_BIN" iter retirement status >/dev/null )
( cd "$WORK/spec" && "$COVMAP_BIN" fsck >/dev/null )

hr "rm warns but proceeds when iterator state is malformed"
( cd "$WORK/spec" && "$COVMAP_BIN" cover warning_only >/dev/null )
printf 'malformed-iterator\n' > "$WORK/spec/.covmap/iterators/malformed_warning"
MALFORMED_ITER_RM_OUT=$( cd "$WORK/spec" && "$COVMAP_BIN" rm covering warning_only 2>&1 )
printf '%s\n' "$MALFORMED_ITER_RM_OUT" | grep -qF ".covmap/iterators/malformed_warning" \
  || { echo "  FAIL: rm did not identify malformed iterator state"; exit 1; }
printf '%s\n' "$MALFORMED_ITER_RM_OUT" | grep -qF "iterator state is advisory" \
  || { echo "  FAIL: rm did not explain fail-open iterator discovery"; exit 1; }
[[ ! -e "$WORK/spec/.covmap/coverings/warning_only" ]] \
  || { echo "  FAIL: malformed iterator state blocked rm"; exit 1; }
rm "$WORK/spec/.covmap/iterators/malformed_warning"

hr "removing HEAD leaves an unborn covering that cover recreates"
HEAD_LIFECYCLE="$WORK/head_lifecycle"
mkdir -p "$HEAD_LIFECYCLE"
printf 'recreate me\n' > "$HEAD_LIFECYCLE/source.txt"
( cd "$HEAD_LIFECYCLE" && "$COVMAP_BIN" init >/dev/null \
  && printf '/source.txt\n' > .covmap/include \
  && "$COVMAP_BIN" cover >/dev/null \
  && "$COVMAP_BIN" rm covering HEAD >/dev/null )
[[ $(cat "$HEAD_LIFECYCLE/.covmap/HEAD") == "main" \
  && ! -e "$HEAD_LIFECYCLE/.covmap/coverings/main" ]] \
  || { echo "  FAIL: removing HEAD did not leave the expected unborn default"; exit 1; }
( cd "$HEAD_LIFECYCLE" && "$COVMAP_BIN" status >/dev/null && "$COVMAP_BIN" fsck >/dev/null )
if UNBORN_ITER_OUT=$( cd "$HEAD_LIFECYCLE" && "$COVMAP_BIN" iter unborn new HEAD 2>&1 ); then
  echo "  FAIL: covering-dependent command accepted an unborn HEAD"
  exit 1
fi
printf '%s\n' "$UNBORN_ITER_OUT" | grep -qF "covering 'main' not found" \
  || { echo "  FAIL: unborn HEAD did not fail cleanly"; exit 1; }
( cd "$HEAD_LIFECYCLE" && "$COVMAP_BIN" cover >/dev/null && "$COVMAP_BIN" fsck )
[[ -e "$HEAD_LIFECYCLE/.covmap/coverings/main" ]] \
  || { echo "  FAIL: cover did not recreate the unborn default covering"; exit 1; }

hr "rm refuses to delete a malformed covering ref"
printf 'malformed-covering-row\n' > "$WORK/spec/.covmap/coverings/malformed"
if ( cd "$WORK/spec" && "$COVMAP_BIN" rm covering malformed >/dev/null 2>&1 ); then
  echo "  FAIL: malformed covering was silently deleted"
  exit 1
fi
[[ -e "$WORK/spec/.covmap/coverings/malformed" ]] \
  || { echo "  FAIL: malformed covering ref was deleted"; exit 1; }
rm "$WORK/spec/.covmap/coverings/malformed"

hr "final fsck"
( cd "$WORK/spec" && "$COVMAP_BIN" fsck )
( cd "$WORK/impl_rs" && "$COVMAP_BIN" fsck )

hr "render html report"
( cd "$WORK/spec" && "$COVMAP_BIN" html )
ls -la "$WORK/spec/.covmap/report.html"
echo "  size: $(wc -c < "$WORK/spec/.covmap/report.html") bytes"

hr "render html for a specific connection (--connection selector)"
( cd "$WORK/spec" && "$COVMAP_BIN" html --connection widget_links -o "$WORK/spec/.covmap/widget_links.html" )
grep -q "widget_links" "$WORK/spec/.covmap/widget_links.html" \
  && echo "  OK  connection-scoped report names the connection" \
  || { echo "  FAIL: connection missing from --connection report"; exit 1; }

hr "named counts preserve occurrence, integrity, and unavailable-side semantics"
(
  mkdir -p "$WORK/counts"
  cd "$WORK/counts"
  "$COVMAP_BIN" init >/dev/null
  printf 'same\nsame\nunused\n' > left.txt
  printf 'target\nspare\n' > right.txt
  printf '/left.txt\n' > .covmap/include
  "$COVMAP_BIN" cover >/dev/null
  "$COVMAP_BIN" status | grep -xF 'covering main: files:1, segments:1' >/dev/null
  "$COVMAP_BIN" split main:left.txt 2 3 >/dev/null
  "$COVMAP_BIN" status | grep -xF 'covering main: files:1, segments:3' >/dev/null
  "$COVMAP_BIN" name main:left.txt:1 first >/dev/null
  "$COVMAP_BIN" name main:left.txt:2 second >/dev/null
  "$COVMAP_BIN" name main:left.txt:3 third >/dev/null
  "$COVMAP_BIN" label main:@second ignored >/dev/null
  printf '/right.txt\n' > .covmap/include
  "$COVMAP_BIN" cover target >/dev/null
  "$COVMAP_BIN" split target:right.txt 2 >/dev/null
  "$COVMAP_BIN" name target:right.txt:1 hub >/dev/null
  "$COVMAP_BIN" name target:right.txt:2 spare >/dev/null
  "$COVMAP_BIN" connect main target count_map >/dev/null
  SAME=$("$COVMAP_BIN" rev-parse main:@first)
  HUB=$("$COVMAP_BIN" rev-parse target:@hub)

  # Check the complete status block and show prefix through the actual CLI.
  check_counts() {
    local links="$1" integrity="$2" source="$3" target="$4"
    local shown_target="${5:-$4}" status_output show_output expected
    status_output=$("$COVMAP_BIN" status)
    expected=$(printf '  count_map  main -> target (self-map)  links:%s, %s\n    source: %s\n    target: %s' "$links" "$integrity" "$source" "$target")
    [[ $(printf '%s\n' "$status_output" | grep -A2 '^  count_map ') == "$expected" ]] \
      || { printf 'FAIL: expected %s\n%s\n' "$expected" "$status_output"; exit 1; }
    expected=$(printf 'count_map  main -> target (self-map)  links:%s\n  source: %s\n  target: %s' "$links" "$source" "$shown_target")
    for expansion in bounded all; do
      if [[ "$expansion" == all ]]; then
        show_output=$("$COVMAP_BIN" show count_map --all)
      else
        show_output=$("$COVMAP_BIN" show count_map)
      fi
      [[ $(printf '%s\n' "$show_output" | head -n 3) == "$expected" ]] \
        || { printf 'FAIL: expected %s\n%s\n' "$expected" "$show_output"; exit 1; }
      if printf '%s\n' "$show_output" | grep -qE 'coverage|[0-9]+/[0-9]+'; then
        echo "FAIL: show retained a coverage fraction"
        exit 1
      fi
    done
  }

  # Available, nonempty coverings with no links still display both zeros.
  check_counts 0 "0 broken" "files:1, segments:3, linked:0" "files:1, segments:2, linked:0"
  "$COVMAP_BIN" link count_map @first @hub >/dev/null
  "$COVMAP_BIN" link count_map @second "$HUB" >/dev/null
  # link canonicalizes named endpoints; seed a valid stored hash alias directly
  # to exercise inspection of refs containing both spellings.
  printf '%s\t@hub\n' "$SAME" >> .covmap/connections/count_map
  # Hash/name aliases count once; equal-content named occurrences count separately.
  # Labels (including unknown and ignored) do not select participating segments.
  check_counts 3 "0 broken" "files:1, segments:3, linked:2" "files:1, segments:2, linked:1"
  "$COVMAP_BIN" fsck >/dev/null

  "$COVMAP_BIN" link count_map @third @spare >/dev/null
  "$COVMAP_BIN" name main:@third - >/dev/null
  check_counts 4 "1 broken" "files:1, segments:3, linked:2" "files:1, segments:2, linked:2"
  "$COVMAP_BIN" name main:left.txt:3 third >/dev/null
  "$COVMAP_BIN" name target:@spare - >/dev/null
  check_counts 4 "1 broken" "files:1, segments:3, linked:3" "files:1, segments:2, linked:1"
  "$COVMAP_BIN" name main:@third - >/dev/null
  # One link now has two broken endpoints; integrity still counts both.
  check_counts 4 "2 broken" "files:1, segments:3, linked:2" "files:1, segments:2, linked:1"

  # Empty refs are available coverings; neither side is unknown.
  : > .covmap/coverings/empty
  "$COVMAP_BIN" connect empty empty empty_map >/dev/null
  EMPTY_STATUS=$("$COVMAP_BIN" status)
  printf '%s\n' "$EMPTY_STATUS" | grep -qxF 'covering empty: files:0, segments:0'
  [[ $(printf '%s\n' "$EMPTY_STATUS" | grep -A2 '^  empty_map ') == $'  empty_map  empty -> empty (self-map)  links:0, 0 broken\n    source: files:0, segments:0, linked:0\n    target: files:0, segments:0, linked:0' ]] \
    || { echo "FAIL: empty status counts differ"; exit 1; }
  EMPTY_SHOW=$("$COVMAP_BIN" show empty_map)
  [[ "$EMPTY_SHOW" == $'empty_map  empty -> empty (self-map)  links:0\n  source: files:0, segments:0, linked:0\n  target: files:0, segments:0, linked:0\n  degree max-out 0, max-in 0' ]] \
    || { echo "FAIL: empty show counts differ"; exit 1; }

  # A missing target ref keeps source counts, with caller-specific diagnostics.
  mv .covmap/coverings/target target.saved
  check_counts 4 "1 source-broken, target unchecked" "files:1, segments:3, linked:2" "(covering unavailable)" unchecked
  mv target.saved .covmap/coverings/target
  mv .covmap/coverings/main main.saved
  if "$COVMAP_BIN" status >/dev/null 2>&1 || "$COVMAP_BIN" show count_map >/dev/null 2>&1; then
    echo "FAIL: unavailable source covering no longer fails"
    exit 1
  fi
)

hr "resolved link fields preserve duplicate occurrences on both sides"
(
  mkdir -p "$WORK/occurrence_fields"
  cd "$WORK/occurrence_fields"
  "$COVMAP_BIN" init >/dev/null
  for side in a b; do
    printf 'repeated\nrepeated\n' > "$side.txt"
    printf '/%s.txt\n' "$side" > .covmap/include
    "$COVMAP_BIN" cover "$side" >/dev/null
    "$COVMAP_BIN" split "$side:$side.txt" 2 >/dev/null
    "$COVMAP_BIN" name "$side:$side.txt:1" first >/dev/null
    "$COVMAP_BIN" name "$side:$side.txt:2" second >/dev/null
    "$COVMAP_BIN" label "$side:@first" "first-$side" >/dev/null
    "$COVMAP_BIN" label "$side:@second" "second-$side" >/dev/null
  done
  "$COVMAP_BIN" connect a b map >/dev/null
  "$COVMAP_BIN" link map @first @first -m "first link" >/dev/null
  "$COVMAP_BIN" link map @second @second -m "second link" >/dev/null
  RESOLVED=$("$COVMAP_BIN" ls-links --resolve map)
  [[ "$RESOLVED" == $'first-a\ta.txt:1..1\tfirst-b\tb.txt:1..1\tfirst link\nsecond-a\ta.txt:2..2\tsecond-b\tb.txt:2..2\tsecond link' ]] \
    || { printf 'FAIL: resolved link fields conflate occurrences\n%s\n' "$RESOLVED"; exit 1; }
  RAW=$("$COVMAP_BIN" ls-links map)
  [[ "$RAW" == $'@first\t@first\tfirst link\n@second\t@second\tsecond link' ]] \
    || { echo "FAIL: raw link endpoints or notes changed"; exit 1; }
  "$COVMAP_BIN" fsck >/dev/null

  # Both selectors are invalid, even when the covering matches the connection.
  # Check both argument orders and preserve absent/existing outputs on errors.
  for covering in a b; do
    for order in covering-first connection-first; do
      if [[ "$order" == covering-first ]]; then
        html_args=(--covering "$covering" --connection map)
      else
        html_args=(--connection map --covering "$covering")
      fi
      if ERROR=$("$COVMAP_BIN" html "${html_args[@]}" -o rejected/new.html 2>&1); then
        echo "FAIL: combined HTML selectors succeeded"
        exit 1
      fi
      [[ "$ERROR" == *"--covering and --connection are mutually exclusive"* && ! -e rejected ]] \
        || { printf 'FAIL: combined selectors did not reject before output creation\n%s\n' "$ERROR"; exit 1; }
      printf 'keep this report\n' > keep.html
      if "$COVMAP_BIN" html "${html_args[@]}" -o keep.html >/dev/null 2>&1; then
        echo "FAIL: combined HTML selectors overwrote an export"
        exit 1
      fi
      [[ $(cat keep.html) == "keep this report" ]] \
        || { echo "FAIL: combined HTML selectors changed an existing export"; exit 1; }
    done
  done
  "$COVMAP_BIN" html --connection map -o selected.html >/dev/null
  "$COVMAP_BIN" html -o automatic.html >/dev/null
  cmp -s selected.html automatic.html \
    || { echo "FAIL: single connection was not auto-selected"; exit 1; }
  grep -F "second link" selected.html >/dev/null \
    || { echo "FAIL: connection report omitted link notes"; exit 1; }

  for covering in a b; do
    "$COVMAP_BIN" html --covering "$covering" -o "$covering-standalone.html" >/dev/null
    grep -F "0 connection(s)" "$covering-standalone.html" >/dev/null \
      || { echo "FAIL: standalone report loaded a connection"; exit 1; }
    if grep -F "second link" "$covering-standalone.html" >/dev/null; then
      echo "FAIL: standalone report contains connection notes"
      exit 1
    fi
  done
  "$COVMAP_BIN" connect b a reverse >/dev/null
  if ERROR=$("$COVMAP_BIN" html -o ambiguous.html 2>&1); then
    echo "FAIL: ambiguous multi-connection HTML selection succeeded"
    exit 1
  fi
  [[ "$ERROR" == *"2 connections exist; pass --connection <K>"* && ! -e ambiguous.html ]] \
    || { echo "FAIL: ambiguous HTML selection did not fail before export"; exit 1; }
  "$COVMAP_BIN" html --connection map -o multiple.html >/dev/null
  cmp -s selected.html multiple.html \
    || { echo "FAIL: unrelated connection changed the selected report"; exit 1; }

  # Adding connections, malformed refs, or unavailable targets cannot affect
  # explicit standalone reports. Neither can removing every connection.
  for state in multiple malformed unavailable none; do
    case "$state" in
      malformed) printf 'malformed connection\n' > .covmap/connections/reverse ;;
      unavailable) mv .covmap/coverings/b b.saved ;;
      none) mv b.saved .covmap/coverings/b; rm .covmap/connections/map .covmap/connections/reverse ;;
    esac
    "$COVMAP_BIN" html --covering a -o standalone.html >/dev/null
    cmp -s a-standalone.html standalone.html \
      || { echo "FAIL: $state connections changed standalone output"; exit 1; }
  done
  printf 'a\n' > .covmap/HEAD
  "$COVMAP_BIN" html -o default.html >/dev/null
  cmp -s a-standalone.html default.html \
    || { echo "FAIL: no-connection default did not use HEAD covering"; exit 1; }
  for selector in --covering --connection; do
    if "$COVMAP_BIN" html "$selector" absent -o rejected/new.html >/dev/null 2>&1; then
      echo "FAIL: unknown HTML selection succeeded"
      exit 1
    fi
    [[ ! -e rejected ]] || { echo "FAIL: unknown selection created output directory"; exit 1; }
  done

)

echo
echo "SMOKE TEST OK — artifacts under: $WORK"
if [[ "${KEEP:-0}" == "1" ]]; then
  echo "  spec repo:    $WORK/spec/.covmap/"
  echo "  impl repo:    $WORK/impl_rs/.covmap/"
else
  echo "(temp dir will be removed at exit; re-run with KEEP=1 ./run.sh to preserve it)"
fi
