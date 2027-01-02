# 50. A task that looks too large asks first

**Status:** accepted, 2027-01-02

## Context
The contract warns when a task may not fit in `limits.lines`, and the task goes on. On one task the warning was right: US$ 12.59 at API
prices was spent after it, and the task was cancelled and split by hand. Who raises `limits.lines` also loses the warning.

## Decision
- **A number of its own,** `split_above` in `config.toml`, 400 by default. `limits.lines` and its warning stay as they were.
- **The plan hands in an estimate and,** above that number, the parts to suggest, as data. The code compares and asks, not the agent. A
  contract without the estimate, or without the parts it needs, is a wrong contract.
- **The task waits before any code is written,** and only the answer `whole` lets it go on. Nothing else is taken for it, not even a yes.
- **`whole` goes on from the same contract,** without planning again. The question is asked once per task, even if a later contract is
  as large.
- **`split` ends the task,** as `cancelled`, and shows the parts with a title and a text. `gaia` does not create the issues. It does not
  wait for the person anymore, so it takes no place in the queue.
- **The size comes before the other questions of the contract,** which are only asked after `whole`. Their answers still make a new contract.
- **Adjustments ask too.** Splitting one ends only the adjustment, as `done`: the pull request stays open and takes another one.

## Alternatives
| Alternative | Why not |
|---|---|
| Use `limits.lines` for the question | Who raises the limit would lose the question too |
| Let the agent ask it, as the other questions | The answer would need another plan, and the agent would decide when to ask |
| End a split adjustment as `cancelled` | Its pull request could not be adjusted anymore, and `gaia run` would start over and open another one |

## Consequences
- A task that would have fit may wait for an answer, because the estimate can be wrong in both directions.
- The same issue, run again after a split, starts over and may ask again.
- An earlier version of `gaia` refuses the option, and does not know the question.
- It worked if a task estimated above the number waits, without a step that writes.
- To undo it, finish or cancel the open tasks, take `split_above` out of `config.toml` and activate the previous version.
