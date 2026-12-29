# 24. What an attempt was writing is a place to start from

**Status:** accepted, 2026-12-29

## Context
What the agent writes lives in its sandbox and left it only at the end. When the subscription ran out or `gaia` died in
the middle, the next attempt started from nothing, and the minutes and the subscription already used were lost.

## Decision
While the agent writes, `gaia` copies the difference to this computer once a minute, and once more when the attempt is
cut and the sandbox still answers. The next attempt of the same stage starts with the last copy in the project, and the
agent is told so.

- **It is never the result.** What the agent hands in is compared with the contract, checked and reviewed as always.
- **It is searched for the token of the model before it is kept,** in plain text and as a difference. What
  a crash leaves in the middle of the search is removed by the next run.
- **It takes the place of the one before only when it is whole:** it was applied to the base commit, outside the
  worktree, and then the file is replaced at once.
- **It does not hold the task.** One that does not apply anymore is put aside, and the attempt starts without it and
  says so.
- **It is only for what was cut by something around the agent:** the subscription, a crash or a failure such as the
  network. Only an attempt that got to its end, or a change already saved, takes the place of the copies before it.

## Alternatives
| Alternative | Why not |
|---|---|
| Keep the sandbox and enter it again | It holds memory, disk and a token while nobody works, and it is gone if Docker restarts |
| Copy only at the end, by the process that cleans up after a crash | That process would need to know the project and to search for the token, and it does not run if the computer turns off |

## Consequences
- Up to a minute of work is lost in a crash.
- For a moment, once a minute, there is a second sandbox, without network, where the difference is made.
- A copy may catch a file half written. The agent is told, and the checks decide.
- An attempt cut by the time of the task or by the lack of disk still starts over.
