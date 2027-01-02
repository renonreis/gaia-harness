# 49. Protected files may wait at the merge

**Status:** accepted, 2027-01-02

## Context
A change to a protected file waits for a yes before it is sent. Most of the questions that stop a task are about this. While it
waits, the base branch moves, and the pull request is born in conflict.

## Decision
- **A project may choose it,** with `ask_protected = "merge"` in `gaia.toml`. It is read from the base branch, so a task cannot turn it on
  for itself. Without it, everything waits before it is sent, as before.
- **Only for what the project lists in `protected`.** The fixed list in `src/guard.rs`, such as `.github/`, `gaia.toml` and `AGENTS.md`,
  still waits before it is sent. The search for secrets and the other rules do not change.
- **The pull request is marked at the top,** with the list of those files. In one that is already open, the mark goes before the commit:
  a failure between the two leaves nothing there without it.
- **A check holds the merge:** the job `protected`, in `rules.yml`, the only file with `pull_request_target`
  ([ADR 7](0007-pull-request-target-in-one-file.md)). It comes from the base branch, only reads, and runs nothing from the pull request.
- **The approval is the event of adding the label `protected-approved`,** and not the label being there. A new commit, an edit or another
  label runs the check again, which fails until the person removes the label and adds it again.
- **When only that check fails, the task ends and says so.** The agent is not called, because there is nothing to correct.
- **`gaia` never adds the label and never merges** ([ADR 6](0006-a-person-merges.md)).

## Alternatives
| Alternative | Why not |
|---|---|
| The check takes the label off after a new commit | It would need permission to write in the pull request |
| An edit or another label keeps the approval | The check would have to ask GitHub for the history of the labels, with more permissions |
| The same for the fixed list | Those files are the instructions and the limits of the next tasks, and the CI that would check them |

## Consequences
- **What is lost:** the code is on GitHub, and runs in CI, before the person looks at it. In a public repository, anyone sees it. A script that
  CI calls runs with what CI gives it, such as its secrets.
- Nothing holds the merge until the check is required on GitHub, which the maintainer does. Another project has to copy the job and the script.
- Anyone who can add labels can approve, and anyone who can edit the text can take the mark off. Only pull requests of `gaia` are marked.
- The approval is for the latest commit when the label is added. One sent right before it is approved too, even if nobody saw it.
- An earlier version of `gaia` refuses the option.
- It worked if a marked pull request opens without a question, and only passes with the label.
- To undo it, take out the option and the requirement of the check, and then revert the change.
