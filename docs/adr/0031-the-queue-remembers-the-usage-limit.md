# 31. The queue remembers the usage limit

**Status:** accepted, 2026-12-30

## Context
When a usage limit comes back was only in the paused task, and `gaia stop` clears it there. The next `gaia queue` started
a task before that time, only to reach the same limit. This adds to what
[record 29](0029-a-queue-starts-approved-issues.md) says about the reading of the subscription.

## Decision
- **The step that reached the limit keeps it,** in the column `reached`: when it comes back and, if Claude Code says it,
  of which window. Nothing clears it, and it stops counting by itself at that time.
- **The queue starts nothing and goes on with nothing before that time.** A `gaia run` that works before it does not
  release the queue. What an API key reached does not count.
- **A window that came back discards its readings from before that.** The 5 hour limit does not discard the weekly reading,
  which still holds above 85%. If the window is not known, the weekly reading holds too.
- **After a limit that came back, the queue does not need a reading.** Without any limit before, a single task still starts
  without one.
- **The number of the format stays 2.** The column is added when it is missing, so the earlier version still opens the
  record.

## Alternatives
Keeping `resumes_at` in the task after `gaia stop`: the task is not paused anymore, and what goes on with it clears the
time.

## Consequences
- If the subscription comes back early, as with another plan, the queue still waits for the time it was told.
- If a weekly limit comes back without its name, an old reading above 85% may hold the queue until it is 7 days old.
- An agent that gives no reading may run task after task until it reaches the next limit.
- After a rollback, the earlier version ignores the column, and forgets the limit when the queue is stopped, as before.
