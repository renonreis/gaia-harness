# 8. The macOS check does not block the merge

**Status:** accepted, 2026-12-26

## Context
The sandbox is Linux, but the tools also run on macOS, so CI tests both. GitHub sometimes had no macOS machine
available: jobs waited in the queue, and one was cancelled after 15 minutes without starting.

## Decision
The macOS check runs on every pull request, but only as a warning. In exchange, `scripts/version.sh install` runs the
tests on the computer before switching versions.

## Alternatives
| Alternative | Why not |
|---|---|
| Keep it required | It was, and the lack of machines blocked every merge |

## Consequences
- A bug that only happens on macOS can reach `main`. It shows up in the warning or when installing.
- Installing takes longer, and a failing test leaves the current version in use.
