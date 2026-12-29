# 22. The person is asked, once, about what was theirs to decide

**Status:** accepted, 2026-12-28

## Context
The review of [record 18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md) marks the decisions that belonged to the
person: they go against the request, change what nobody asked for, or are hard to undo. Nothing was done about them.

## Decision
When the review lets the change pass, the task asks about all of them before anything is sent. A yes keeps the decision,
and the same review counts. A no needs what the person wants instead, in `--instead`: the author gets one round for it,
apart from the one for a serious finding, and what it writes is checked and reviewed again. Any other answer is not
recorded.

Both agents get the question, what the reviewer recommended and the answer. The answer wins over the contract, so from
then on a promised document that did not change is no longer a problem. The rest is compared as before.

It asks once for each task or adjustment. If that round does not get there, the earlier content is kept, but not sent.
A decision about security is only accepted or not: it never goes to the agents, nor to the notice. A no makes the task
wait, and can still become a yes, because a slip of the keyboard must not throw checked code away.

## Alternatives
| Alternative | Why not |
|---|---|
| Ask about what every review finds | The person could be asked without end |
| Take any other text as what the person wants | "Looks good" would use up the only round. No list of words covers every answer |
| Send it and only mention the decision | What is hard to undo would already be there |

## Consequences
- What a later review marks does not stop the task. It stays in the record.
- A wrong mark of the reviewer costs the person one answer.
