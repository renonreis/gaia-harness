# 4. Subscription by default

**Status:** accepted, 2026-12-26

## Context
Claude Code accepts a subscription token or an API key, which is charged per use.

## Decision
The sandbox uses the subscription token. The cost in dollars that Claude Code reports is recorded as an estimate,
not as an invoice.

**Planned:** using the API when the subscription runs out, only with the person's permission, asked every time.
Without an answer, the task stays paused.

## Alternatives
| Alternative | Why not |
|---|---|
| Switch to the API automatically when the subscription runs out | It spends real money without the person knowing |

The reason for starting with the subscription instead of the API was not recorded.

## Consequences
- The subscription limit is reported as a whole percentage, so small tasks may not change it. It has to be measured
  over a batch of tasks.
- Today, when the subscription runs out, the task fails.
