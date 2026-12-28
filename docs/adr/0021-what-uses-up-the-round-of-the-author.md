# 21. What uses up the round of the author

**Status:** accepted, 2026-12-28

## Context
[Record 20](0020-a-serious-finding-goes-back-to-the-author-once.md) gives the author one round to correct what the review
found. It does not say what happens to that round when it is cut short, and each try uses the subscription.

## Decision
The round is used when the agent got to the end of it, well or badly: it handed in a change, reached a limit of its own
such as lines or disk of the sandbox, ended without an answer, refused, or left the token of the model in the change.

It is not used, and continues later, when something around the agent cut it: the time of the task, a crash, the
subscription, the network, Docker, or no free disk on this computer.

## Alternatives
| Alternative | Why not |
|---|---|
| Any end uses the round | A full disk would throw away the only correction, and blame the author |
| Only a finished change uses it | An agent that always refuses would be paid for in every `gaia run` |

## Consequences
- A round cut by time starts again only if the task still has time, as after a lower `--minutes`. It pays for the author
  again.
