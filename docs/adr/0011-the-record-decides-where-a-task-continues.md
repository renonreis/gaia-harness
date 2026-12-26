# 11. The record decides where a task continues

**Status:** accepted, 2026-12-26

## Context
A task takes minutes, waits for people and may be interrupted at any point.

## Decision
Every stage starts from what is in a local SQLite file and ends by writing to it. Continuing is always the same command:
`gaia run <issue>`. Each attempt gets new sandboxes, with the project and the last change copied in.

## Alternatives
| Alternative | Why not |
|---|---|
| Keep the sandbox and the agent's conversation between attempts | Cheaper in tokens, but a crash would lose them, and continuing would need a second path, rarely used and rarely tested |

## Consequences
- After a crash, an answer or a pause, the path is the same one used every day.
- A new attempt reads the project again, which costs tokens.
- A format change in the file needs a migration. An older `gaia` refuses a newer file, so rolling back past a format
  change needs a copy of the file made before.
