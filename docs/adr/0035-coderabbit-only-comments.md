# 35. CodeRabbit only comments

**Status:** accepted, 2026-12-31. A trial. The file was written without access to the site of CodeRabbit: it was **not
validated** against the schema, nor compared with the current documentation. Both have to be done before the merge.

## Context
CodeRabbit reviews pull requests and is free for open source. It is a GitHub app that, by default, also writes in the
description, sets a status on the commit and offers to commit fixes. Here, a person merges ([ADR 6](0006-a-person-merges.md)),
the text of a pull request is checked, and co-authorship and AI attribution are not accepted.

## Decision
- **`.coderabbit.yaml` leaves only comments,** in Brazilian Portuguese. They are an exception to English as the language of
  the project, and nothing of them goes into the code.
- **What writes, commits or can block is off, option by option,** even where off is believed to be the default: the
  description and the title, fixes, statuses, approvals, requests for changes and pre-merge checks. So are labels,
  reviewers and decoration.
- **It is never a required check.** `main` does not wait for it.
- **The maintainer installs the app,** after the merge.

## Alternatives
| Alternative | Why not |
|---|---|
| The default options | It would write in the description and set a status on the commit |
| Pre-merge checks as warnings | They judge the title and the description, which `scripts/rules.sh` already checks |
| Wait for access to the site before writing the file | The maintainer can validate it before the merge, without opening the network of the sandbox |

## Consequences
- **Commands typed by a person may still work.** No known option turns off those such as `@coderabbitai summary`, which
  writes in the description, or the ones that ask for a commit. If a commit has co-authorship, the `rules` check refuses it.
- **The app keeps the permissions it asks for when installed,** and the file cannot reduce them.
- **The file may be read from the branch of the pull request.** If so, a pull request can change it for itself, and a branch
  without the file gets the default options.
- **A comment can block a merge if `main` requires conversations to be resolved.** That is a setting of GitHub, to be
  checked before installing the app.
- An option with a wrong name may be ignored without a warning, and its default would apply.
- It worked if, in the first pull request after the installation, there are only comments, in Portuguese.
- To undo it, uninstall the app and then remove the file. In the other order, the default options would apply in between.
