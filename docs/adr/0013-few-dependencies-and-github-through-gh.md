# 13. Few dependencies, and GitHub through `gh`

**Status:** accepted, 2026-12-26

## Context
Every dependency is code from someone else running with the person's access.

## Decision
Five direct dependencies, with exact versions: `clap`, `serde`, `serde_json`, `toml` and `rusqlite`. Another one needs
the owner's approval. GitHub is reached through the `gh` command, which already has the person's login.

## Alternatives
| Alternative | Why not |
|---|---|
| A library for HTTP or for the GitHub API | Another dependency, and `gaia` would have to keep a GitHub token |

## Consequences
- `gh` has to be installed and logged in, and `gaia` acts with everything that login can do. A token restricted to the
  chosen repositories, in `GH_TOKEN`, reduces that.
- `rusqlite` compiles SQLite, so building needs a C compiler.
