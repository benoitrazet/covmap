covmap is already initialized in `spec/` and `impl_rs/`, and
`spec/buffer.md` is split into three segments: a preamble, the
`## Capacity` section, and the `## Push` section. An empty
connection `buffer_links` from `spec/main` to `impl_rs/main` is set
up.

Inside the Capacity section, one sentence is the normative
requirement that the implementation actually relies on: *"It must be
a power of two so that the implementation can mask indices instead
of taking a modulus."* Please make that exact sentence its own
segment, then link it to the implementation segment that realizes
it. Report status when done.
