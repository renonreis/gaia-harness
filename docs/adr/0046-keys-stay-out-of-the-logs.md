# 46. Keys with a known format stay out of the logs

**Status:** accepted, 2026-12-31

## Context
The texts of a pull request were already searched for keys with a known format, and refused. The logs of a run only lost the token of
the model. A key that the agent, a check or an installation printed stayed in them, for years ([record 39](0039-how-long-logs-are-kept.md)).

## Decision
- **Everything goes through the search before it reaches the disk,** in memory, without a temporary file. `rules.sh redact` uses
  the same list of formats as `rules.sh secrets`, which refuses what it already did.
- **A marker says the kind of the key,** such as `[removed: AWS key]`. A private key goes whole, from its first line to its last. Without
  the last one, it goes up to what no longer looks like a key.
- **In the events, each text is searched apart, as what it means.** Each line stays valid JSON, a key after a `\n` is found, and a line
  without keys does not change.
- **Only a private key goes from one text to the next,** when each of its lines is a text of the same list. One marker takes the place
  of all of them, so the list gets shorter. Another list or another field is never taken as the rest of it.
- **In a list, something may come before each line of the key:** up to four signs and numbers, with or without spaces, as in `12: `,
  `3 | ` or `> `. What comes before the first line stays. In a single text, without the last line of the key, this is not recognized
  before a header or a short line, and the key ends there.
- **If the search fails, a line says so in the place of the rest,** and the task goes on. `gaia status` shows `unknown` for the tools and
  the context of events that are not all there.
- **Logs that already exist stay as they are.**

## Alternatives
| Alternative | Why not |
|---|---|
| Search the log after it is written | The key would be on the disk until then, and stay there if `gaia` died |
| Stop the task when the search fails | A log is not worth the work of a task |
| A second list of formats, in Rust | The two would grow apart |

## Consequences
- What was replaced does not come back, not even with a rollback. The sizes in `gaia status` count the marker, not the key.
- What `rules.sh secrets` does not recognize stays: another format, or a key right after a letter, a digit or `_`, as in text that was
  escaped twice.
- A private key that is split between events, objects or lists only loses the part with its first line.
- Without its last line, a private key also takes the short words right after it that could be its end, in a text or in a list. In a
  list, that includes a word after a sign or a number, such as `- done`, and a text with only those, such as a date.
- The record, requests, changes, reviews, `installs.log` and what the scripts in `sandbox/` write are not covered.
