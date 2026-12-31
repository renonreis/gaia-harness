# 43. At the usage limit, the task pauses

**Status:** accepted, 2026-12-31. Replaces the consequence of [ADR 4](0004-subscription-by-default.md) that says that the task fails
when the subscription runs out. The rest of it stays. Written after the change, from the code and the documents.

## Context
When ADR 4 was written, a task failed when the subscription ran out. Claude Code says that the usage limit was reached and may
say when it comes back.

## Decision
- **The task pauses,** in the state `paused`. The same is done for the usage limit of an API key.
- **If it is known when the limit comes back, `gaia` waits and goes on by itself.** If not, it warns the person and ends, and
  `gaia run <issue>` goes on with the task.
- **It starts from the last copy** of what was being written
  ([record 24](0024-what-an-attempt-was-writing-is-a-place-to-start-from.md)), and the attempt does not count.
- **Nothing changes what pays.** Using the API when the subscription runs out is still only planned, as in ADR 4: only with the
  permission of the person, asked every time. Today, a key is only used when the person asks for it in that run
  ([record 27](0027-api-key-only-when-asked.md)).

## Alternatives
None was recorded. Switching to the API automatically was already refused in ADR 4.

## Consequences
- A task that waits keeps its place, one of the two, until the limit comes back or `gaia stop`.
- The queue starts nothing before the limit of the subscription comes back
  ([record 31](0031-the-queue-remembers-the-usage-limit.md)).
