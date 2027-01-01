# 47. A yes after a failed round sends the checked code

**Status:** accepted, 2027-01-01. Replaces the part of [ADR 22](0022-the-person-is-asked-once-about-what-was-theirs.md) that never
sends the earlier content when the round of the author does not get there. The rest of it stays.

## Context
A no to a decision gives the author one round, `revise`. When that round failed, the checked code was kept, but no answer was accepted
anymore: the only way out was to start over, and pay for the same code again.

## Decision
- **After a failed round, `gaia answer <issue> yes` accepts the decision after all.** The next `gaia run` sends the code that was checked
  and reviewed before the round, with the text that was reviewed with it, and calls no agent.
- **Handing in the same content is a failure too,** also when a later correction goes back to it.
- **Each yes accepts one refused decision.** While one is left, nothing is sent.
- **Only a yes is accepted there.** The author does not get another round.
- **A round that was cut is not a failure.** Without time, for example, it is still there and goes on, as in
  [ADR 21](0021-what-uses-up-the-round-of-the-author.md).

## Alternatives
| Alternative | Why not |
|---|---|
| Send the earlier content by itself | The person refused it |
| One yes for all the decisions | It could send something that the person still does not want |
| Another round of the author | It could go on without end, and each one uses the subscription |

## Consequences
- The yes takes the place of the no in the record, and the pull request shows the yes.
- `review.json` also keeps the text of the author. In a review from an earlier version, it is missing: if the author handed in the same
  content with another text, the yes is accepted, and the content is reviewed once more before it is sent.
- After a rollback, the previous version does not send what was accepted this way: it waits, as before.
