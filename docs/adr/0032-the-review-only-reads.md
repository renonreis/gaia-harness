# 32. The review only reads

**Status:** accepted, 2026-12-30. Replaces the part of
[ADR 18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md) that gives the reviewer a terminal and the packages, and
that lets a finding be proved by running it. The rest of it stays.

## Context
The reviewer had a terminal, and its instructions asked it to run tests and to break code, after the checks had already
passed in a clean sandbox. Recorded reviews had a median of 16 turns, and up to 25.

## Decision
- **The reviewer gets `Read`, `Grep` and `Glob`, in both answers.** It can find who calls what changed, and cannot run
  or build anything. They are named one by one because some builds of Claude Code leave the last two out by default.
- **The packages are not installed in its sandbox,** and it does not get the advice about commands there.
- **It is told which lock files changed.** They are not in the difference, and it cannot ask Git.
- **A new finding is read in the code or is a doubt.** Only the first may stop the change, if it is serious and was not
  withdrawn with a reason. The code still decides that.
- **An earlier review that says `ran` keeps its worth.** Without it, a change that was stopped could pass, or
  something about security could become public.
- **Taste and hypothetical cases outside the request do not block.** The instructions say so.

## Alternatives
| Alternative | Why not |
|---|---|
| Keep the terminal and ask for fewer commands | The text would be the only limit, and the checks already ran |
| Keep the packages, to read their code | Each review would wait for an installation, mostly to read the project itself |
| Rewrite the earlier reviews without `ran` | They are the record of what was found, and how |

## Consequences
- What only shows up when something runs, such as a race or how a package behaves, is at most a doubt. The checks and the
  person are what is left to catch it.
- The reviewer cannot read the code of a package, or see the content of a binary file that it cannot open.
- The new instructions need the trial that ADR 18 asks for, with defects that the reviewer has not seen. It was not
  done when this was written.
- It worked if real reviews show no `Bash` and take a median of fewer than 16 turns.
- To undo it, revert the change or use `scripts/version.sh rollback`. The earlier version reads the new reviews.
