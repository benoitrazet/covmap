covmap is initialized in `spec/` and `spec/api.md` is split into five
segments: a preamble and one named segment per HTTP endpoint
(`@get-widgets`, `@post-widgets`, `@delete-widget`, `@healthz`).

I need a security review of every endpoint. Please walk the covering
one segment at a time and save a one-line verdict on each task about whether
the endpoint's spec says anything about authentication or access
control. Do it in a way that survives you losing your train of thought
partway through, and make sure no segment is missed. Tell me the final
tally when you're done.
