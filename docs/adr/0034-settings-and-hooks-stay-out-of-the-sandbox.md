# 34. Settings and hooks stay out of the sandbox

**Status:** accepted, 2026-12-31

## Context
Claude Code runs in a sandbox that holds the model token, with `--setting-sources project`. That loads `CLAUDE.md`, and also
`.claude/settings.json` of the target repository. A hook there runs by itself, so one that nobody reviewed could read the
token. A change put on top of the copy, in a correction or in a review, can add these files too, before the person is
asked about protected paths. Claude Code also reads them again in the middle of a session.

## Decision
- **`.claude/settings*.json` and `.claude/hooks/`, in any folder, do not go into any sandbox,** neither from the project nor
  from its last releases. The change is compared with the same copy, so they do not look deleted.
- **Claude Code starts with `--settings` that win over the project.** They turn off hooks, empty each command that gets a
  key, and give back its value to every variable that the settings of the change name.
- **`--setting-sources project` stays,** and so does everything else in `.claude/`.
- **What a change adds is kept,** shown to the reviewer, even if Git ignores it, and sent only with permission.
- **The review does not load the settings that a change adds.** They would apply to their own review. Once they are whole in
  the difference, they are taken out of that sandbox, in any folder, and so is a `.claude` that is a link to a folder with
  settings. The reviewer is told. Scripts in `.claude/hooks/` stay to be read, and what `--settings` overrides stays too, as
  a second protection.
- **The agent that writes still loads them,** with hooks, commands and variables overridden. The rest, such as permissions,
  applies.
- **A change that writes over one of the project's own makes the task wait.** The agent did not see it, and could erase
  rules without knowing.

## Alternatives
| Alternative | Why not |
|---|---|
| Only leave the files out | A change that adds them would still have its hooks run |
| Only turn off the hooks | `apiKeyHelper` still ran, and so did a file named in `BASH_ENV` |
| `--setting-sources` without `project`, or `--restricted` | In the pinned version, both leave `CLAUDE.md` out. The second also refuses to run without asking for permission |
| Take the files of the change away while the agent writes, as in the review | The author could not correct them, and putting them back in a session makes Claude Code read them |

## Consequences
- A check that reads these files does not find the project's own in the sandbox.
- In the review, what a linked `.claude` has is not loaded from there, not even a `CLAUDE.md`. It can still be read.
- A task cannot edit settings or hooks that the project already has: the person does it.
- A new version of Claude Code may have another setting that runs a command. `sandbox/test.sh` has the ones known today, and
  has to be run when the version changes.
- Skills and agents of the project still go in.
- It worked if `sandbox/test.sh` passes, in Rust and web, and the hook leaves no trace. In a review, the
  settings are in the difference and not in the sandbox.
- To undo it, revert the change or use `scripts/version.sh rollback`. The earlier version does not delete the copies of
  projects with these files that this one made: remove them by hand, if they take too much space.
