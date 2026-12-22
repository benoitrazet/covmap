# covmap

**A tool to add a layer of understanding over software systems —
coverings of annotated segments, and mappings between them, kept
explicit, persistent, and traceable.**

covmap is a small CLI that lays this layer beside a repository — in
`.covmap/`, never touching the files themselves — by partitioning each
side into **coverings** of content-addressed **segments** and recording
**connections** (the mappings) between them, in one repository or across
two. Typical use: a Markdown spec and the code that implements it,
requirements and the formal model that justifies them, a paper and its
mechanized proof, or a duplication audit within one tree. The layer is
meant to be read, audited, and navigated by a person or an agent alike —
tracking both sides as they evolve, so the correspondence stays
trustworthy rather than going quietly stale.

Coverings and connections live on disk under `.covmap/`, organized
like `git`: there is an object store, refs, and a `HEAD`.

## Why

You have a spec and an implementation, and over time they drift. Code
review tells you *what changed*; covmap tells you *which spec
requirements are still claimed-realized by some piece of code, and
which links broke when something moved*.

Unlike code-search tools (`cscope`, `ctags`, Sourcegraph), covmap
isn't about jumping to definitions — it's about recording an
explicit, durable mapping between two sets of text segments and
detecting when either side has changed underneath the mapping.

## Status

**Experimental.** The CLI surface and on-disk format are
stable enough to use day-to-day but may change before 1.0. Cooperative
single-writer assumed; concurrent writers from multiple processes are
not supported.

The on-disk format is **version 5**. `covmap migrate` upgrades formats 1
through 4 through resumable stages. Format 5 stores link and iterator task
notes as adjacent length-prefixed stanzas, allowing Git-reviewable multiline
text without ambiguous record lines. During the final rewrite, the
transitional version `migrating-4-to-5` gates ordinary commands; rerunning
`covmap migrate` resumes from the complete staged snapshot. Do not run another
covmap writer concurrently with migration.

## Install

Requires a Rust toolchain (1.70+).

```sh
git clone <this repo>
cd covmap
cargo build --release
# binary at: target/release/covmap
```

There are no runtime dependencies beyond `sha2`.

## Mental model

- A **segment** is a contiguous range of a file plus a label and its
  content. The range is given by a start and end position
  `file:a[:col]..b[:col]`, where each `col` is an optional 1-indexed
  inclusive character column (omitted = line boundary). Its identity is
  the first 16 hex chars of `sha256(content)` — content only; the label is
  covering-local metadata and not part of the hash.
- `.covmap/objects/` is the local content cache. A missing live object is
  reconstructible when the checked-out range still hashes to its covering
  ref; `hydrate` restores it atomically and rejects drifted source. Logical
  hash lookup also searches live covering refs, so clearing the cache does not
  make a clean live segment unaddressable.
- A **covering** of a repository is a partition of (some files of)
  the repository into segments. Refs live at
  `.covmap/coverings/<name>`. The default covering is `main`.
  Removing a covering deletes its ref after rejecting local connection
  dependencies; iterators warn but remain usable, while objects and
  input-selection policy remain available for sharing or recreation.
- A **segment name** is an optional stable identity for a segment, set
  with `covmap name` and shown as `@name`. A connection that references a
  segment by `@name` survives edits to the segment's content, because the
  link identity is the name rather than the hash. Anonymous segments are
  referenced by segment hash (which changes on every edit).
- A **segment message** is optional free-form text *about a segment* — why
  it was cut, what it is, why it is (not) mapped — set with `covmap annotate
  … -m`. Like a name it is covering-local and not part of the hash, so
  editing it never causes drift.
- A **link note** is optional arbitrary multiline rationale about one mapping
  pair. A **task note** is the verdict recorded for one iterator task.
  `annotate`, `link`, `iter done`, and `iter skip` all accept repeatable
  `-m`/`--message` values, joined as blank-line-separated paragraphs.
