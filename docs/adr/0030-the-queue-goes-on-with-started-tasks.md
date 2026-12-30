# 30. The queue goes on with started tasks

**Status:** accepted, 2026-12-30

## Context
[Record 29](0029-a-queue-starts-approved-issues.md) left started tasks for the person. This changes that consequence; the
rest of it stays. Going on by itself could repeat a task without an end, or undo a limit that the person lowered.

## Decision
- **What started comes first:** interrupted, in a pause that ended, or with every question answered. Only with the same
  text and `ready`. What failed, or waits for anything else, is still for the person.
- **Each time needs something new:** a stop, a crash or an answer. A task that cannot even get to its stage because of
  something in it, such as a closed pull request, fails.
- **What fails around a task leaves it as it was and stops the queue:** Docker, a call to GitHub or the server of the
  project, at any stage, also in a task that the queue just started. The next start goes on with it. Each start tries it
  once, and only the person starts the queue, so it does not repeat without an end. A push that the server refuses is
  about the task, and so is an agent that fails. Before there is a task, [record 29](0029-a-queue-starts-approved-issues.md)
  still holds.
- **A task cut twice waits for the person,** in any command. A cut is a task that nobody has and that was at work, or
  waiting for a pause to end. `gaia stop` is not one. The count belongs to the task and does not go back.
- **The record keeps what the person lowered** with `--minutes`, `--attempts` and `--lines`. The queue and
  `gaia correct --apply` use it. Each `gaia run` replaces it, also with nothing.
- **With 3 things waiting, no new issue starts:** open or closed pull requests, questions, failures and tasks cut twice,
  of the listed projects, old ones too. A merge or `gaia cancel` ends one. A pull request that cannot be read counts.
- **The number of the format stays 2,** with three more columns in `tasks`, so the earlier version still opens the record.
  A task without them has unknown limits, and needs one `gaia run`.

## Alternatives
Marking the task as failed when Docker is off: after the computer restarts, the queue would give up on what was cut.

Counting the attempts that were cut: a crash while waiting for CI has none, and one forced by `gaia stop` looks equal.

## Consequences
- A call to GitHub that always fails for one task stops each start of the queue, until `gaia cancel`. The message says so.
- Before each new issue, GitHub is asked about the pull requests that were not seen as merged since the queue started.
- After a rollback, the earlier version neither counts cuts nor changes the limits already recorded.
