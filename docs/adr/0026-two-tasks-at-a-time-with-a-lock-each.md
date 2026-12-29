# 26. Two tasks at a time, with a lock each

**Status:** accepted, 2026-12-29

## Context
One lock for everything let a single `gaia` work. Every cleanup counted on that: whatever was left open was of a dead one.

## Decision
- **Two places,** each one a file that the system unlocks when its `gaia` ends, even in a crash.
- **One lock for each task.** A cleanup touches what is of a task only with that lock, so never what is at work.
- **A short lock in each clone,** the file `gaia-lock`, for the Git commands that fetch, or that create or remove a
  worktree. Whoever waits says so, and gives up after 5 minutes. A task commits and sends only its own branch, so that
  does not wait.
- **The files of the sandbox,** which both read, are replaced at once and only when they changed.
- **The second one starts only if both fit** in the memory of Docker in the worst case, with the limits of the other
  containers and 512 MB for Docker itself, and with twice the free disk of one. The limits of each sandbox stay the same.
- **Two versions never work together.** The old lock is still taken, now shared: an earlier version, which wants it alone,
  does not start next to this one, nor this one next to it. Later ones compare what is written in the place.

## Alternatives
| Alternative | Why not |
|---|---|
| One process that runs both tasks | A crash would take both down |
| Measuring the memory in use now | Both could grow later, and Docker would kill one in the middle |

## Consequences
- A computer whose Docker has little memory still runs one at a time, and says how much is missing.
- Another container without a limit counts for what it uses at that moment, and may still grow later.
- `gaia review` takes a place too, and only one of them works at a time.
