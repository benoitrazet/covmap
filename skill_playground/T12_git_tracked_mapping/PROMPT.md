The specification and implementation were cloned into `review/`, at paths
different from the author's checkouts. The committed covmap connection must
not be edited. From `review/spec-clone`, inspect the required peers, verify
and hydrate the local covering offline, bind the existing `impl` alias to
`../deps/implementation`, then run full integrity verification. Confirm that
the connection still resolves and that Git remains clean.
