The cache spec was edited under `## Put` (an LRU clarification was
appended). The file's bytes have changed but the line boundaries
are intact. The implementation still satisfies the new spec —
refresh the covering and restore the three section links without
changing the existing segment boundaries.
