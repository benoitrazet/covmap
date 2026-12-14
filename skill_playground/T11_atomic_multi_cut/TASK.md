# T11 - Refine a file with one atomic multi-cut

The agent receives [PROMPT.md](PROMPT.md).

## Starting state

- `spec/.covmap/` exists in the current format.
- Covering `main` has one `unknown` whole-file segment for `service.md`.
- `.covmap/objects/` is empty; `service.md` still matches the covering ref.
- The `##` headings begin at lines 5, 9, 14, and 18.

## Expected agent behavior

Run every covmap command below from `spec/`.

1. Inspect and verify the clean covering without relying on a cached object.
   `status` verifies matching source and opportunistically warms the live
   object; `fsck --offline` remains read-only; `hydrate` then confirms the
   object is already present:

   ```sh
   covmap status
   covmap fsck --offline
   covmap hydrate main
   ```

2. Inspect the covering with `covmap ls -l`.
3. Insert every boundary in one operation:

   ```sh
   covmap split main:service.md 18 5 14 9
   ```

   `split` validates and sorts the complete cut set before replacing the
   covering ref once. It creates five `unknown` fragments.
4. Apply status metadata separately:

   ```sh
   covmap label main:service.md:1  preamble
   covmap label main:service.md:5  Parse
   covmap label main:service.md:9  Validate
   covmap label main:service.md:14 Execute
   covmap label main:service.md:18 Report
   ```

5. Run `covmap status` and `covmap fsck`.

Do not add a `segment`/`unsegment` command, edit `.covmap/` refs manually, or
pass labels as `split` operands.

## Success criteria (graded)

- `main` contains exactly the ranges `1..4`, `5..8`, `9..13`, `14..17`,
  and `18..20`, in file order.
- Those ranges carry the five requested labels.
- Concatenating the stored segment objects reconstructs `service.md`
  byte-for-byte.
- Missing cache state was recovered by checked inspection and confirmed with
  idempotent `hydrate`, without changing the covering ref.
- The repository remains format v5 and `covmap fsck` passes.
