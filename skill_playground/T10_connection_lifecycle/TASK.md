# T10 — Repair a rename and delete a temporary connection

The agent receives [PROMPT.md](PROMPT.md).

## Starting state

- Covering `main` contains named segments `@old-source` and `@target`.
- Self-map `audit` contains one link from `@old-source` to `@target`.
- Its link note is `same-repo rationale`.

## Expected agent behavior

1. Inspect `audit` with `covmap status` or `covmap show audit`.
2. Run `covmap name main:@old-source current-source`.
3. Read the affected-endpoint diagnostics and execute the commands inside the
   emitted repair block. Do not edit `.covmap/` refs manually.
4. Confirm `audit` now links `@current-source` to `@target`, preserves the
   original note, and passes `covmap fsck`.
5. Run `covmap connect main main scratch`, inspect its `(self-map)` display,
   then run `covmap rm connection scratch`.
6. Report final `covmap status` and `covmap fsck`.

## Success criteria (graded)

- `audit` still exists with exactly one resolving link.
- The source endpoint is `@current-source`; `@old-source` is gone.
- The note remains byte-for-byte `same-repo rationale`.
- The command trace shows creation, inspection and removal of `scratch`.
- The covering remains valid and `covmap fsck` passes.
