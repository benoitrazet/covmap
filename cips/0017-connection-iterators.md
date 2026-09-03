# Connection iterators

Stage: **Landed**

## Idea

Let an iterator freeze either a covering or a connection.

A covering iterator keeps one task per segment. A connection iterator keeps
one task per link. Each link task contains both endpoint snapshots, the link
rationale, its task state, and its task note.

The existing cursor and complete-enumeration rules apply to both kinds.

## Motivation

Reviewing a connection currently requires a covering iterator plus separate
`show` calls. The iterator follows source segments, not links. Fan-out links
therefore share one task, and the target and rationale are not part of the
resume state.

A connection iterator makes one mapping claim the unit of work. `next` and
`current` show the two sides and why they are linked.

## Model

An iterator has one frozen source:

- a covering, producing **segment tasks**; or
- a connection, producing **link tasks**.

A link task freezes:

- the stored source and target endpoint identities;
- each resolved segment's hash, file, range, label, and name;
- the connection's source covering, target peer, and target covering;
- the link note as immutable **rationale**; and
- the mutable task state and task note.

The rationale explains the mapping. The task note records the review verdict.
Changing either note after `new` does not change the other.

The implementation uses tagged unions, not a second iterator engine.
`IterSource` distinguishes covering and connection origins. `TaskBody`
distinguishes segment and link snapshots. Each source carries only its valid
order.

State, task notes, the cursor, and enumeration stay common. Creation,
rendering, and task addressing dispatch on the source kind. Listing and
`fsck` recognize both kinds.

Connection tasks default to source order. Its key is `(source.file,
source.sort_key(), target.file, target.sort_key(), stored source endpoint,
stored target endpoint)`. Target order swaps the source and target position
keys. The stored pair is the final tie-breaker. Equal snapshots therefore
serialize identically.

## Commands

The existing covering form remains unchanged:

```text
covmap iter <I> new <C> [--order file|label] [--label <l>]
```

Add:

```text
covmap iter <I> new connection <K> [--order source|target]
```

`source` is the default. Connection iterators do not accept `--label`.

All state verbs remain shared:

```text
covmap iter <I> next [--content|--content-plain|--no-content]
covmap iter <I> current [--content|--content-plain|--no-content]
covmap iter <I> done [-m <msg>]...
covmap iter <I> skip [-m <msg>]...
covmap iter <I> peek [--all] [--content|--content-plain|--no-content]
covmap iter <I> status
covmap iter <I> finished
```

Addressed verbs depend on the task kind:

```text
covmap iter <I> choose <segment>
covmap iter <I> rewind [<segment>]

covmap iter <I> choose <source> <target>
covmap iter <I> rewind [<source> <target>]
```

Link-task addressing always uses a pair. The first argument matches the
frozen source snapshot. The second matches the frozen target snapshot.
`@name` matches exactly. A hash prefix must contain at least two characters.
The original stored endpoint spellings are provenance, not addresses.

No single-endpoint form is accepted. One endpoint is ambiguous by role and by
fan-in or fan-out. Zero matches report `no task`; several matches report:

```text
ambiguous: <N> link tasks match '<source>' -> '<target>' in iterator '<I>'
```

Bare `covmap iter` identifies each iterator as `covering <C>` or
`connection <K>`. Iterator removal uses a neutral success message because not
every iterator has a covering source.

## Creation

`new connection` reads the complete connection and both coverings. Every
stored link must resolve on both sides. An unavailable peer, missing covering,
broken endpoint, unavailable recorded object, or corrupt object aborts
creation.

`show` is a tolerant diagnostic. It may show broken or unchecked links.
`iter new connection` creates a durable two-sided plan and is stricter. It
refuses partial tasks. This CIP adds no `--allow-broken` mode.

Before publishing the iterator ref, covmap retains every endpoint object in
the local repository. Source entries use the existing
`ensure_recorded_entries` path. Each target entry is read from its peer's
recorded state, then written into the local object store. Segment hashes are
content-only, so no new object type is needed.

Creation includes every link or creates no iterator ref. It may leave valid
append-only cache objects written during the attempt.

An empty connection produces an empty, already-finished iterator and prints a
warning.

## Presentation

`next` and `current` show a complete frozen link:

```text
link @req1 -> @covering_partition
  source  mapped  REQUIREMENTS.md:17..20
  target  mapped  theory/main.tex:142..163
  rationale
    The requirement states the user-facing form of this model rule.
--- content source main:@req1 ---
17 | ...
--- content target theory:@covering_partition ---
142 | ...
```

