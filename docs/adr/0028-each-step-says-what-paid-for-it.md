# 28. Each step says what paid for it

**Status:** accepted, 2026-12-29. Replaces the part of [ADR 27](0027-api-key-only-when-asked.md) that keeps the same texts
for the cost and does not record what was used. The rest of it stays.

## Context
A run uses the subscription or, when asked, an API key. The texts did not tell a charge from an estimate.

## Decision
- **The layer says it.** `sandbox/lib.sh` adds `subscription` or `api_key` to the file `paid-by` of the run, just before it
  hands over the secret. If it cannot write there, the agent does not start. The agent cannot reach that file, and the
  secret is never in it.
- **Each step keeps it,** in the column `paid_by`. A step that was interrupted gets it from the file.
- **Without a value, it is unknown.** That is so for the steps from before this, and nothing guesses them.
- **A charge, an estimate and an unknown amount are never added together.** Tokens still are.
- **The number of the format stays 2.** The column is added when it is missing.
- **The pull request still shows no cost.** What is published is hard to take back.

## Alternatives
| Alternative | Why not |
|---|---|
| Look at `GAIA_KEYCHAIN` | The item may hold a subscription token, and `GAIA_TOKEN_FILE` comes before it |
| A new number for the format | The previous version would refuse the record, and a rollback would lose it |

## Consequences
- After a rollback, the previous version opens the record. The steps it writes are unknown.
- A review uses the agent twice. If the secret changes between the two, the step is unknown, and `gaia review` shows each.
