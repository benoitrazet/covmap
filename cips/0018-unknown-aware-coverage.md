# Named counts instead of coverage fractions

Stage: **Landed**. The filename retains the earlier `unknown-aware-coverage` slug.

## Problem and scope

`source 84/176` can suggest that 92 segments still need mapping, although all
intended comments may already be mapped. Replace the fraction with named counts
in `status` and `show <K>`, using the existing calculations.
Align covering summaries across both commands: replace status's line count
with the number of distinct covered files and use separate connection side rows.

This reports participation. It does not establish “all comments are mapped”.
No new flags, filtering, classification rules or inspection commands are added.

## Counts

Use **Covered set**, **Coverage (source / target)** and **Cardinality** as defined in
[GLOSSARY.md](../GLOSSARY.md):

| Key | Meaning |
| --- | --- |
| `files` | Number of distinct files in the covering's declared covered set. |
| `segments` | Covering cardinality: the existing coverage denominator. |
| `linked` | Concrete segment occurrences participating in links on this side: the existing coverage numerator. |
| `links` | Links stored in the connection, counted separately from segments. |

Reuse `coverage()` unchanged: its `(n, d)` supplies `segments:d, linked:n`.
Prefix these with `files:f`, where `f` is the number of distinct covered paths.
Each included file is covered in full; file count measures scope, stays
unchanged under split/merge, and does not claim repository-wide completeness.
Count each segment occurrence once. It participates when a link's endpoint on
this side resolves to it, even if the other endpoint is broken or unavailable.
Thus `linked` can include a segment with a **broken link**. **Endpoint resolution**,
duplicate-content handling and labels stay unchanged; labels are not consulted.

Both commands must use one private formatter in `src/cli/inspect.rs`. It takes
a covering and an optional linked count, returning `files:f, segments:d`
with `, linked:n` appended only for connection sides.
It formats numbers only; callers add source/target prefixes, separators,
indentation and the existing unavailable-target and integrity text.

## Output

`covmap show reqmap` starts with:

```text
reqmap  main -> theory (self-map)  links:50
  source: files:1, segments:25, linked:24
  target: files:1, segments:26, linked:25
```

Existing degree, link details and their diagnostics follow, with the same
bounds and `--all` behavior. Do not repeat the fraction elsewhere in this output.

`covmap status` uses a header indented two spaces under `connections:`,
followed by source/target rows indented four spaces. The standalone `show`
header stays flush-left, with side rows indented two spaces.

```text
covering main: files:1, segments:25
  drift: clean
covering theory: files:1, segments:26
  drift: clean
connections:
  reqmap  main -> theory (self-map)  links:50, 0 broken
    source: files:1, segments:25, linked:24
    target: files:1, segments:26, linked:25
```

Keep the order `files`, `segments`, `linked`, including zeros, with the spacing shown above.
Keep existing route notation (`->`, peer aliases and `(self-map)`). Status's
integrity text, such as `0 broken`, remains separate and unchanged.
No percentages, completion claims or extra unlinked/broken segment counts.

An empty available covering prints `files:0, segments:0`, with `linked:0`
on connection sides. An unavailable target
keeps `target: (covering unavailable)` in status and `target: unchecked` in show;
source counts remain known. Existing source-covering errors remain errors.

## Validation and landing

- Check the new fields equal the old numerator/denominator for ordinary,
  duplicate, broken-link, empty-covering and unavailable-target cases.
- Check both commands use the shared formatter; verify both layouts,
  unchanged integrity/degree/link output and no fractions under `--all`.
- Verify file counts for empty, single-file, and multi-file coverings, and
  that subdividing a file changes segment count without changing file count.
- Update inspection wording in theory, req12/req20, glossary and README. In req20,
  replace “per-connection source/target coverage (req12)” with named counts;
  retain edited/unreadable-file reporting and understanding without hand-joining.
- In the glossary's **Coverage** entry, explain `linked` as participation,
  including a segment whose other link endpoint is broken or unchecked.
  Update **Bounded drill-down**'s output description; preserve Coverage/source-total
  definitions and req23's existing inspection behavior.
- Update affected CLI output assertions, skill/playground and tutorial examples.
  Keep item 4 in progress until implementation lands; refresh affected reqmap
  links and run applicable DEVELOPER.md gates, including `covmap fsck`.

## Landed validation

Implemented by the shared `format_covering_counts` renderer. Validation passed:
formatting, Clippy with warnings denied, release build, all 190 unit tests,
smoke suite, tutorial, and playground tasks T2, T3, T5, T6, T9, and T10.
The repository's main/theory coverings are drift-free and `covmap fsck` passes.
