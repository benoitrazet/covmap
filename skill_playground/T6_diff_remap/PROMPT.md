covmap is set up in `spec/` and `impl_rs/`. `spec/api.md` is split
into preamble / Create / Read / Delete; the Read and Delete sections
are named segments (`@read-ep`, `@delete-ep`) linked to the
implementation through `api_links`.

I expanded the Create section by a couple of lines, which pushed Read
and Delete down. Bring the covering back in sync with the file —
without re-cutting every section by hand and without breaking the
links. Report status when done.
