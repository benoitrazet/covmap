# Uniform removal

Stage: **Landed**

## Idea

Use one typed command for direct deletion:

```text
covmap rm <kind> <identity...>
```

```text
covmap rm covering  <C>
covmap rm connection <K>
covmap rm link       <K> <A> <B>
covmap rm iterator   <I>
covmap rm peer       <alias>
```

This replaces `disconnect`, `unlink`, `iter <I> rm`, and `peer unbind`, while
generalizing CIP 0015's existing `rm <C>`. The deletion semantics do not
change; only their CLI entry point and diagnostics do.

## Why

Today the same intent has five spellings:

```text
rm <C>
disconnect <K>
unlink <K> <A> <B>
iter <I> rm
peer unbind <alias>
```

That makes `unlink` versus `disconnect` easy to confuse. One `rm` command is
smaller and more discoverable: help can list every removable kind in one
place, and the explicit kind makes the target unambiguous.

The kind is required and never inferred. Coverings and connections may share
names, and endpoint, iterator, and peer names occupy overlapping string
spaces. `rm <identity>` therefore cannot safely choose what to delete.

## Scope

`rm` deletes one caller-identified stored entity:

| Kind | Identity | Existing behavior retained |
| --- | --- | --- |
| `covering` | `<C>` | CIP 0015 covering-ref removal and dependency checks |
| `connection` | `<K>` | CIP 0007 connection-ref removal |
| `link` | `<K> <A> <B>` | existing `unlink` endpoint resolution |
| `iterator` | `<I>` | CIP 0001 iterator removal |
| `peer` | `<alias>` | existing removal of that checkout-local peer binding |

The keywords are singular and exact; there are no abbreviations or plural
aliases. `peer` removes only the local binding. It does not remove connection
refs that name the alias.

This proposal does not rename transformations or field updates. `merge`,
`prune`, `rewind`, metadata clearing, remapping, and migration keep their
domain-specific interfaces.

## Command behavior

Each kind has exact arity and delegates to its existing deletion primitive.
All current validation, dependency, retained-state, warning, and stale-report
behavior remains in force. There is no cascade or force mode.

`covmap rm` with a missing or unknown kind exits nonzero and lists:

```text
covering, connection, link, iterator, peer
```

`rm link` requires exactly `<K> <A> <B>` and otherwise prints that synopsis.
If only `<K>` is provided, the diagnostic also resolves the original v0.5
issue:

```text
$ covmap rm link audit
rm link <K> <A> <B>
to remove the whole connection, run: covmap rm connection 'audit'
```

Dynamic values in executable suggestions remain POSIX-shell-quoted.
Successful summaries normalize the current `unlinked`, `unbound`, and
`disconnected` prefixes to `removed`, while retaining useful trailing details
and warnings:

```text
removed covering 'scratch'; it had 12 segment(s)
removed connection 'audit': 8 link(s) from main -> impl:main
removed link '@source' -> '@target' from connection 'audit'
removed iterator 'review' (covering untouched)
removed peer binding 'impl'
```

Every generated command uses the new grammar:

- covering blockers use `rm connection`;
- optional iterator cleanup uses `rm iterator`;
- rename repair and stale-link advice use `rm link`.

## Removal of old forms

The replaced forms are deleted outright, with no aliases or compatibility
handlers. They are absent from dispatch and help. A missing or unknown `rm`
kind follows the ordinary invalid-kind path and lists the five valid kinds;
`rm <C>` never infers `covering`.

## Relationship to prior CIPs

CIP 0016 supersedes only the command spellings in CIPs 0001, 0007, 0010, and
0015. Their storage, validation, atomicity, dependency, retention, portability,
and report-staleness decisions remain authoritative. No on-disk format change
or version bump is required.

## Invariants

- Every direct deletion starts with `covmap rm <kind>`.
- The explicit kind determines one parser and one entity type.
- Success deletes only the identified entity.
- Failure leaves state byte-identical.
- Existing safety checks remain mandatory; deletion never cascades.
- Help and generated guidance use only the canonical grammar.

## Tests

- Each kind preserves the existing deletion behavior and retained-state
  guarantees.
- Missing/unknown kinds, wrong arity, malformed identities, and dependency
  failures exit nonzero without mutation.
- Every wrong link arity prints `rm link <K> <A> <B>`; `rm link <K>` also
  suggests shell-quoted whole-connection removal.
- All five success summaries start with `removed` and retain their
  operation-specific details.
- Covering cleanup advice and rename repair blocks use executable canonical
  commands in safe order.
- Replaced forms are absent from dispatch and help.
- Top-level and focused `rm` help list all five kinds.
- Smoke, tutorial, and affected playground workflows use only canonical forms.

## Landing checklist

- **Theory:** replace `disconnect`/`unlink` prose, rename-repair wording, peer
  unbinding, and the command-realization list with typed `rm`.
- **Requirements:** update command references in req1, req10, req16, and req21;
  preserve the semantic lifecycle statements in req2 and req24.
- **Implementation / tests:** make `rm` dispatch by explicit kind, reuse the
  existing primitives, delete replaced command paths, and update generated text.
- **Skill / playground / tutorial / smoke:** teach one removal rule and replace
  every old invocation and assertion.
- **README / glossary:** document the five kinds and update lifecycle wording.
- **Version requests:** mark v0.5 item 2 done only after all artifacts and
  gates pass.
- **Self-map / gates:** reconcile affected mappings and run the full
  development gate set, tutorial, affected playground tasks, `status`, and
  `fsck`.
