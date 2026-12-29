# 27. An API key only when asked, in that run

**Status:** accepted, 2026-12-29. Adds to [ADR 4](0004-subscription-by-default.md), which stays: the subscription is still
the default.

## Context
The sandbox gave whatever the Keychain item had to Claude Code as a subscription token, so an API key did not work. A key
charges real money for each use.

## Decision
- **The start of the secret says what it is.** `sk-ant-oat` is a subscription token and goes as `CLAUDE_CODE_OAUTH_TOKEN`.
  Anything else is a key and goes as `ANTHROPIC_API_KEY`. Only one of them is set.
- **`GAIA_KEYCHAIN=<item>` is how the person asks,** in each run. A key in the default item or in `GAIA_TOKEN_FILE` was
  not asked for, so the run stops with an error before the model is called.
- **`GAIA_TOKEN_FILE` still comes before `GAIA_KEYCHAIN`,** as before.
- **The texts are the same for both:** "cost at API prices" and "usage limit". The record does not say which one was used.

## Alternatives
| Alternative | Why not |
|---|---|
| Recognize a key by its prefix | Console keys do not all start the same way, such as `sk-ant-api` and `sk-ant-usr-` |
| Use a key wherever it is found | It would charge without the person asking |

## Consequences
- Running a task again without the variable goes back to the subscription, even if it started with a key.
- Someone who exports the variable asks for every run. The runbook says not to.
- Without the macOS Keychain, there is no way to use a key yet.
- Asking for permission when the subscription runs out is still only planned, in ADR 4.
