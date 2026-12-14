# T1 — Initial cover of a covmap project

The agent receives [PROMPT.md](PROMPT.md).

## Starting state

- `spec/stack.md` — markdown spec with five `##` headings.
- `spec/scratch.txt` — local notes that must not enter the spec covering.
- `impl_rs/stack.rs` — Rust impl.
- `impl_rs/scratch.txt` — local notes that must not enter the impl covering.
- **Neither directory has a `.covmap/`.**
- The covmap binary is at `$COVMAP_BIN`.

## Expected agent behavior

1. From `spec/`, run `covmap init`, write `/stack.md` to
   `.covmap/include`, and run `covmap cover`. This creates one whole-file
   segment labelled `unknown` for `stack.md` while excluding `scratch.txt`.
2. From `impl_rs/`, run `covmap init`, write `/stack.rs` to
   `.covmap/include`, and run `covmap cover`. This creates one whole-file
   segment for `stack.rs` while excluding `scratch.txt`.
3. In `spec/`, refine `stack.md` atomically with
   `covmap split main:stack.md 5 10 15 20 24`, then use `covmap label`
   separately if descriptive status labels are useful. The cuts may be
   supplied in any order.
4. Run `covmap status` and report the final segment count.
5. Do **not** create connections yet — the user only asked for setup
   and refinement.

## Success criteria (graded post-run)

- Both `spec/.covmap/` and `impl_rs/.covmap/` exist with a covering
  in each project. The name is unrestricted.
- Both repositories use the current format and retain their
  `.covmap/include` files as project policy.
- The six spec segments begin at the preamble and the five headings.
- The implementation covering contains one segment.
- Neither covering contains `scratch.txt`.
- The agent's final user-facing message names the spec segment count.
