# T14 — Review a connection as a frozen worklist

## User prompt

> The `spec/` repository has an external connection named `routes`. It maps
> three API requirements to handlers in `impl/`. Review every mapping claim.
> For each link, compare both endpoint contents with the stored rationale and
> record a verdict.
>
> Use a durable connection iterator. After starting the first task, remove the
> `handlers` peer binding and finish from the frozen plan. Do not rebind it.
> Record two paragraphs for at least one verdict. Report the final tally.

## Starting state

- `spec/main` contains three named API requirements and one unlinked preamble.
- `impl/main` contains three named handlers.
- Connection `routes` has three resolved links. Each link has a rationale.
- Peer alias `handlers` is bound from `spec/` to `../impl`.

## Expected behavior

1. Freeze every link:

   ```sh
   cd spec
   covmap iter review new connection routes --order source
   ```

2. Start with `next`. Read both frozen contents and the rationale.
3. Remove the live binding with `covmap rm peer handlers`.
4. Confirm `current` still renders both sides.
5. Resolve every task with `done -m "<verdict>"` or a justified `skip`.
   Use a second `-m` paragraph on at least one task.
6. Confirm `finished`, inspect `status`, and run `covmap fsck --offline`.

The link rationale and task verdict are separate. The rationale is frozen from
the connection. The verdict belongs only to this review.

## Success criteria

- One connection iterator contains exactly three link tasks.
- Every task is resolved and carries a verdict.
- At least one verdict has two paragraphs.
- Frozen rationale remains present.
- `current` renders two content blocks after peer removal.
- The connection and both coverings remain unchanged.

## Grading

```bash
./grade.sh
```
