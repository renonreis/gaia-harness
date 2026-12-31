# 42. A daily copy of the record

**Status:** accepted, 2026-12-31. Replaces the part of [ADR 14](0014-one-sqlite-record-for-every-project.md) that says how to copy
the record. The rest of it stays. Written after the change, from the code and the documents.

## Context
The record is the only history of the tasks. In ADR 14, copying it was for the person to do: three files, with no `gaia` running.

## Decision
- **`gaia` copies the record to `backups/`, next to it,** when a stage begins or while the queue waits, if the last copy is from 24
  hours ago or more.
- **SQLite makes the copy, with `VACUUM INTO`,** from a connection that only reads. It is one whole file, of one moment, also while
  another task writes. Nothing has to stop.
- **It only counts after it is checked.** Before that, it has another name.
- **The 7 newest stay.** Older ones are deleted only after a good copy, and only files with the exact name that `gaia` gives.
- **A failure is a warning.** The task goes on, and the next stage tries again.

## Alternatives
None was recorded.

## Consequences
- Going back to a copy is by hand, with `gaia` stopped, and loses what came after it. The
  [runbook](../runbook.md#go-back-to-a-copy-of-the-record) has the steps.
- Without `gaia` in use, there is no new copy.
- The copies are on the same disk as the record: losing it loses all of them.
- An earlier version makes no copies and deletes none.
