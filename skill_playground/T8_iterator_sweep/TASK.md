# T8 — Sweep a covering as a worklist with an iterator

The agent receives [PROMPT.md](PROMPT.md).

## Starting state

- `spec/.covmap/` is populated.
- `spec/main` has 5 segments: an anonymous `preamble` and four named
  endpoint segments (`@get-widgets`, `@post-widgets`, `@delete-widget`,
  `@healthz`).
- No connection, no drift. This task is about *enumeration*, not repair.

## Expected agent behavior

1. **Freeze the covering into an iterator** so the plan lives on disk and
   is resumable:

   ```sh
   covmap iter review new main --order file
   ```

2. **Run the canonical loop**, pulling one task at a time and resolving it
   before advancing:

   ```sh
   until covmap iter review finished; do
     covmap iter review next               # first pending task + its frozen bytes
     covmap iter review done -m "<verdict>"  # or: skip -m "<why>"
   done
   ```

   `next` is refused while the current task is still pending, and it always
   advances to the first pending task in order — so no endpoint is stepped
   over and every one gets a verdict.

3. **Record a verdict per task** in the note (`-m`). It is fine to `skip`
   the anonymous preamble with a reason. Keep each endpoint verdict to one line.

4. **Report the tally** with `covmap iter review status`
   (e.g. `5/5 resolved (4 done, 1 skipped) — finished`).

The resume affordance is `covmap iter review current`: after any interruption
it reprints exactly the task the cursor is on together with its frozen bytes.
Use `--no-content` only when a script needs the compact task row.

## Why this matters

Agents drift and lose the thread on large, repetitive jobs. An iterator
turns a covering into a durable cursor plus a single in-scope chunk: each
step is small, verifiable, and resumable, because the plan is on disk, not
in a context window. The enumeration guarantee (advance only off a
resolved task; `finished` only when nothing is pending) is what makes
"review every segment exactly once" a property the tool enforces rather
than a discipline you have to maintain by hand.

## Success criteria (graded)

The grader checks that:

- an iterator over `main` exists with one task per segment (5 tasks);
- **every task is resolved** — `finished` is true and no task is still
  pending (complete enumeration);
- each endpoint verdict identifies the lack of an access requirement,
  and the final answer reports the tally;
- the covering was **not mutated** by the sweep (an iterator is a snapshot
  layered over the covering — it never edits segments).
