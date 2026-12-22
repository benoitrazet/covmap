covmap is initialized and `spec/service.md` is still one whole-file
segment, but its reconstructible object cache has been cleared. Verify that
the clean covering is still sound, observe that normal inspection warms its
live object, confirm hydration is idempotent, then refine it
into a preamble plus one segment for each `##` section. Insert all section
boundaries atomically in one `split` command, even though I am giving you the
heading lines out of order: 18, 5, 14, 9. Then label the resulting segments
`preamble`, `Parse`, `Validate`, `Execute`, and `Report`. Finish by reporting
status and integrity.
