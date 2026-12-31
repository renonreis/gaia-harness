# 41. The state folder is only for its owner

**Status:** accepted, 2026-12-31. Written after the change, from the code and the documents.

## Context
`~/.local/state/gaia` has the record, the logs, the worktrees and the files that the images are built from. An earlier version left
them with access for other users of the computer. What led to the change was not recorded.

## Decision
- **What `gaia` creates there is only for the owner,** from the start: folders with mode 700 and files with 600.
- **Every command first corrects what is already there,** `gaia status` included. It only takes the access of everyone else: the
  content and the permissions of the owner stay, and the links inside are not followed.
- **What cannot be corrected is named,** and the command goes on.
- **What Git creates in a worktree is corrected right after.** Until then, the folder above it keeps others out. The setting of Git
  that would change it also counts for the project itself.
- **Each `Dockerfile` makes its copy of the settings readable inside the image,** because the proxy and the agent run as other users.

## Alternatives
None was recorded.

## Consequences
- **Going back to a version from before this needs a manual step.** Its images do not open their settings, so its proxy does not
  start until the person opens those files again. The commands are in the
  [runbook](../runbook.md#go-back-to-the-previous-version), and were not tested with Docker.
- The next command of a newer version closes them again.
- A file of another user, such as after a `sudo`, gives a warning in every command until the person takes it back.
- Each command goes through the whole folder before it starts.
