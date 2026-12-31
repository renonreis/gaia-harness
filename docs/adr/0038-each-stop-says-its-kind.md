# 38. Each stop says its kind

**Status:** accepted, 2026-12-31

## Context
A review that worked and found a serious problem was recorded as `failed`, like an attempt whose checks did not pass. Why a
task stopped was only a text. Neither could be counted.

## Decision
- **A review whose finding stops the change ends as `findings`.** The other attempts that do not pass are still `failed`, and a
  review that breaks is still `error`. One with only doubts still passes.
- **Each stop has a kind, next to its text,** in the column `kind` of the task and of the attempt: `time`, `disk`, `limit`,
  `usage`, `gate`, `ci`, `finding`, `question`, `refusal`, `interrupted`, `error` or `other`. What each one means is in the
  [architecture](../architecture.md#the-kind-of-a-stop).
- **It is the cause, and not how the task ended.** Attempts that ran out are `gate`, and not `limit`. A correction that had no
  time leaves the task stopped by the `finding`.
- **The code that stops says it.** Whoever makes a stop that may have more than one cause has to choose the kind.
- **It decides nothing.** What a task does next comes from its state and from the outcomes, where `findings` counts as `failed` did
  for a review.
- **What is already recorded stays as it was.** It has no kind, and an earlier `failed` review is still read as one that ended.
- **The number of the format stays 2.** The columns are added when they are missing, so the earlier version still opens the
  record.

## Alternatives
| Alternative | Why not |
|---|---|
| Find the kind in the text | The texts change, and part of them comes from other programs |
| Fill in the kind of what is already recorded | It would be a guess, and it would rewrite the past |
| A new number for the format | The previous version would refuse the record, and a rollback would lose it |

## Consequences
- A count that includes reviews from before this has to look at `failed` too.
- The earlier version does not know `findings`: to it, such a review did not end. So every open task is finished or cancelled before
  a rollback, as the [runbook](../runbook.md#go-back-to-the-previous-version) says.
- The earlier version does not clear the kind of a task that it changes, so after a rollback it may be of the stop before.
- `error` is also what fails without saying more, such as a rule that refuses the text right before the pull request.
- To undo it, go back to the previous version. The columns can stay.
