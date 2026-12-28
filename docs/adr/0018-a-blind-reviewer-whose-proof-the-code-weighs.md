# 18. A blind reviewer, whose proof the code weighs

**Status:** accepted, 2026-12-28

## Context
The checks pass and mistakes still get through: a text that says something false, a decision that belonged to the person,
a test that proves nothing. The agent that wrote the change does not see them, and what it says about its work also
convinces whoever reviews it. In a trial outside `gaia`, a reviewer that saw the change first found 9 of 10 planted
defects, raised nothing on 3 good changes, and gave one false alarm, about something that it could not run.

## Decision
Another agent reviews the change after the checks and before the push, in a new sandbox with the packages and a terminal.
Whatever it changes there is thrown away. It answers twice in one session: first with the request, the contract, the
answers of the person and the difference; then with what the author says. The first answer is kept as it was.

Each finding says if it was seen running, read in the code, or is a doubt. The code decides what that is worth: only a
serious finding with proof, that the second answer did not withdraw with a reason, may stop the change. A finding about
security is marked, and stays out of everything that is public.

## Alternatives
| Alternative | Why not |
|---|---|
| Give the author's text from the start | Cheaper by one answer, but the reviewer would look for what the author already said |
| Two sessions, one for each answer | The model would read the project and the change again |
| Ask the reviewer to fix what it finds | Nobody would have reviewed the fix, and the checks would have to run again anyway |
| Let the text of the instructions say what blocks | A model that is sure and wrong would stop a good change |

## Consequences
- Every task takes longer and uses more of the subscription.
- The reviewer uses the same model as the author, so both may miss the same thing. The person still reads the change.
- It reaches what the author reaches: the model, the packages and the token of the model. No permission changed.
- A task whose time ends in the review may go over its limit of time, by up to 10 minutes each time the person runs it
  again. Throwing away code that passed every check would cost more, and only the person can start it.
- Changing its instructions needs a new trial with defects that it has not seen.
