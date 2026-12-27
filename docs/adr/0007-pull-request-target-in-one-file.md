# 7. `pull_request_target` in a single file

**Status:** accepted, 2026-12-26

## Context
CI rejects co-authorship and AI attribution in commits and pull requests. If that rule came from the pull request
itself, the pull request could change it. The `pull_request_target` event takes the workflow from `main`, but it also
runs with the permissions of `main`, so it is risky when it executes code from the pull request.

## Decision
Only `.github/workflows/rules.yml` may use `pull_request_target`, enforced by an Actions policy in the repository.
That workflow has read-only permission, runs the script from `main` and reads the commits only as data.

## Alternatives
| Alternative | Why not |
|---|---|
| `pull_request` | The pull request could change its own rule |
| Rule on the commit message in GitHub | Only available on the Enterprise plan |
| Keep GitHub's default policy | It blocks `pull_request_target`, and the required check never started |

## Consequences
- Renaming the file or its job requires changing the policy and the required checks as well.
- A change to `scripts/rules.sh` only takes effect after the merge.
- CI cannot see the text that GitHub adds on squash. Hence `scripts/rules.sh merge`.
