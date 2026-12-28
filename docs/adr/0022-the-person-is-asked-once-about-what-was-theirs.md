# 22. The person is asked, once, about what was theirs to decide

**Status:** accepted, 2026-12-28

## Context
The review of [record 18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md) marks the decisions that belonged to the
person: they go against the request, change what nobody asked for, or are hard to undo. Nothing was done about them.

## Decision
When the review lets the change pass, the task asks about all of them before anything is sent. A yes keeps the decision,
and the same review counts. An answer that says what to do instead gives the author one round for it, apart from
the one for a serious finding, and what it writes is checked and reviewed again. Both agents get the answers.

A short answer that does not say what to do, or that may mean two things, is not taken: the person is asked again.

It asks once for each task or adjustment. If that round does not get there, the earlier content is kept, but not sent.
A decision about security is only accepted or not: it never goes to the agents, nor to the notice. A no makes the task
wait, and can still become a yes, because a slip of the keyboard must not throw checked code away.

## Alternatives
| Alternative | Why not |
|---|---|
| Ask about what every review finds | The person could be asked without end |
| Send it and only mention the decision | What is hard to undo would already be there |

## Consequences
- What a later review marks does not stop the task. It stays in the record.
- A wrong mark of the reviewer costs the person one answer.
