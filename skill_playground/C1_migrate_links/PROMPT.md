The checkout team is standardizing names in two covmap projects. Rename
`@place-order` in `spec/` to `@submit-order` and `@reserve` in `worker/`
to `@hold-stock`. Keep each name on the same code or contract segment.

Migrate the `fulfillment` connection in `spec/` to the new names. Preserve
every mapping and its exact rationale, including paragraph breaks. Keep
the other names and all segment boundaries intact. Verify both projects
and report the result.
