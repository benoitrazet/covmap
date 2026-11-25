---
name: covmap
description: Use covmap to map and audit content-addressed segments within or across repositories. Trigger when the user asks to cover or map files, audit link coverage, repair drift, or interpret covmap status or fsck output.
---

# covmap

## Purpose and when to use covmap

covmap partitions selected files into content-addressed segments, organizes
them into coverings, and records links between coverings. Use it to connect
specifications with implementations, review coverage, set up mappings, or
repair mappings after edits. Links record correspondence; they do not prove
that an implementation is semantically correct.

### Command index

| Commands | Go to |
| --- | --- |
| `init`, `cover` | [Setup](#locate-the-tool-and-initialize-a-project) |
| `split`, `merge` | [Segment boundaries](#refine-segment-boundaries) |
| `label`, `name`, `annotate` | [Metadata](#labels-names-and-notes) |
| `peer`, `connect`, `link` | [Mappings](#connect-coverings-and-record-links) |
| `ls`, `show`, `grep` | [Inspection](#inspect-content-and-mapping-coverage) |
| `status`, `fsck` | [Integrity](#verify-and-interpret-status) |
| `recut` | [Drift repair](#repair-changed-content-and-boundaries) |
| `iter` | [Review worklists](#review-with-resumable-worklists) |
| `hydrate` | [Content recovery](#recover-and-verify-recorded-content) |
| `migrate` | [Restore mappings](#publish-and-restore-portable-mappings) |
| `rm`, `prune` | [Removal](#remove-covmap-entities) |
| `html` | [HTML reports](#export-html-for-review) |

### CLI help snapshot

Reference snapshot: output of `covmap --help` from covmap 0.5.0.
Run `covmap --help` for your installed version, or
`covmap <command> --help` for additional details. Refresh this snapshot when
CLI help changes.

```text
covmap 0.5.0 — coverings and connections between repositories

PORCELAIN
  init                                     create .covmap/ in the cwd
  cover [<covering>]                       add selected missing files
  rm covering <C> | connection <K> | link <K> <A> <B> | iterator <I> | peer <alias>
      delete exactly one identified entity
  hydrate [<covering>]                     reconstruct missing live objects
  status [<covering>]                      report files, segments, drift, and connection participation/integrity
  show <addr> [--content|--content-plain|--no-content] [--all]
      inspect a segment, covering, region, link, or connection
  ls [-l] [<covering>] [<region> ...] [--label <l>] [--linked|--unlinked]
      list segments, optionally narrowed to regions
  grep [-l] [-c <C>] <pattern>             list segments whose label or content matches
  label <C>:<addr> <label>                 relabel the addressed segment
  name <C>:<h|@name> <name|->              set, rename, or clear (-) a segment name
  annotate <C>:<addr> [-m <msg>]... | -    set, replace, clear (-), or print a segment message
  split <C>:<segment|file> <cut> [<cut> ...]
      atomically insert line[:column] cuts; apply metadata separately
  merge <C>:<addr1> <C>:<addr2> [<label>]  merge two adjacent segments
  recut <C>:<addr> | recut --remap [<C>[:<addr>]] [--threshold <f>]
      refresh one segment or diff-remap a covering onto edited files
  link <K> <A> <B> [-m <msg>]...           add a link to a connection
  connect <C_A> [<peer>:]<C_B> [<K>]       create an empty connection
  peer bind <alias> <path> | ls | rename <old> <new>
      manage checkout-local peer bindings
  prune <K>                                drop links whose endpoints are no longer in their coverings
  iter [<name> <verb> ...]                 manage ordered, resumable worklists
  html [-o <path>] [--covering <C> | --connection <K>]
      render a static HTML browser
  migrate [--recover-covering <legacy>]...
      upgrade .covmap/ format 1/2/3/4 to 5

Run `covmap <command> --help` for one synopsis.

PLUMBING
  hash-segment <file> <a[:col]> <b[:col]> [-w]
  cat-segment <hash>
  ls-segments <covering>
  ls-links <connection>
  rev-parse <addr>
  fsck [--broken-links] [--offline [--hydrate]]
```

## Mental model

- A **segment** is a contiguous range of one file, shown as `file:a..b`.
- A **covering** partitions its selected files completely into segments.
  The default covering is `main`.
- A **name** is a stable segment identity such as `@enqueue`, set with
  `covmap name`. Links using it survive content edits while that name remains.
  Anonymous endpoints use the content hash, which changes when the bytes change.
- A **message** explains a segment: why it exists, what it represents, or why
  it is unmapped. Set it with `covmap annotate -m`. It is covering-local
  metadata and follows the segment according to the split/merge inheritance rules.
- A **connection** relates segments in two coverings. It belongs to the source
  repository and can target another repository through a peer alias.
  Endpoints use segment names or hashes.
- **Hashes identify content only.** Equal bytes have the same hash.
  Location, labels, names, and messages do not change it.
- **Refinement is explicit.** `cover` starts each newly selected file as one
  whole-file `unknown` segment; `split` and `merge` define meaningful boundaries.
  Set metadata separately. Narrowing selection policy does not remove existing
  segments or links.

## Where text lives

Choose by what the text describes:

| Text | About | Purpose | Set with |
| --- | --- | --- | --- |
| **Label** | A segment | Category, such as `unknown`, `reviewed`, or `mapped` | `covmap label` |
| **Name** | A segment | Stable identity, such as `@enqueue` | `covmap name` |
| **Message** | A segment | Why it exists, its provenance, or why it is unmapped | `covmap annotate -m` |
| **Link note** | A correspondence | Why the two segments map to each other | `covmap link … -m` |
| **Task note** | One iterator task | This review pass's verdict | `covmap iter … done/skip -m` |

Labels, names, and messages do not affect the content hash. Remember:
**message** = about the segment; **link note** = about the correspondence;
**task note** = about one pass of work.

For all three kinds of notes, repeat `-m` for paragraphs; supplying text
replaces it, and `-m ""` clears it. Without `-m`, `annotate` reads,
re-linking preserves the note, and iterator resolution clears the verdict.

## Locate the tool and initialize a project

Use the existing covmap binary. In a covmap source checkout, build it with
`cargo build --release` if needed; the result is `target/release/covmap`
relative to that checkout. Resolve that path before working in other
directories. Avoid rebuilding during routine mapping operations.

Commands discover `.covmap/` by walking up from the working directory.
For a new mapping, use this sequence:

1. Identify the repository roots. Run `covmap init` in each uninitialized root;
   two coverings in one repository need only one initialization. If the intended
   root remains unclear, resolve that before initializing.
2. Choose the files for each covering with include/ignore policy, then run
   `covmap cover <C>` and inspect `covmap ls -l <C>`. Read discovery warnings.
3. Split at meaningful boundaries, then label and name the segments to map.
   Check the actual file ranges before choosing cut positions.
4. Bind any external peer, connect the coverings, and link the named segments
   with notes explaining their correspondence.
5. Inspect `covmap status` and `covmap fsck`, resolve drift or broken links,
   then export the requested covering or connection with `covmap html`.

See the [Minimum-viable session](#minimum-viable-session) at the end for the
command flow.

## Segments, coverings, and content identity

A segment is a contiguous file range, displayed as `file:a..b`. Lines and
optional character columns are 1-indexed and inclusive:
`file:5:3..7:9`. An omitted starting column means the start of its line;
an omitted ending column includes the line's newline. The content identity is
the first 16 hexadecimal characters of SHA-256 over the segment bytes.
Equal bytes share a hash, regardless of their location, label, name, or message.

A covering partitions each of its selected files in full. Its ref is
`.covmap/coverings/<C>`; `# covered=<file>` declarations identify the files.
The default covering is `main`, selected by `.covmap/HEAD`. Covering names
must be one path-safe component: no whitespace, `/`, `\`, `:`, NUL, leading
`@` or `#`, or reserved `.`, `..`, or `HEAD`.

Use this layout to locate refs, policy, and local state:

```text
.covmap/
  HEAD, version           default covering and format marker
  .gitignore              Git publication policy
  include, ignore         repository selection policy
  selections/<C>/         covering-specific include/ignore policy
  coverings/<C>           file declarations and segment refs
  connections/<K>         endpoints and link notes
  objects/<hh>/<rest>     recorded content cache
  local/peers             checkout-specific peer paths
  iterators/<I>           frozen review state
```

The publication section explains which state is portable.

## Address segments and coverings

Use a covering-qualified name or position to identify a specific occurrence:

| Address | Meaning |
| --- | --- |
| `<C>:@name` | Named segment in covering C |
| `<C>:file:line[:col]` | Segment containing that position |
| `<C>:hash` | Segment matching the hash in C |
| `<C>` or `HEAD` | A covering or the default covering |
| `hash` | Content found among local live refs and retained cache objects |

Hash prefixes require at least two hexadecimal characters and must be unique
among distinct hashes. Repeated refs to the same full hash count once.
Use a longer prefix or a qualified address on ambiguity; an absent prefix
requires checking the address and live refs. Clean live content remains
addressable even without a cached object.

For `link` and `rm link`, each endpoint resolves in that connection's own
source or target covering. Use `@name`, a hash prefix, or `file:line[:col]`.
An optional `<C>:` prefix must name the covering for that side; it cannot
redirect the endpoint elsewhere. `split` additionally accepts an exact
covered-file selector to insert cuts across several existing segments.

## Select files before covering

Inspect the repository and choose the relevant source files before the first
`cover`. Use positive selection to exclude unrelated documents, generated
files, dependencies, fixtures, and build output.

| Policy file | Effect |
| --- | --- |
| `.covmap/include` | Repository-wide positive default |
| `.covmap/ignore` | Repository-wide exclusion veto |
| `.covmap/selections/<C>/include` | Replaces the global include for C |
| `.covmap/selections/<C>/ignore` | Adds exclusions for C |

With no applicable include, all discoverable files are selected; an existing
empty include selects none. Global and covering-specific ignores are unioned
and veto inclusions. Dot-prefixed path components and symlinks are never
discovered.

Patterns use gitignore-lite syntax. `*.lock` matches basenames at any depth,
`target/` matches a directory and its descendants, `/CODEOWNERS` is rooted,
and `vendor/*.go` matches directly inside a `vendor/` directory. `*` and `?`
do not cross `/`; comments and blank lines are skipped. Pattern order has
no effect, and `!` is literal, not negation.

Run `covmap cover <C>`, read its warnings, then inspect `covmap ls -l <C>`.
Each new selected readable UTF-8 file gets one whole-file `unknown` segment.
Cover is additive and idempotent: it preserves existing refinements and
metadata. Unmatched includes report their policy file and line, counting
matches before ignore vetoes. Warnings about already-covered files outside
policy persist because narrowing selection never removes existing segments
or links. If the unknown list is excessive, inspect the effective include
and ignore files first.

## Refine segment boundaries

Inspect `covmap ls -l <C>` and identify meaningful boundaries. Insert all
known cuts for a file together:

```sh
covmap split main:spec.md 10 25
covmap split main:spec.md:25 27:8
covmap label main:spec.md:10 reviewed
covmap name main:spec.md:10 requirement
```

Use those example positions only when they are interior to the actual file
or selected segment. A cut identifies the first character of the lower
fragment; line-only cuts start at column 1. Omit existing file boundaries
such as line 1 and the position after EOF. Cuts may be unsorted; covmap
validates the whole set before replacing the ref atomically. Every operand
after the selector is a cut: alphabetic labels are rejected and numeric
former labels are interpreted as positions.

New fragments are labelled `unknown`. The first fragment retains the original
name and message; later fragments are anonymous. Apply labels, names, and
messages separately. `covmap merge <C>:<A> <C>:<B> [<label>]` combines adjacent
segments and retains a surviving name, choosing the left name when both are
named. Check affected links when a named boundary is removed.

## Labels, names, and notes

See [Where text lives](#where-text-lives) for the five kinds of text and their
commands.

Labels, names, and segment messages are covering-local metadata outside the
content hash. Relabelling leaves objects and links unchanged. Use a scheme
suited to the task; `unknown`, `ignored`, `reviewed`, and `mapped` are examples,
not a required vocabulary. Names cannot contain spaces or `:`. Name segments
before linking them so content edits can preserve their endpoints; anonymous
hash endpoints change when the bytes change. See the rename section before
changing an existing linked name.

For segment messages, link notes, and task notes, repeat `-m`/`--message`
to supply ordered paragraphs. Supplying messages replaces the full text;
`-m ""` clears it. With no message option, `annotate` reads, re-linking
preserves the existing note, and iterator resolution clears the verdict.
`covmap annotate <C>:<addr> -` also clears a segment message. Segment messages
follow the retained segment through boundary edits according to the
split/merge inheritance rules.

For batch labelling, restrict discovery to the intended covering before
applying metadata. Use each match's starting file position so occurrences
with identical content remain distinct:

```sh
covmap grep -c main Increment | while IFS="$(printf '\t')" read -r hash label location; do
  covmap label "main:${location%..*}" reviewed
done
```

## Connect coverings and record links

A connection is a relation between two coverings, stored at
`.covmap/connections/<K>` in the source repository. Give the coverings
deliberate names and refine their segments before linking.

For an external target, bind a stable alias to its local path, then connect:

```sh
covmap peer bind impl ../implementation
covmap connect spec impl:implementation spec_to_impl
covmap link spec_to_impl @requirement @function -m "How the function realizes the requirement"
```

The target covering must already exist. For a same-repository target, omit the
alias: `covmap connect spec implementation spec_to_impl`. Internally `.` denotes
the same repository. `peer ls` lists bindings and referenced unbound aliases;
`peer rename <old> <new>` manages aliases. Each checkout's paths live in the
ignored `.covmap/local/peers`.

Links use names when the addressed segments are named, otherwise content
hashes. Re-linking an existing pair follows the note replacement rules above.
Describe the actual correspondence, including its limits; participation alone
does not establish coverage quality.

## Inspect content and mapping coverage

Start with `covmap status`, narrow to the region of interest, then inspect
its contents and relationships:

```sh
covmap ls -l <C> <file> <other-file>:40..120
covmap show <C>:<file>:40..120
covmap show <K> <A> <B>
```

`ls` unions file/range regions in covering order without duplicate selections.
`--label` intersects that set; `--linked` or `--unlinked` filters locally
discoverable link participation, including outgoing and same-repository
incoming links. Incoming connections stored elsewhere are not discoverable.
When a file name also names a covering, specify the covering first:
`covmap ls -l HEAD main`.

Focused segment and region views include recorded content and resolved
relationships; ranges include each intersecting segment in full. Inspect a
single link to read both endpoints: region views do not recursively expand
mapped target bodies. `--no-content` shows compact relationships, `--content`
selects numbered text, and `--content-plain` selects raw bytes. Character
fragments mark measured omitted columns with `.`; an unmeasurable trailing
remainder is flagged as `REST-OF-LINE-UNKNOWN`.

Use `covmap show --label <label> <C>` to follow a theme across files. The label
lens and covering/connection summaries are compact by default; add a content
option when needed. `grep [-l] [-c <C>] <pattern>` searches labels and content.

`covmap show <K>` displays link rationales and relation shape; `--all` expands
a suppressed link list. `max-out` and `max-in` report the largest resolved
fan-out and fan-in, with bounded hub lists. Broken links do not contribute.
Repeated locations with the same content hash share a node and appear once
at the first covering-order location. Link notes wrap beneath endpoint pairs.

## Verify and interpret status

Run `covmap status [<C>]` to check scope and drift, then `covmap fsck` to
verify partitions, source hashes, present cache objects, and link endpoints.
A clean cache miss is valid when live bytes match the recorded hash.

Check the exit status and diagnostics of every command. Even on success,
read these outputs before deciding the next operation:

| Command | Read before continuing |
| --- | --- |
| `cover` | Unmatched include patterns, paths outside policy, and the resulting scope |
| `split`, `merge` | Resulting ranges, inherited names, and affected-endpoint warnings |
| `name` when renaming or clearing | Affected connections and any emitted repair block |
| `recut`, `recut --remap` | Refreshed or moved ranges, unresolved segments, and propose-only relocations |
| `hydrate`, `fsck`, `migrate` | Recovery or integrity results; failures and unchecked external targets |
| `connect`, `peer` | Source/target coverings, connection direction, aliases, and binding paths |
| `rm`, `prune` | Dependencies, removals, and stale-report warnings |
| `status`, `ls`, `show`, `grep`, plumbing queries | The requested data; check whether content, endpoints, or peers were unavailable |
| `iter` creation and review verbs | Snapshot scope, current task content, pending/resolved state, and verdicts |

Successful acknowledgements for `init`, `label`, setting a new name, writing
an annotation, `link`, or `html` need not be parsed as data. Still inspect
warnings and failures; use the relevant status or content view to verify the
intended result. The error catalog below maps diagnostic text to remedies.

For example, a `status` excerpt can show drift and a broken link together:

```text
covering main: files:2, segments:7
  drift: 1 file(s) edited, 0 file(s) missing/binary
    edited: spec/widget.md
  details: run `covmap fsck --offline`
connections:
  widget_links  main -> impl:main  links:2, 1 broken
    source: files:2, segments:7, linked:2
    target: files:1, segments:1, linked:1
```

Inspect `spec/widget.md` to choose a boundary or content repair, and use
`covmap fsck --broken-links` to identify the broken pair. These are separate
findings; refreshing the edited file does not necessarily repair that link.

| Output | Interpretation and next step |
| --- | --- |
| `files:N, segments:N` | Distinct covered files and covering cardinality; each file is covered in full |
| Source/target `linked:N` | Concrete segment occurrences participating in links; each occurrence counts once, even if the opposite endpoint is broken or unchecked |
| `drift: clean` | Live source matches recorded content |
| `edited:` | Inspect named files and choose the appropriate drift repair |
| `missing/binary:` | Restore or deliberately revise the covered source |
| `links:N, M broken` | Repair missing endpoints or remove abandoned links |
| `(self-map)` | The target covering is in this repository |
| Unbound peer | Local source remains inspectable; bind the target before linking, pruning, target HTML rendering, or full verification |

The counts in `status` and `show <K>` measure participation, not semantic
completeness. Confirm source and target integrity separately.
`covmap fsck --broken-links` emits one tab-separated connection/source/target
record per broken link. With `--offline`, external targets are unchecked:
an external connection's broken-link row proves only a local source failure,
and stderr reports the unchecked target. Use full `fsck` after binding peers.

## Repair changed content and boundaries

Work through a repair in this order:

1. Inspect `covmap status` and `covmap fsck --broken-links` to identify changed
   files and missing endpoints.
2. Choose and apply the repair below. Read unresolved-boundary diagnostics
   before accepting a partial result.
3. Read the repaired bytes with `covmap show` and confirm the intended boundaries.
4. Named endpoints survive while their names remain present. For anonymous
   hash links, add and verify replacements before removing stale links,
   preserving notes. Use `prune <K>` only for abandoned endpoints. Finish
   with clean drift, zero broken links, and a successful `fsck`.

| Change | Repair |
| --- | --- |
| Bytes changed, boundaries still correct | `covmap recut <C>:<addr>` |
| Lines inserted or removed | `covmap recut --remap <C>` |
| One file needs remapping | `covmap recut --remap <C>:<addr>` |
| Remap cannot place boundaries | Inspect its proposals and reconstruct the affected partition manually |

Plain `recut` updates the hash without moving boundaries; it can capture the
wrong lines after insertions or deletions. Diff-remap reconstructs recorded
files, compares them with disk, and refits line-aligned boundaries through
unchanged regions. It preserves names and reports moved ranges. Each file is
all-or-nothing: unresolved boundaries leave that file untouched. A drifted
file containing character cuts needs manual merge/split repair; undrifted
files are skipped regardless of segment shape.

For moved or rewritten segments, remap may print ranked fingerprint relocation
proposals, for example:

```text
@audit-retention: policy.md:13..15  (98% match)  — add the replacement link, then remove the stale link
```

This proposes lines 13–15 as a candidate for `@audit-retention`; it changes
nothing. The percentage measures similarity, not the probability of a correct
correspondence. Read the candidate content, then reconstruct the segment at its
new location with the needed merge/split/name operations. The printed link
advice applies when an endpoint must be replaced; connections using the same
retained name need no replacement. Verify their resolved content and notes.
`--threshold <f>` controls which proposals appear (default `0.4`).

Partial remap success does not establish that the whole covering or repository
is clean; check the final status of every affected file.

## Repair links after a name change

`covmap name <C>:<addr> <new-name>` changes one covering and does not rewrite
connections. Clearing uses `-`. Renaming or clearing a referenced `@old`
endpoint breaks that exact stored endpoint; read the affected connection/side
diagnostics.

When covmap emits a repair block, run the commands between its delimiters.
The block adds all replacements before removing stale pairs and preserves
link notes, including for fan-out. If no block appears, inspect the endpoints:
the far endpoint may be broken or a replacement pair may already exist.
Clearing has no generic replacement; remove a stale link only when intended.
Inspect source repositories for inbound connections stored elsewhere.

## Review with resumable worklists

An iterator freezes content for a complete, resumable review. Its cursor,
states, and verdicts live in `.covmap/iterators/<I>`. Creation fails without
publishing a partial iterator if the required recorded bytes are unavailable.

| Worklist | Creation and selection |
| --- | --- |
| One task per segment | `covmap iter sweep new <C> --order file`; order may be `file` or `label`, and `--label <label>` filters the snapshot |
| One task per link | `covmap iter sweep new connection <K> --order source`; order may be `source` or `target`, with no label filter |

Covering tasks retain their segment objects. Connection tasks require every
link to resolve and both endpoint objects to be available; they freeze both
bodies and the rationale, copying external target objects into the local store.
Later review works without the live connection or peer.

Review the snapshot in this order:

1. Create the worklist above; after an interruption, inspect
   `covmap iter <I> current` and finish any pending current task first.
2. Run `covmap iter <I> next`, read the retained content and rationale, and
   perform the review.
3. Record its actual result with `covmap iter <I> done -m "verdict"` or
   `skip -m "reason"`. Repeat until `covmap iter <I> finished` succeeds.

`next` refuses to advance past a pending current task and always selects the
first pending task in frozen order, so cursor jumps cannot strand earlier
work. `finished` succeeds only when all tasks are done or skipped.

`current` restores the current task after interruption. `next` and `current`
show retained content by default; `--no-content` suppresses it. `choose`
moves the cursor; `rewind` resets a resolved task to pending. Address segment
tasks with one name/hash and link tasks with both source and target addresses.
`peek` lists pending work, `peek --all` includes resolved tasks, and content
options display frozen bodies. Rows include state and verdict; link tasks
also include the escaped rationale.

Repeated `-m` on `done` or `skip` replaces the task verdict with paragraphs;
omitting it clears the verdict. This is separate from the frozen link note.
Bare `covmap iter` lists worklists and their source types.
`covmap rm iterator <I>` removes local review state without changing its source.
Snapshots remain records of their creation-time content; they do not track
later source edits or establish live freshness. Repair live drift separately.

## Publish and restore portable mappings

`init` writes `.covmap/.gitignore`. Ordinary `git add .covmap` includes
`HEAD`, `version`, covering/connection refs, and global/covering selection
and publication policy. It excludes `local/`, `objects/`, `iterators/`,
top-level HTML reports, and atomic-write temporary files matching the
escaped literal prefix `\#covmap-tmp-*.tmp`. Forced additions override
ignores, and already-tracked local state stays tracked until removed
from the index.

When publishing is part of the task, stage the portable state. If local
state was previously tracked, this removes it from the index while retaining
working files:

```sh
git rm -r --cached --ignore-unmatch \
  .covmap/objects .covmap/iterators .covmap/local
```

In a new checkout, inspect `covmap peer ls`, run
`covmap fsck --offline --hydrate` for local verification and cache recovery,
bind each external alias to its checkout path, then run full `covmap fsck`.
Binding and hydration change local state only; committed connection refs
remain byte-identical.

An explicitly requested `post-checkout` or `post-merge` hook can run
`covmap fsck --offline --hydrate`. covmap does not invoke Git, inspect its
index, or install hooks. Do not install hooks merely to use the skill.
For a supported legacy format, use
`covmap migrate [--recover-covering <legacy>]...`; recovery identifies an
unreferenced unsafe legacy ref and covmap derives its replacement name.

## Recover and verify recorded content

An absent cached object is recoverable when the live range still hashes to
its covering ref. `covmap fsck --offline` verifies without filling the cache;
`covmap hydrate <C>` fills one covering, and bare `hydrate` fills all.
`fsck --offline --hydrate` combines local verification and hydration.
Hydration preserves refs and rejects drifted bytes.

`status`, `show`, and `ls` opportunistically warm missing live objects;
`grep`, `cat-segment`, and `html` use the same checked source fallback.
Warming is best-effort, so an unwritable cache does not by itself prevent
inspection. `fsck` remains read-only unless `--hydrate` is supplied.

If recorded bytes are unavailable, restore a source revision matching the
recorded hash, hydrate, then return to the edit and retry. This also applies
when split, merge, or iterator creation needs missing historical bytes.
For source drift during hydration, restore matching bytes or use drift repair;
never write new bytes under the old hash.

A present object whose bytes do not match its filename is corruption.
Remove that identified cache file and hydrate from matching source;
hydration never overwrites corrupt objects. A valid cache does not make
a missing or unreadable live source healthy: restore the source or
deliberately revise the covering, then verify again.

## Remove covmap entities

Use typed commands instead of editing covering or connection refs by hand:
`covmap rm covering <C>`, `rm connection <K>`, `rm link <K> <A> <B>`,
`rm iterator <I>`, or `rm peer <alias>`. Inspect their diagnostics.
`prune <K>` drops links whose endpoints have disappeared.

Covering removal refuses local connection dependencies and prints cleanup
commands; malformed connection state also blocks removal. Inspect those
dependencies and remove only connections intended for deletion, then retry.
There is no cascade or force mode. Frozen iterators warn but remain usable.
Inbound connections stored elsewhere require inspecting their source repos.

Removing a covering deletes only its ref. Its objects, selection policy,
`HEAD`, iterators, peer bindings, other refs, and existing reports remain.
If `HEAD` still names it, `cover` can recreate that default under the retained
policy. Removing a connection likewise deletes only its ref; removing an
iterator leaves the live source unchanged.

## Export HTML for review

Run `covmap html --connection <K> -o <path>` from the connection's source
repository. The connection selects its source and target coverings independently
of `HEAD`. List, Source, Target, and Compare views support human review;
source displays include original line numbers.

Run `covmap html --covering <C> -o <path>` to render that covering alone,
regardless of existing connections. The two selectors are mutually exclusive.
With neither selector: no connections uses the default covering, one is
auto-selected, and several require an explicit selector. Generate a separate
report for each covering or mapping the user needs to review.

## Script covmap efficiently

Prefer plumbing output to parsing porcelain displays. Run each command only
when its output or effect is needed; batching file cuts avoids repeated ref
updates.

| Command | Output or effect |
| --- | --- |
| `ls-segments [-l] <C>` | Hash per line; `-l` adds file, start, end, label, name, message as TAB fields |
| `ls-links [--resolve] <K>` | Endpoint pair and optional note; resolved mode gives labels, locations, and note |
| `rev-parse <addr>` | Full 16-character hash |
| `cat-segment <hash>` | Raw segment bytes |
| `hash-segment <file> <a[:col]> <b[:col]> [-w]` | Hash a candidate range; `-w` also caches it |
| `fsck --broken-links` | TAB-separated connection and endpoint pair per broken link |

Link-list note fields escape backslash, TAB, CR, and LF as `\\`, `\t`,
`\r`, and `\n`, keeping each link on one physical line. Long segment records
include empty fields for missing names or messages. Short unique hash prefixes
can keep commands readable; prefer names or positions when occurrence identity
matters.

## Triage errors by diagnostic text

Match the diagnostic's stable text below; quoted names, locations, and counts
vary with the command. After correcting the cause, retry the operation and
verify the affected covering or connection.

| Diagnostic fragment | Meaning and remedy |
| --- | --- |
| `no .covmap directory found` | Check the intended repository root; initialize it only if it is a new covmap project. |
| `no segment matches '<prefix>'` | No live ref or retained object matches. Verify the address and covering; do not invent an endpoint. |
| `ambiguous: N segments match '<prefix>'` | Use a longer unique prefix, a covering-qualified name, or a file position. |
| `segment <hash> resolved but recorded bytes are unavailable` | The ref exists but neither cache nor matching source supplies its bytes. Restore matching source, hydrate, and retry. |
| `recorded bytes unavailable for <loc>` | Split, merge, or iterator creation needs missing historical content. Restore its source revision and hydrate before returning to the edit. |
| `source drift:` during hydration | Live bytes do not reproduce the recorded hash. Restore matching bytes or repair the covering; never cache edited bytes under an old hash. |
| `cache corruption at` | The identified object's contents do not match its filename. Remove that cache file and hydrate from matching source; hydration will not overwrite corruption. |
| `cannot read source '<file>'` | Restore readable source or deliberately revise the covering. A valid cache does not make missing live source healthy. |
| `peer '<alias>' is not bound` | Bind the correct checkout path before operations that require the external target; offline inspection leaves that side unchecked. |
| `cannot remove covering '<C>'; dependent local connections exist` | Inspect the listed dependencies and remove only connections intended for deletion before retrying. Iterator warnings alone do not block removal. |
| `split cut=<n> out of range` or `split cut '<n>' is outside covered file` | Inspect the selected range with `ls -l`; choose an interior line or `line:column` position. |
| `split cut '<n>' is a file boundary` | Omit line 1 and the position immediately after the file; these boundaries already exist. |
| `split cut '<text>' is not line[:column]` | Supply only positions after the selector. Apply metadata separately; a numeric former label is parsed as a cut. |
| `diff-remap handles line-aligned segments only` | A drifted file has character cuts. Inspect and repair its partition manually; repeated remap attempts will leave it unresolved. |
| `unresolved` during remap | The affected file was left untouched. Inspect any relocation proposals and reconstruct the boundaries before checking status again. |

## Minimum-viable session

For a repository containing `spec.md` and `src/lib.rs`:

This assumes an include/ignore policy appropriate to the repository and
at least 25 lines in `spec.md`. Choose the policy before `cover` and adapt
the example cuts to meaningful boundaries.

```
$ covmap init
$ covmap cover
$ covmap status
$ covmap ls -l
$ covmap split main:spec.md 10 25
$ covmap label main:spec.md:1 Intro
$ covmap label main:spec.md:10 Body
$ covmap name main:spec.md:1 intro
$ covmap name main:src/lib.rs:1 implementation
$ covmap connect main main spec_to_impl
$ covmap link spec_to_impl @intro @implementation -m "fn foo"
$ covmap fsck
```

After any spec edit, run `covmap status`. Use `recut` when boundaries remain
correct or `recut --remap` when lines moved; manually merge/split unresolved
regions. Links using retained names need no replacement. For broken hash
links, add and verify replacements before removing stale pairs. Finish with
clean status and a successful `covmap fsck`.
