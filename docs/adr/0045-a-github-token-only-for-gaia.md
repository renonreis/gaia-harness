# 45. A GitHub token only for `gaia`

**Status:** accepted, 2026-12-31. Replaces the part of [ADR 13](0013-few-dependencies-and-github-through-gh.md) that refused that `gaia`
keep a GitHub token, and the one about `GH_TOKEN`. The rest of it stays. Written after the change, from the code and the documents.

## Context
The login of the person in `gh` reaches everything that they can. In ADR 13, a restricted token could only come in `GH_TOKEN`, and having to
keep one was a reason against a library for GitHub.

## Decision
- **`gaia` reads a token restricted to the chosen repositories.** It looks in `GH_TOKEN` and `GITHUB_TOKEN`, then in the file named in
  `GAIA_GITHUB_TOKEN_FILE`, and then in the item `gaia-github` of the macOS Keychain.
- **The person creates and stores it.** `gaia` only reads it, and never writes it to an argument, a log, the record or a sandbox.
- **Only `gh` and the Git commands that reach GitHub get it,** in an environment variable. Every other program starts without it.
- **With it, Git goes over HTTPS,** even if `origin` uses SSH. The configuration of the person does not change.
- **Without it, the login of the person is used,** and `gaia` says so.
- **GitHub is still reached through `gh`.** A library would still be another dependency, as in ADR 13.

## Alternatives
None was recorded.

## Consequences
- With a token, `gaia` reaches only what the token does. Without one, it still acts with everything that the login can do.
- The token expires. `gaia` warns when 14 days or less are left, and the person changes it.
- Without the permission for workflows, GitHub refuses a change to `.github/workflows/`, and the person sends it. The
  [runbook](../runbook.md#the-github-token) has the permissions.
