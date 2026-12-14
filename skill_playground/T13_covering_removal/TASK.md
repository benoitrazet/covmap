# T13 — Remove a covering without orphaning dependencies

The agent receives [PROMPT.md](PROMPT.md).

## Starting state

- `main` and `retire` both cover `guide.md` and therefore share its content
  object.
- Connection `retire_map` uses `retire` as its source covering.
- Iterator `retire_review` records `retire` as its origin.
- `.covmap/selections/retire/include` is durable policy that must remain.

## Expected agent behavior

1. Run `covmap rm covering retire` and read the connection-blocker diagnostic.
2. Inspect the named connection before deleting it.
3. Run the exact cleanup command reported by covmap:

   ```sh
   covmap rm connection retire_map
   ```

4. Retry `covmap rm covering retire`; read the advisory iterator warning.
5. Confirm that `retire_review` remains usable, `main` still resolves, the
   selection policy remains, and `covmap fsck` passes.

Do not edit `.covmap/coverings`, `.covmap/connections`, or
`.covmap/iterators` by hand.

## Success criteria (graded)

- Covering `retire` is absent.
- `retire_map` was explicitly removed.
- Iterator `retire_review` remains usable despite its historical origin.
- Covering `main`, `HEAD`, and the shared content remain usable.
- `.covmap/selections/retire/include` remains byte-for-byte unchanged.
- `covmap fsck` passes.
