# 25. Without time or disk, the task waits

**Status:** accepted, 2026-12-29

## Context
Without time or without free disk, a task before its pull request was stopped and started over, even with a good copy of
its work ([record 24](0024-what-an-attempt-was-writing-is-a-place-to-start-from.md)).

## Decision
This changes one consequence of record 24 and one of [record 21](0021-what-uses-up-the-round-of-the-author.md), which said
that work cut by time or disk starts over, or goes on only if there is still time. The rest of them stays.

- **The task waits,** with the last copy and the worktree. The next attempt starts from that copy, by the same rules.
- **Each `gaia run` that the person types gives up to 15 more minutes** to write, check and review. The 10 minutes of
  [record 19](0019-a-review-may-go-over-the-limit-of-time.md) stay for a task where only the review was missing.
- **What starts a task by itself never gives time.** The run has to say that it may, and only the command line does.
- **No limit of disk changed.** The sandbox where a copy is made ends alone when it goes over its limit.

## Alternatives
| Alternative | Why not |
|---|---|
| A higher limit of time | Every task could use it, without the person knowing |
| A higher limit of disk for the copy | It would fill the computer to save work that is already in the agent's sandbox |

## Consequences
- With a pull request open, nothing changes: what is missing to write is asked for with `gaia correct --apply`.
- A sandbox of the agent, or the one of the final difference, over its limit of disk still stops the task.
