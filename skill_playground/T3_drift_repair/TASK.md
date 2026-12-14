# T3 — Repair drift after a spec edit

The agent receives [PROMPT.md](PROMPT.md).

## Starting state

- `spec/.covmap/` and `impl_rs/.covmap/` populated.
- `spec/.covmap/connections/cache_links` has 3 links (Get, Put, Size).
- `spec/cache.md` was edited inside the Put segment. `covmap status`
  reports segment drift, but no links are broken yet — the
  covering still holds the pre-edit Put segment.

## Expected agent behavior

1. From `spec/`, run `covmap status` and note the drift line.
2. Find the Put segment with `covmap ls -l` (or
   `covmap grep -l -c main "## Put"`).
3. Refresh the Put segment from current bytes:
   `covmap recut main:<old_put_hash>`. This keeps the same
   `(file, a, b, label)` and recomputes the hash. The Put link in
   `cache_links` is now broken because the covering's Put hash
   changed.
4. Run `covmap fsck --broken-links` — it now lists the Put link.
5. Re-link to the new hash:
   `covmap rm link cache_links <old_put_hash> <impl_hash>`
   `covmap link   cache_links <new_put_hash> <impl_hash> -m "Put (LRU)"`
6. Verify with `covmap status` that the connection has 3 links and
   0 broken, and `covmap fsck --broken-links` produces no output.

## Success criteria (graded)

- The edited covering is clean and Get, Put and Size each map to the implementation.
- `covmap fsck --broken-links` from `spec/` produces no output.
- `covmap status` from `spec/` shows `0 broken` for `cache_links`.
