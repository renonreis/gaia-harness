# 39. Old logs are compressed, and only the person deletes them

**Status:** accepted, 2026-12-31

## Context
Only old copies of the project were deleted. The logs of each run stayed forever, as plain text, so `runs/` grew without end. A
deleted log does not come back, and `gaia status` reads the old ones too.

## Decision
- **The logs of all but the 20 newest runs are compressed** at the end of each `gaia run`, with the `gzip` of the system. The original
  only goes after what was compressed is unpacked and is the same. A failure is said, and never stops the task.
- **They may be deleted 3 years after the end of their run,** in every project, if the task is done or cancelled. A task that an
  adjustment continues is only over when the adjustment is too.
- **Only `gaia clean --yes` deletes.** `gaia clean` lists, and nothing calls either by itself.
- **The record, the changes and the reviews stay as they are.** Tasks still read them.

## Alternatives
| Alternative | Why not |
|---|---|
| Delete after 90 days | The owner prefers to keep them for 3 years |
| A library to compress | Another dependency ([record 13](0013-few-dependencies-and-github-through-gh.md)), and `gzip` is already in macOS and Linux |

## Consequences
- `runs/` still grows, but less. The logs of tasks that are not over are never deleted.
- `gaia status` shows the same with a compressed log, and `unknown` for what came from a deleted one.
- An earlier version does not read compressed logs. After a rollback, `gunzip` brings them back; what was deleted does not come back.
- The logs of `gaia review` and of the scripts in `sandbox/` are not covered.
