# Version requests

The `version/` folder is covmap's lightweight coordination record for feature, bug, UX, and capability requests. It keeps proposed work, active development, and completed or cancelled decisions visible without requiring a separate issue format.

Keep one consolidated request file per release, named `v<major>.<minor>.md`, such as `v0.5.md`; the highest version is the active development list. Add requests as numbered items with a short category and explanation, preserve existing item numbers, and note the relevant CIP or implementation when a request is resolved.

Use `[ ]` for a request under consideration, `[.]` for work in progress, `[X]` for work that is done, and `[~]` for a cancelled request. Mark a request done only after the applicable consistency artifacts and development gates are complete; retain done and cancelled entries as development history.
