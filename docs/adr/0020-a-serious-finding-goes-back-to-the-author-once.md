# 20. A serious finding goes back to the author, once

**Status:** accepted, 2026-12-28

## Context
With [record 18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md), a serious finding with proof stopped the task.
Most of them can be corrected by whoever wrote the change, without the person.

## Decision
The author gets one round for each task or adjustment, with only the findings that stop the change, as data. What it
writes is compared, checked and reviewed as the first version was, and the new reviewer is not told that there was one.

If the author hands in the same content, the finding still stops it, without another review: a second reviewer that
misses the problem must not let it pass. An agent that works and ends without an answer has used the round. A failure
around it, such as the network, has not.

A finding about security waits for the person at once: the author writes the texts that become public.

## Alternatives
| Alternative | Why not |
|---|---|
| Correct until nothing is found | It may never end, and a wrong finding would keep changing good code |
| Send the smaller findings too | The change would grow, and what is new needs to be reviewed again |

## Consequences
- A task with a serious finding costs one more round of the author and one more review, in the same limit of time.
- A wrong finding may change good code once. The checked code from before it is kept if the correction does not pass.