- A **connection** is a relation between segments of one covering
  and segments of another, possibly in a different repository. Refs
  live at `.covmap/connections/<name>` in the *source* repo. Each
  endpoint is a segment name (`@name`) or a segment hash. `connect`
  creates the ref; removing the connection deletes only that ref, leaving
  coverings, objects, and generated reports untouched. External refs store a
  stable peer alias; `.covmap/local/peers` binds that alias to a checkout path
  locally. The reserved alias `.` denotes the current repository.
- A **label** is a per-segment status string (`unknown`, `reviewed`,
  `mapped`, …) set with `covmap label`. Like a name and a message it is
  covering-local and not part of the hash, so relabelling never changes a
  segment's identity or breaks a link.
- Sharing is automatic: any two coverings producing a segment with
  the same content end up referencing the same object.
- An **iterator** freezes a covering or connection into an ordered, stateful
  worklist. A covering iterator has one task per selected segment. A connection
  iterator has one task per link, including both endpoint snapshots and the
  frozen link rationale. It is a resumable, on-disk work plan that never
  mutates its source. Creation retains every task object locally. `next` and
  `current` include frozen content by default; a link task shows both sides.
  `--no-content` selects compact metadata.

There are no built-in segmentation rules. `covmap cover` walks the
repo and emits a single whole-file segment labelled `unknown` for
every selected readable UTF-8 file it has not yet covered. Selection may be
global or covering-specific. You refine the covering with `covmap split`,
`covmap merge`, and `covmap recut`.
`split` inserts one or more cut positions atomically; labels, names,
and messages are applied afterward as separate metadata operations.

For the formal model, see [`theory/main.tex`](theory/main.tex).

## Worked example

Map a Markdown spec to its Rust implementation:

```sh
# 1. Cover the spec side.
cd spec/
covmap init
covmap cover                          # one whole-file `unknown` segment per file
covmap status
# covering main: files:1, segments:1
#   drift: clean

# 2. Refine: atomically split spec.md into Intro (lines 1-9) and Body
#    (lines 10+), then apply metadata explicitly. Every new fragment
#    starts as unknown.
covmap split main:spec.md 10
# split 2f69d21281b3c270 spec.md:1..42 ->
#   3daa6fe23aac4c3d  unknown  spec.md:1..9
#   be498b0b3d8e19b2  unknown  spec.md:10..42
covmap label main:spec.md:1 Intro
covmap label main:spec.md:10 Body
# A cut can also fall mid-line: `covmap split main:<h> 10:5` begins the
# following fragment at character 5 of line 10 (1-indexed, inclusive).
covmap name main:spec.md:10 body       # a stable @name handle for the Body

# 3. Cover the implementation side.
cd ../impl/
covmap init
covmap cover

# 4. Open a connection from spec → impl and link the Body segment by name.
cd ../spec/
covmap peer bind impl ../impl
covmap connect main impl:main spec_to_impl
covmap link spec_to_impl @body <impl_hash> -m "fn body"

# 5. Edit spec.md's Body. Status reports drift, but the link is intact —
#    it references @body, not the (now-changed) content hash.
covmap status
# covering main: files:1, segments:2
#   drift: 1 file(s) edited, 0 file(s) missing/binary
#     edited: spec.md
# connections:
#   spec_to_impl  main -> impl:main  links:1, 0 broken
#     source: files:1, segments:2, linked:1
#     target: files:1, segments:1, linked:1

# 6. Refresh the changed segment in place. Because the link is by @name,
#    it follows the new content automatically — no relinking needed.
covmap recut main:@body               # recompute hash from disk bytes
covmap fsck                           # fsck: ok
```

Covering summaries in `status` use `files:N, segments:N`: distinct covered
files and covering cardinality. Every included file is covered in full;
the file count measures scope and is unchanged by splitting or merging segments.
Connection summaries in `status` and `show <K>` use `files:N, segments:N, linked:N`
on separate rows for each side, adding concrete segment occurrences
participating in links. Each occurrence counts once when that side's endpoint
resolves, even if the other endpoint is broken or unchecked. These counts
report participation without claiming completeness; link integrity is
reported separately.

