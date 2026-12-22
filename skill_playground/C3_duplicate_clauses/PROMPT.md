The Web and Batch clients have identical timeout language but different
implementations. In the `contracts/` project, make just the sentence
“Retry once after a timeout.” its own segment in each file. Keep the
introductory text together and retain its name, documentation link and
link note. Name the new clauses `@web-retry` and `@batch-retry`, respectively.

Using the existing `clients` connection, map each named clause only to
its own retry function in `sdk/`. Leave the SDK covering unchanged.
Verify that all four links resolve and report the result.
