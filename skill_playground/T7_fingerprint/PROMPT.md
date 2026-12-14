covmap is set up in `spec/` and `impl_rs/`. `spec/policy.md` is split
into preamble / Audit / User / Backups; the Audit logs section is a
named segment `@audit-retention` linked to the implementation through
`policy_links`.

I reorganized the doc and moved the whole "Audit logs" section to the
bottom of the file. Figure out where that section went and get the
covering back in sync, keeping the link to the implementation. Report
status when done.
