# 29. A queue starts approved issues, one at a time

**Status:** accepted, 2026-12-30

## Context
The person started each task by hand. What starts one by itself spends the subscription with nobody looking.

## Decision
- **The person starts it,** in the terminal, for the folders in `projects`. It holds one of the two places all the time.
- **An approval is good for one task.** If it fails before the task is recorded, it goes to the table `refused`, with its
  date. The number of the format stays 2, so the earlier version still opens the record.
- **Two failures in a row stop it,** also before the agent. Each time in a row that no listed project can be read is a
  failure too, and so is a task without time or disk, if it has no pull request. A question, an open pull request that
  needs the person or a secret in the issue is not one.
- **An issue that another `gaia` has at work is left alone.** It is not a failure, and nobody is notified.
- **The last reading of the subscription decides,** for 5 hours or 7 days. What an API key used does not count.

## Alternatives
Trying a failed issue again: it could spend the whole subscription on the same problem.

## Consequences
Going on with started tasks is still for the person. If the agent gives no reading, each start of the queue runs one task.