## Commands

Run `covmap help` for the full reference. Top-level porcelain:

| Command | Purpose |
| --- | --- |
| `init` | Create `.covmap/` in the cwd. |
| `cover [<C>]` | Add one whole-file `unknown` segment per selected uncovered file; warn about unmatched includes and existing files outside current policy. |
| `rm covering <C>` / `connection <K>` / `link <K> <A> <B>` / `iterator <I>` / `peer <alias>` | Remove exactly one typed entity. Existing dependency, retention, endpoint-resolution, and stale-report behavior is preserved. |
| `hydrate [<C>]` | Reconstruct missing live cache objects from source that matches the covering hash. |
| `status [<C>]` | Covered files, cardinality, drift, link integrity, and per-connection source/target `files:N, segments:N, linked:N` counts. |
| `ls [-l] [<C>] [<region> ...] [--label <l>] [--linked\|--unlinked]` | List segments, optionally narrowed to the union of several file/range regions and intersected with a label or link status. |
| `show <addr> [--content\|--content-plain\|--no-content] [--all]` | Print a segment, covering, connection, region (`<C>:<file>[:a..b]`), or link — with links resolved to `label loc`. Focused segment/link and file/range views include numbered content by default; links show both endpoints, while regions show selected source content only. `--no-content` selects compact metadata/relationships and `--content-plain` selects raw bytes. Label lenses and covering/connection summaries remain compact. Partial-line numbered views mark measured omitted columns with `.`; if drift or missing source prevents measuring the remainder, a separate `REST-OF-LINE-UNKNOWN` diagnostic follows the recorded line. `--all` is connection-summary only. |
| `grep [-l] [-c <C>] <pat>` | Segments whose label or content matches. |
| `label <C>:<addr> <label>` | Relabel the addressed segment occurrence (ref-local; hash unchanged). |
| `name <C>:<h\|@name> <name\|->` | Set, rename, or clear a segment's name. A rename lists exact local `@old` endpoints and emits a safe replacement-first repair when possible; it never rewrites connections implicitly. |
| `annotate <C>:<addr> [-m <msg>]...` | Set/replace/clear a segment's free-form message (ref-local; not hashed). |
| `split <C>:<segment\|file> <cut> [<cut> ...]` | Atomically insert one or more line or character cuts. New fragments are `unknown`; apply metadata separately. |
| `merge <C>:<addr1> <C>:<addr2> [<label>]` | Merge two addressed adjacent segments. |
| `recut <C>:<addr>` | Refresh the addressed segment's hash from current disk bytes. |
| `recut --remap [<C>[:<addr>]] [--threshold <f>]` | Diff-remap: re-fit segments onto an edited file. For a moved/rewritten segment it can't place, prints a propose-only fingerprint relocation guess. |
| `peer bind <alias> <path>` / `peer ls` / `peer rename <old> <new>` | Manage checkout-local paths for stable connection peer aliases. |
| `connect <C_A> [<peer>:]<C_B> [<K>]` | Create an empty connection; omit `<peer>:` for another covering in the same repository. |
| `link <K> <A> <B> [-m <msg>]...` | Add a link with an optional multiline note; repeated values form paragraphs. Each endpoint accepts `@name`, a hash prefix, or `file:line[:col]`. A bare re-link preserves its note, while `-m ""` clears it. |
| `prune <K>` | Drop links whose endpoints have left their coverings. |
| `iter [<name> <verb> ...]` | Freeze a covering (`new <C>`) or connection (`new connection <K>`) into an ordered, resumable worklist. Connection tasks include both endpoints and their rationale. `done`/`skip` record task verdicts. Bare `iter` lists all. |
| `html [-o <path>] [--covering <C> \| --connection <K>]` | Render a standalone covering or one connection with its source and target coverings. The selectors are mutually exclusive; using both fails before creating or replacing the report. With neither selector: no connections uses the default covering, one is auto-selected, and several require an explicit selector. |
| `migrate [--recover-covering <legacy>]...` | Upgrade `.covmap/` formats 1 through 4 to format 5; optionally identify an unreferenced traversal-created legacy ref. |

