# 17. An adjustment is a new task on the same branch

**Status:** accepted, 2026-12-28

## Context
The person looks at an open pull request and wants a small thing done differently. Until now, `gaia` could only record
that, and the change was made by hand. By then, the branch may have commits from other people, such as approved images.

## Decision
`gaia correct --apply` records a new task with the same issue and the same branch, which starts from the latest commit of
the pull request. It goes through the same stages. What was asked for goes with it in the record, and the earlier task
ends. Publishing only adds: a plain push that GitHub refuses if the branch moved, and a section in the text.

The project's rules, such as its checks and protected files, come from the last commit shared with the base branch. The
base commit of this task is the pull request itself, which could have changed them.

## Alternatives
| Alternative | Why not |
|---|---|
| Continue the same task, with the original base and the whole difference | The commit would replace the ones from other people, or need a merge made by code |
| Mark the task as an adjustment, with its own starting point, counters and time | New columns and a second meaning for the ones that exist. An older `gaia` would read them wrong after a rollback |
| Send the change without a new contract | Nothing would say what the change is compared with, and an expensive decision would go unasked |

## Consequences
- The record does not change format, so rolling back still works.
- Each adjustment has the same limits of time, attempts and lines as a task, counted from zero. With what is left of the
  task, a small adjustment could stop halfway. The cost is that an issue with adjustments can use more in total. It only
  starts when the person asks for it.
- `gaia status` shows one line for each part. The details and the total of the latest one include the earlier parts.
- The contract of an adjustment is about the adjustment alone. The whole is in the earlier contract and in the pull request.
- If someone sends a commit during the adjustment, the work is not sent, and the person asks again.
