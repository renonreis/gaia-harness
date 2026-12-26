# 14. One SQLite record for every project

**Status:** accepted, 2026-12-26

## Context
`gaia` works on several projects of the same person, and what each task did has to be easy to look up later.

## Decision
One SQLite file on the computer, with the project in each task. It uses the write-ahead log, so reading does not stop
writing, and a writer waits for its turn for up to 10 seconds. Only `src/record.rs` knows the database.

## Alternatives
| Alternative | Why not |
|---|---|
| Postgres | A server to install, update and back up. It pays off when several computers or people share the record |
| One file per project | Looking at every project would mean opening every file |

## Consequences
- One write at a time. Each one is short, and a test has two projects writing together.
- To copy the record, copy `gaia.db`, `gaia.db-wal` and `gaia.db-shm` with no `gaia` running.
- Several computers or people sharing it would mean replacing the database, in that one file.