Plumbing commands (line-oriented, stable for scripts):
`hash-segment`, `cat-segment`, `ls-segments`, `ls-links`, `rev-parse`,
`fsck [--broken-links] [--offline [--hydrate]]`.

Several regions can be reviewed in one covering-ordered listing:

```sh
covmap ls -l main src/api.rs src/worker.rs:40..120
```

If a region filename also names a covering, make the covering explicit; for
example, `covmap ls -l HEAD main` selects the file `main` in `HEAD`.

The regions form a union; `--label`, `--linked`, and `--unlinked` further
filter that selection. Link status includes outgoing links and same-repository
incoming links whose connection refs are stored locally; inbound connections
stored in another repository remain undiscoverable. `show <connection>` reports resolved maximum in/out
degree and bounded fan-in/fan-out hubs. Hash and `@name` endpoints resolving
to the same content hash count as one node; repeated covering locations with
that hash produce one hub row at the first covering-order location. Broken
links do not contribute.

`show <C>:<file>[:a..b]` presents the selected file slice as ordered segments
with their resolved relationships and recorded content. A line range renders
each intersecting segment in full. Use `--no-content` for relationships only;
mapped target content is available through focused `show <K> <A> <B>`, not
recursively expanded by a region view.

Long and multiline link notes are wrapped beneath their resolved endpoint
pair with explicit paragraph breaks preserved. In `ls-links` and
`ls-links --resolve`, note fields escape `\`, TAB, CR, and LF as `\\`, `\t`,
`\r`, and `\n`, so each link remains one physical TAB-delimited record.

### Live object cache

Covering refs record each source range and its content hash. If a live object
is missing, verification reads that range and accepts the cache miss only when
the bytes reproduce the recorded hash:

```sh
covmap fsck --offline            # verify without filling the cache
covmap hydrate main              # fill one covering
covmap fsck --offline --hydrate  # verify and fill every local covering
```

Hydration never changes refs. A present object whose content does not hash to
its filename is corruption. Neither `hydrate` nor
`fsck --offline --hydrate` overwrites a corrupt object; remove that cache file,
then hydrate it again from matching source. A valid cached object does not make
an unavailable covered source healthy: source remains part of the live
covering, so `fsck` fails until it is restored or the covering is changed. A
missing object plus drifted source is unrecoverable from the current checkout,
so covmap refuses to substitute those edited bytes. `split` and `merge` use the
same checked reconstruction rule when their recorded inputs are absent.

Normal inspection also reconstructs checked live bytes. `status`, `show`, and
`ls` opportunistically warm missing selected objects; `grep`, `cat-segment`,
and HTML generation use the same source-backed read path. Cache publication is
best-effort, so inspection still succeeds with a read-only cache, but drift,
unavailable source, and corrupt objects are reported. `fsck` does not populate
the cache unless `--hydrate` is present.

`fsck --broken-links --offline` keeps the existing three-column broken-link
schema. For an external connection, such a row asserts only that the local
source endpoint is broken; stderr reports that the target endpoint was not
checked.

### Split grammar migration

`split` no longer accepts optional top/bottom labels. Every operand after the
selector is a `line[:column]` cut, and one file-addressed command may insert
several cuts atomically:

```sh
covmap split main:spec.md 10 24 41
covmap label main:spec.md:10 reviewed
```

An alphabetic former label now fails with a hint to use `label`, `name`, or
`annotate`. A position-shaped former label such as `42` is indistinguishable
from a cut and is therefore treated as one. This is a command-grammar change
only: it does not alter the covering-ref schemas.

`covmap html` renders the whole map as a static, self-contained page:

![covmap's HTML report in Compare mode — side A on the left and side B on
the right, linked segments highlighted, with a hovered segment showing its
annotation and its resolved links to the other side](docs/screenshot.png)

*The Compare view puts the two sides of a connection side by side — side A
(source) on the left, side B (target) on the right. Each side's file list
shows how many of its segments are linked; linked segments are highlighted
in the panels; and hovering a segment reveals its annotation and the
segments it maps to on the other side. (List, Source, and Target views
offer other ways in.) Source, Target, and Compare show the original line
number beside every file line.*

## Address forms

- `<hash>` — full or short hex prefix (≥2 chars). Resolved over distinct
  hashes in all local covering refs plus retained cache-only objects; repeated
  references to one full hash count once.
- `<C>:<h>` — segment hash `<h>` inside covering `<C>`.
- `<C>:@<name>` — the segment named `<name>` in covering `<C>`.
- `<C>:<file>:<line>[:<col>]` — the segment of `<file>` covering that
  position (unique by the partition invariant); a stable, hash-free
  handle. Every command taking a segment address accepts all three forms.
- `HEAD` resolves to the covering named in `.covmap/HEAD`.

## Selecting covering inputs

`cover` applies tracked gitignore-lite policy to otherwise-discoverable
regular files. Dot-prefixed path components and symbolic links are never
discoverable.

- `.covmap/include` is the optional repository-wide positive default.
- `.covmap/ignore` is the repository-wide exclusion veto.
- `.covmap/selections/<C>/include`, when present, replaces the global include
  for covering `C`.
- `.covmap/selections/<C>/ignore` adds covering-specific exclusions.

If neither applicable include file exists, all discoverable files are
included. A present empty include selects none. Ignore files always veto an
included path. Policy affects only future additions: narrowing it never
removes or rewrites an existing segment, and `cover` warns about covered paths
that current policy no longer admits.

`covmap rm covering <C>` refuses local connection dependencies with exact
`rm connection` cleanup commands; malformed connection state also blocks
because it may hide one. Iterators only warn and remain usable. Success
deletes only `.covmap/coverings/<C>`; objects, selection policy, `HEAD`,
iterators, other refs, and reports remain. There is no cascade or force mode,
and inbound connections stored elsewhere cannot be discovered locally.

Supported pattern syntax:

- `*.go` — matches any `.go` file by name.
- `schema/` — matches the directory `schema/` and everything under it.
- `/CODEOWNERS` — anchored to the repo root.
- `#` lines and blank lines are ignored.

