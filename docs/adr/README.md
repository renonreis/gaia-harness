# Decision records

One short record for each decision that would be expensive to undo. Records are not rewritten: when a decision
changes, a new record replaces the old one and says so.

| # | Decision |
|---|---|
| [1](0001-docker-behind-a-replaceable-layer.md) | Docker, behind a replaceable layer |
| [2](0002-nothing-mounted-only-the-diff-returns.md) | Nothing mounted from the host; only the diff returns |
| [3](0003-fixed-destination-gateway-for-crates-io.md) | Gateway with a fixed destination for crates.io |
| [4](0004-subscription-by-default.md) | Subscription by default |
| [5](0005-personal-configuration-outside-the-repository.md) | Personal configuration outside the repository |
| [6](0006-a-person-merges.md) | A person merges |
| [7](0007-pull-request-target-in-one-file.md) | `pull_request_target` in a single file |
| [8](0008-macos-check-does-not-block.md) | The macOS check does not block the merge |
| [9](0009-mit-or-apache-2.md) | MIT or Apache 2.0 |
| [10](0010-the-sandbox-layer-goes-inside-the-command.md) | The sandbox layer goes inside the command |
| [11](0011-the-record-decides-where-a-task-continues.md) | The record decides where a task continues |
| [12](0012-the-change-sets-the-risk.md) | The change sets the risk |
| [13](0013-few-dependencies-and-github-through-gh.md) | Few dependencies, and GitHub through `gh` |
| [14](0014-one-sqlite-record-for-every-project.md) | One SQLite record for every project |
| [15](0015-rust.md) | Rust |
| [16](0016-one-sandbox-image-per-kind-of-project.md) | One sandbox image per kind of project |
| [17](0017-an-adjustment-is-a-new-task-on-the-same-branch.md) | An adjustment is a new task on the same branch |
| [18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md) | A blind reviewer, whose proof the code weighs |
| [19](0019-a-review-may-go-over-the-limit-of-time.md) | A review may go over the limit of time, when the person asks |
| [20](0020-a-serious-finding-goes-back-to-the-author-once.md) | A serious finding goes back to the author, once |
| [21](0021-what-uses-up-the-round-of-the-author.md) | What uses up the round of the author |
| [22](0022-the-person-is-asked-once-about-what-was-theirs.md) | The person is asked, once, about what was theirs to decide |
| [23](0023-the-pull-request-shows-the-review-as-data.md) | The pull request shows the review, as data and without security |
| [24](0024-what-an-attempt-was-writing-is-a-place-to-start-from.md) | What an attempt was writing is a place to start from |
| [25](0025-without-time-or-disk-the-task-waits.md) | Without time or disk, the task waits |
| [26](0026-two-tasks-at-a-time-with-a-lock-each.md) | Two tasks at a time, with a lock each |
| [27](0027-api-key-only-when-asked.md) | An API key only when asked, in that run |
| [28](0028-each-step-says-what-paid-for-it.md) | Each step says what paid for it |
| [29](0029-a-queue-starts-approved-issues.md) | A queue starts approved issues, one at a time |
| [30](0030-the-queue-goes-on-with-started-tasks.md) | The queue goes on with started tasks |
| [31](0031-the-queue-remembers-the-usage-limit.md) | The queue remembers the usage limit |
| [32](0032-the-review-only-reads.md) | The review only reads |
| [33](0033-no-proof-that-a-new-test-fails.md) | No proof that a new test fails |
| [34](0034-settings-and-hooks-stay-out-of-the-sandbox.md) | Settings and hooks stay out of the sandbox |
| [35](0035-coderabbit-only-comments.md) | CodeRabbit only comments |
| [36](0036-images-change-after-ci-only-when-asked.md) | Images change after CI only when the person asked |
| [37](0037-without-the-api-the-queue-keeps-the-task.md) | Without the API, the queue keeps the task |
| [38](0038-each-stop-says-its-kind.md) | Each stop says its kind |
| [39](0039-how-long-logs-are-kept.md) | Old logs are compressed, and only the person deletes them |
| [40](0040-ci-tests-only-on-linux.md) | CI tests only on Linux (replaces 8) |
| [41](0041-the-state-folder-is-only-for-its-owner.md) | The state folder is only for its owner |
| [42](0042-a-daily-copy-of-the-record.md) | A daily copy of the record (replaces part of 14) |
| [43](0043-at-the-usage-limit-the-task-pauses.md) | At the usage limit, the task pauses (replaces part of 4) |
| [44](0044-the-operations-of-the-sandbox-layer.md) | The operations of the sandbox layer (replaces part of 1) |
| [45](0045-a-github-token-only-for-gaia.md) | A GitHub token only for `gaia` (replaces part of 13) |
| [46](0046-keys-stay-out-of-the-logs.md) | Keys with a known format stay out of the logs |
| [47](0047-a-yes-after-a-failed-round-sends-the-checked-code.md) | A yes after a failed round sends the checked code (replaces part of 22) |
| [48](0048-decisions-for-the-person-come-first.md) | Decisions for the person come first in the pull request (replaces part of 23) |
| [49](0049-protected-files-may-wait-at-the-merge.md) | Protected files may wait at the merge |
| [50](0050-a-task-that-looks-too-large-asks-first.md) | A task that looks too large asks first |

**Format:** context, decision, alternatives and consequences, in up to one page. Only list alternatives that were
really considered.
