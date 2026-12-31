# 40. CI tests only on Linux

**Status:** accepted, 2026-12-31. Replaces [ADR 8](0008-macos-check-does-not-block.md). Written after the change, from the code
and the documents.

## Context
ADR 8 kept a macOS check on every pull request, only as a warning. The macOS machines of GitHub were often too slow for it to end
in time.

## Decision
- **CI runs only on Ubuntu,** for now. There is no macOS check, not even as a warning.
- **`scripts/version.sh install` still runs the tests on the computer** before it switches versions, as in ADR 8. On a Mac, it is the
  only test on macOS.
- **The matrix in `ci.yml` stays, with one system,** because the name of the required check comes from it.

## Alternatives
| Alternative | Why not |
|---|---|
| Keep the macOS check as a warning | It was so, and its machines were often too slow to end in time |

No other one was recorded.

## Consequences
- A bug that only happens on macOS can reach `main`, and no pull request warns about it. It shows up when installing there.
- A failing test still leaves the current version in use.
- What would bring macOS back to CI was not recorded. To do it, add the system to the matrix.
