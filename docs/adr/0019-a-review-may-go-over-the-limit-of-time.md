# 19. A review may go over the limit of time, when the person asks

**Status:** accepted, 2026-12-28

## Context
The review of [record 18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md) counts in the limit of time of the task.
When that time ended during the review, code that had passed every check was thrown away, and paid for again.

## Decision
This changes one consequence of record 18, which said that no limit changed. The rest of it stays.

When the time ends during a review, the task keeps the checked code and waits. Each `gaia run` of the person gives that
review up to 10 more minutes. They are only for the review: no code is written and no check runs in them. Nothing starts
again by itself.

## Alternatives
| Alternative | Why not |
|---|---|
| Stop the task, as with the other limits | Stricter, but good code is lost, and is paid for again |
| Give more time only once | A second slow review would still lose the code |
| Let the extra time also write the fix of a failure in CI | The limit would no longer hold for the most expensive part |

## Consequences
- The limit of time is no longer absolute. Going over it always takes a person, and each time uses more of the
  subscription.
- After such a review, there may be no time for the fix of a failure in CI. The task waits, with the pull request open.
