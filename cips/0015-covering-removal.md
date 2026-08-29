# Covering removal

Stage: **Landed**

## Idea

Add the missing covering-lifecycle operation:

```text
covmap rm <C>
```

It replaces manual deletion of `.covmap/coverings/<C>`. Local connections
that require the covering block removal; iterators only warn because they are
self-contained snapshots.

## Model

This proposal adds no data. `cover` creates or extends a covering ref; `rm`
deletes that ref. Objects, selection policy, iterators, `HEAD`, peer bindings,
other refs, and reports have independent lifecycles.

A local connection has a **hard dependency** on `<C>` when `<C>` is its source
or its same-repository (`.`) target. An iterator whose recorded origin is
`<C>` is only an **advisory reference**: retained tasks and objects keep it
operational after removal.

An **unborn default covering** is a valid name in `.covmap/HEAD` with no
corresponding covering ref. This is already the state after `init` and before
the first `cover`.

No encoding changes; no format-version bump.

## Command

```text
covmap rm <C>
```

`<C>` is exactly one covering name. `HEAD` resolves through `.covmap/HEAD`.
A nonexistent, already removed, or already unborn target produces a clear
`no such covering` error, exits nonzero, and changes nothing.

Before mutation, the command:

1. resolves and parses the target covering;
2. reads every local connection and collects hard dependencies.

An incomplete connection scan or any hard dependency blocks removal without
mutation. Valid blockers are listed in stable order with exact,
POSIX-shell-quoted `covmap disconnect <K>` commands. On refusal, only
connection blockers are reported.

After the connection scan passes, the command scans iterators best-effort.
Iterator warnings do not block. They state that the iterator remains usable
and may offer `covmap iter <I> rm` as optional cleanup.

On success, `rm` deletes only `.covmap/coverings/<C>` and reports:

- that the covering had `N` segments;
- that objects remain;
- whether covering-specific selection policy was retained for reuse by a
  future `cover`, or no such policy was present;
- that `.covmap/report.html`, when present, may be stale; and
- that inbound connections stored elsewhere cannot be discovered locally.

There is no recursive mode or `--force`.

## Failure recovery

Connection discovery is fail-closed: one malformed or unreadable connection
blocks removal of any covering because it could conceal a hard dependency.
The diagnostic names the exact `.covmap/connections/<K>` path and explains
this repository-wide effect.

For a valid dependency, run the reported `disconnect`. For malformed state,
restore a tracked copy when possible; otherwise inspect and back it up before
repairing or explicitly removing it. Manual ref manipulation is exceptional
corruption recovery, not the normal lifecycle; `disconnect` also parses before
deletion and therefore refuses a malformed ref.

Iterator discovery is fail-open. An unreadable iterator or iterator directory
warns with the affected path but cannot veto removal.

## Retained state, HEAD, and Git

Removal leaves objects, `.covmap/selections/<C>/`, `HEAD`, peer bindings,
other refs, iterators, and reports byte-identical.

If `HEAD` names the removed covering:

- `status` and `fsck` succeed on the valid unborn default;
- commands requiring that covering fail cleanly rather than panic; and
- `cover` recreates it using retained selection policy.

Covering refs are normally Git-tracked, so `rm` creates a working-tree
deletion for review, staging, and commit. Selection policy remains tracked.
Other clones may retain the covering until they receive the commit, and
connections stored in other repositories or checkouts remain outside local
discovery. Related local connection and covering deletions should be committed
together.

## Command naming

`rm` extends the deletion token already used by `covmap iter <I> rm`.
`disconnect` remains the established inverse of `connect`; this proposal does
not churn it. Help must identify `<C>` as a covering because the short verb
does not encode the object type.

`remove-covering` is rejected as a lone hyphenated `remove-*` verb. `uncover`
is rejected because its ordinary meaning is “reveal.”

## Invariants

- Success removes exactly one existing covering ref.
- A failed hard check removes nothing.
- No local connection refers to the removed covering as source or
  same-repository (`.`) target.
- Retained iterators remain operational.
- `fsck` reports no error merely because an iterator's origin covering was
  removed.
- All retained state is byte-identical.
- The on-disk format is unchanged.

## Use cases

```sh
# Connection: blocked until explicit cleanup.
covmap rm scratch
covmap disconnect scratch_map
covmap rm scratch

# Iterator: warning only; frozen work remains usable.
covmap rm old_plan
covmap iter audit current

# HEAD: valid unborn state, then recreation.
covmap rm HEAD
covmap status
covmap fsck
covmap cover
```

## Tests

- Ref-only removal preserves objects, policy, `HEAD`, other refs, iterators,
  and reports.
- Nonexistent targets and malformed target refs fail without mutation.
- Source and same-repository (`.`) target connections block with stable
  executable cleanup; an external target with the same covering name does not.
- A malformed unrelated connection blocks and identifies its path and scope.
- Matching iterators warn but remain fully usable after removal, and `fsck`
  stays clean despite their recorded origin naming the removed covering.
- Malformed or unreadable iterator state warns but does not block.
- Removing `HEAD` leaves `status` and `fsck` clean, covering-dependent commands
  fail clearly, and `cover` recreates the ref under retained policy.
- Removing the covering named by `HEAD` explicitly still reports the unborn
  default, while an explicit-name removal does not require `HEAD` to be
  readable.
- A present default report triggers a stale-report warning.
- Top-level and focused help identify `rm` as covering deletion.

## Landing checklist

- **Requirements:** specify ref removal, connection integrity, advisory
  iterator provenance, and unborn defaults while preserving req21.
- **Implementation / tests:** add `rm`, fail-closed connection checks,
  fail-open iterator warnings, diagnostics, and the tests above.
- **Skill / playground:** document the workflow, recovery, retention, Git, and
  repository boundary; exercise it in a task.
- **Tutorial:** demonstrate an iterator warning, connection blocker, removal,
  and continued iterator use.
- **README / glossary:** add the command and lifecycle vocabulary.
- **Self-map / integration:** reconcile affected mappings and run all gates,
  `status`, and `fsck`.
