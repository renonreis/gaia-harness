# 48. Decisions for the person come first in the pull request

**Status:** accepted, 2027-01-02. Replaces the part of [ADR 23](0023-the-pull-request-shows-the-review-as-data.md) that puts everything
from the review in the section "Review". The rest of it stays.

## Context
The task asks only once about what was for the person to decide, as in [ADR 22](0022-the-person-is-asked-once-about-what-was-theirs.md).
What a later review marks is not asked, and was only at the end of the pull request, in "Review", while what the agent
decided was at the top. What most needed the person was what they read last.

## Decision
- **The decisions for the person that nobody asked about go to the section "Decisions",** before the ones of the agent: after
  the summary and the line that closes the issue or, in an adjustment, at the top of its section. Each keeps its name, so
  that it is not taken for one of the agent.
- **The rest stays in "Review", at the end,** and nothing is in both. If nothing is left for it, it says so.
- **One rule for both places.** Something about security, a secret or a forbidden text anywhere in the review hides all of
  it, and the line in "Review" is the same as when there is nothing to show.
- **One limit for both places:** 20 items, and the characters that GitHub accepts. What the person answered still comes
  first, then the decisions, and "Review" counts everything that was cut.

## Alternatives
| Alternative | Why not |
|---|---|
| Show them in both places | The same text twice, and less room for the rest |
| A limit for each place | The text could have twice as many items |

## Consequences
- A decision may still be cut, when the answers before it use up the limit. It is then only in the count, and the record
  has it.
- The reviewer compares the text without these decisions, because they come from its own answer.
- Going back is reverting the commit: no data changes. Pull requests that were already sent keep their text.
