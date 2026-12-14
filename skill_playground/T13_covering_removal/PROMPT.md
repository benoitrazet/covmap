The temporary covering `retire` is no longer needed. Remove it using covmap,
but do not damage the default `main` covering, shared content, or the
covering-specific selection policy. Keep the existing review iterator
usable. Inspect and resolve anything that safely blocks removal, then
finish with an integrity check.
