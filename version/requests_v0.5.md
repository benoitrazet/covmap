v0.5 feature/change requests


1. [X] feature: No covering-removal command
   Removing a covering requires manually deleting `.covmap/coverings/<name>`. Add `covmap remove-covering`, with connection/iterator dependency checks.
   (taken care by CIP 0015)

2. [ ] ux: Confusing `unlink` versus `disconnect`
   When `unlink` receives only a connection name, it should suggest:

   ```bash
   covmap disconnect <connection>
   ```

3. [ ] feature: No connection iterator
   Reviewing a connection required iterating its source covering while separately running `covmap show`. An iterator should support links directly and display both endpoints plus rationale.

4. [ ] ux: Misleading coverage denominator
   The comment mapping reports `84/176`, although every in-scope comment is mapped. Coverage should support label filtering or distinguish eligible, out-of-scope, and executable segments.

5. [ ] ux: Duplicate segments collapse by content hash
   Two identical comments at different locations became one unique endpoint: 85 physical comments but 84 unique hashes. Reports should distinguish content identity from physical occurrences.

6. [ ] bug: Incomplete iterator help
   `covmap iter --help` omits commands including `new`, `status`, `finished`, `choose`, `rewind`, and `rm`, although top-level help lists them.

7. [ ] ux: Scoped status includes unrelated connections
   `covmap status polynomial_prompt` displayed connections that do not involve that covering.

8. [ ] ux: Ambiguous `missing/binary` diagnosis
   Missing files and binary files should be reported separately.

9. [ ] ux: Stale generated HTML
   Disconnecting `batch_coarse` left `batch_coarse.html`. Covmap should at least warn that generated reports are not removed.

10. [ ] capability: SKILL.md is missing good practices on the nature of names, labels and annotations

11. [ ] feature: Add --title to coverings and mappings
   This useful to track their intent

12. [ ] ux+capability: Beautify/Unify CLI output
   Need to unify the different types of outputs from `covmap`, emphasize the information to maximize AI agents ingestion