Directory patterns apply to descendants. Pattern order and `!` negation have
no special meaning. Each active include pattern that matches no discoverable
file produces a source-line warning; matches are counted before ignore vetoes.

Selection policy is distinct from `.covmap/.gitignore`, which controls the
default Git publication boundary. `covmap init` creates:

```gitignore
# Local and reconstructible covmap state.
# Commit selection policy, coverings, connections, and covmap metadata.
/local/
/objects/
/iterators/
/*.html
\#covmap-tmp-*.tmp
```

Ordinary `git add .covmap` therefore stages portable refs and configuration,
not caches, checkout-specific peer paths, iterator state, reports, or
covmap atomic-write temporary files. The escaped `#` is a literal basename
prefix, so valid project refs such as `coverings/release.tmp` remain tracked.
This is a default policy, not an enforcement fence:
`git add -f` can override it and ignore rules do not untrack files already in
the index.

### Publish and restore a mapping

```sh
# Author checkout
covmap peer bind impl ../impl
covmap connect main impl:main spec_to_impl
git add .covmap
git commit

# A clone in a different directory layout
covmap peer ls                         # impl is unbound
covmap fsck --offline --hydrate       # local refs/source only
covmap peer bind impl ../deps/implementation
covmap fsck                           # full relation verification
```

Binding or hydrating changes only ignored local state; neither operation
rewrites the committed connection. When a peer is unbound, `status`, `show`,
and resolved listings preserve source-side information and mark the target
unchecked. Linking, pruning, HTML target rendering, and full `fsck` require a
valid binding.

