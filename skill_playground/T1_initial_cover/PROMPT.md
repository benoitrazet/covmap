I have a project with a markdown spec under `spec/` and a Rust
implementation under `impl_rs/`. Initialize each directory as a
separate covmap project with its own covering. Use tracked positive input
selection to cover only `stack.md` and `stack.rs`. Exclude the scratch
files beside them. Then refine `spec/stack.md` so each top-level (`##`)
heading is its own segment. Report the final spec segment count.
