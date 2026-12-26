# 6. A person merges

**Status:** accepted, 2026-12-26

## Context
Passing checks show that the code works as tested, not that it is what the person wanted.

## Decision
Every merge to `main` is made by a person. The agent and the harness never merge.

## Alternatives
| Alternative | Why not |
|---|---|
| Automatic merge for low-risk changes | There is no history yet to justify it. It may be reviewed later, for low risk only |

## Consequences
- Pull requests wait for a person, and each merge makes the other open pull requests out of date.
- `scripts/rules.sh merge <number>` shows what GitHub is going to record. It is run by hand and does not block
  anything.