If local state was tracked before this policy existed, remove it from the
index without deleting the working files:

```sh
git rm -r --cached --ignore-unmatch \
  .covmap/objects .covmap/iterators .covmap/local
```

Teams may opt into cache warming after Git updates with the same body in
`.git/hooks/post-checkout` and `.git/hooks/post-merge`:

```sh
#!/bin/sh
covmap fsck --offline --hydrate
```

covmap does not install hooks or write `.git/`.

## Layout on disk

```
<repo>/.covmap/
  .gitignore           # tracked default publication policy
  version              # on-disk format compatibility marker
  HEAD                 # default covering name (one line)
  include              # optional repository positive default
  ignore               # optional repository exclusions
  selections/<C>/      # optional include/ignore policy for covering C
  objects/<hh>/<rest>  # local cache: raw <content> (hash = sha256(content))
  coverings/<name>     # covered files + one segment hash per line
  connections/<name>   # portable peer/covering metadata + links/note stanzas
  local/peers          # ignored checkout-local peer bindings
  iterators/<name>     # a covering or connection frozen into a local worklist
```

Every command checks `.covmap/version` and refuses to operate on a
repo created by an incompatible covmap version. The format version
is bumped on changes to the segment hash, object encoding, or ref
formats; patch releases never bump it. To upgrade a repo across a bump,
run `covmap migrate`. Formats 1 and 2 first pass through the content-hash and
portable-peer migrations; format 4 validates and publishes tracked selection
policy. Format 5 rewrites non-empty inline link/task notes as adjacent
`# note <line-count>` stanzas. It stages a complete snapshot, publishes
`migrating-4-to-5` before any live ref replacement, and publishes version 5
last. Before ordinary migration work, unsafe legacy
covering names are rewritten consistently across refs, `HEAD`, connections,
iterators, and selection directories using a deterministic full SHA-256
escape.

## Repository layout

```
covmap/
  Cargo.toml
  LICENSE
  README.md
  DEVELOPER.md         # how to evolve covmap (seven-artifact consistency contract)
  VERSION.md           # version-request process and status convention
  SKILL.md             # agent-facing workflow guide
  GLOSSARY.md          # cross-cutting vocabulary index
  version/             # consolidated request lists by release
  src/                 # Rust implementation (incl. unit tests)
  theory/main.tex      # mathematical foundation
  tutorial/            # guided end-to-end tour (run_tutorial.sh is an integration test)
  smoke_test/          # end-to-end shell test
  skill_playground/    # self-contained agent evaluation tasks
```

## Verifying a build

```sh
./smoke_test/run.sh
```

Goes through init → cover → split → merge → connect → link → multi-region and
degree review → fsck → label → drift → prune → rename repair → typed removal on
a small fixture in a temporary directory.

## For agents

[`SKILL.md`](SKILL.md) is a workflow guide written for AI coding
agents (Claude Code's skill mechanism reads its frontmatter, but the
content is plain Markdown). The
[`skill_playground/`](skill_playground/README.md) directory has
14 baseline tasks and three optional challenges comparing an Inspect AI
agent with CLI help alone, with the tutorial, and with the skill.
Try `uv run skill_playground/run.py --check --compare T1`
with Docker and a local mock agent. The playground guide covers live
multi-model comparisons and [benchmark results](skill_playground/RESULTS.md).

## Contributing / evolving covmap

covmap evolves through seven artifacts that must be kept consistent with
each other — theory, requirements, implementation + tests, skill, and
tutorial, plus the cross-cutting glossary and version request record. Any
change to one must be reconciled across the rest.
[`DEVELOPER.md`](DEVELOPER.md) is the contract: propagation rules by
change type, the gates to run, and the definition of done. Agents should
also read [`AGENT.md`](AGENT.md).

## License

[Apache-2.0](LICENSE).
