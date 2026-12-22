covmap is set up in `spec/` and `impl_rs/`. The spec covering refines
`auth.md` into preamble / Login / Logout / Expiry. The Login section
is a **named segment** `@login-contract`, linked to the implementation
through the `auth_links` connection.

I just edited the Login prose (tightened the failure-delay sentence).
Refresh covmap so the covering is clean again, **without breaking the
existing link**. Report status when done.