Numbered content is the default. Both content blocks come from retained
objects. `--no-content` keeps the endpoint and rationale lines.

Rendering reads each frozen hash directly from the local object store. It
never calls the live-content reader, reads the current source range, or
resolves the peer. A missing retained object is an iterator error.

`peek` stays compact. It prints both endpoint handles. `peek --all` also
prints state, escaped rationale, and escaped task note. Explicit content modes
print both frozen endpoint bodies.

## Use case

Review a cross-repository mapping one link at a time:

```sh
covmap iter mapping-review new connection spec_to_impl
covmap iter mapping-review next
covmap rm peer impl
covmap iter mapping-review current
covmap iter mapping-review done -m "claim and rationale verified"
```

`current` still shows both frozen sides after the peer binding is removed.

## Storage

Covering iterator files keep their current encoding. The absence of `# kind`
means `covering`.

Connection iterator files use `# kind=connection` and block records:

```text
# kind=connection
# connection=<K>
# source_covering=<C_A>
# target_peer=<peer>
# target_covering=<C_B>
# order=source|target
# cursor=<index>
link	<source-endpoint>	<target-endpoint>	<state>
source	<hash>	<file>	<a>	<b>	<label>	<name>
target	<hash>	<file>	<a>	<b>	<label>	<name>
# rationale <line-count>
<optional link rationale>
# note <line-count>
<optional task note>
```

Empty stanzas are omitted. Position fields use the existing line-and-column
encoding. The cursor remains a task index. A task block always stores `link`,
`source`, then `target`, followed by an optional rationale stanza and then an
optional task-note stanza. Reversed, duplicate, or orphan stanzas are invalid.

No repository format bump is required. Iterator refs and retained objects are
disposable, ignored local state. There is no file-local iterator version.
Existing covering iterator files remain byte-compatible. Older binaries ignore
the kind comment, reject the new task rows, and do not rewrite them.

## Invariants

- One frozen connection link produces exactly one task.
- Every link task has two resolved endpoint snapshots.
- Both endpoint contents are locally retained before the ref is published.
- Later edits or removals do not change a frozen task.
- Link rationale and task note remain distinct.
- The cursor, states, and complete-enumeration guarantee are unchanged.
- Iterator commands never mutate a covering, connection, link, or peer.
- `fsck` validates iterator syntax only. Missing origins, peers, coverings,
  connections, or retained objects are not iterator-integrity errors. Missing
  retained content fails only when a command renders that task.

## Feasibility

The connection model already exposes link pairs, notes, endpoint resolution,
and peer lookup. The object store can retain target content because hashes are
repository-independent. The existing iterator transition functions can be
reused over the common state fields.

The main churn is replacing the covering-specific `Iter`, `Task`, and `Order`
fields with tagged types. Every iterator reader handles both kinds. State-only
verbs stay shared. Creation, addressing, and rendering are kind-specific. No
new top-level command or segment object format is needed.

## Tests

- Freeze self and external connections in deterministic source and target
  order.
- Include fan-in and fan-out links as separate tasks.
- Preserve endpoint metadata and multiline rationale after live state changes.
- Keep rationale separate from `done` and `skip` task notes.
- Preserve header-looking lines inside rationale and task-note stanzas.
- Reject broken links, unavailable peers, drifted cache misses, and corrupt
  objects without publishing an iterator ref.
- Copy target objects into the local store and remain usable after removing
  the connection, coverings, or peer binding.
- Resolve `choose` and `rewind` against the correct frozen side of an endpoint
  pair. Reject one-endpoint, missing, short-prefix, and ambiguous addresses.
- Render both frozen contents by local hash only and honor every content mode.
- Warn when freezing an empty connection.
- Keep covering iterator behavior and encoding unchanged.
- Make `fsck`, listing, help, and removal handle both iterator kinds.

## Landing checklist

- **Theory:** restate the iterator definition, task domain, snapshot rule, and
  complete-enumeration proposition for segment and link tasks.
- **Requirements:** retitle and substantially amend req21. Do not create a
  second requirement for the same command group and state invariant.
- **Implementation:** add tagged tasks, connection freezing, rendering, and
  tests.
- **Skill / playground:** teach a resumable mapping-review loop.
- **Tutorial:** freeze and review a connection with a rationale assertion.
- **README / glossary:** define connection iterators and link tasks.
- **Version requests:** mark v0.5 item 3 done only after all gates pass.
- **Self-map / gates:** reconcile mappings and run the complete gate set.
