# Architecture

**English** · [Português (Brasil)](architecture.pt-BR.md)

A short [arc42](https://arc42.org) description of what exists today. What does not exist yet is marked **planned**.
The reasons behind the main choices are in the [decision records](adr/README.md); day-to-day operation is in the
[runbook](runbook.md).

## Goal
Take a task to a pull request with a coding agent, keeping three things out of the agent's hands: the limits, the
checks and the publishing.

| Quality | What it means here |
|---|---|
| Isolation | The agent cannot read the host's files or reach the network beyond a short list |
| Verifiable results | The checks run away from the agent, in a clean sandbox |
| Easy to undo | A bad version goes back with one command |
| No personal data | Everything works without a personal configuration |

## Limits
- The sandbox needs Docker 28 or newer. It runs Linux containers; the tools around it run on macOS and Linux.
- The agent is Claude Code, in a pinned version. Tasks are Rust or web projects: there is one image for
  each, and the project's files choose it. See [ADR 16](adr/0016-one-sandbox-image-per-kind-of-project.md).
- Up to two tasks at a time, each in its own terminal ([record 26](adr/0026-two-tasks-at-a-time-with-a-lock-each.md)). One may be the [queue](adr/0029-a-queue-starts-approved-issues.md).
  Issues and pull requests are on GitHub, through the `gh` command.

## Context
C4 level 1: who and what the project talks to.

```mermaid
flowchart TB
  person(["<b>Person</b><br/>Approves, answers and merges"])
  gaia["<b>gaia-harness</b><br/>Takes an issue to a pull request,<br/>with an agent in isolation"]
  github["<b>GitHub</b><br/>Issues, code, pull requests and CI"]
  model["<b>Model API</b><br/>api.anthropic.com"]
  crates["<b>crates.io or npm</b><br/>Packages"]
  person -->|"runs a task, answers questions"| gaia
  person -->|"marks issues as ready, merges"| github
  gaia -->|"reads the issue, opens the pull request"| github
  gaia -->|"agent requests"| model
  gaia -->|"downloads, read-only"| crates
```

## Parts
C4 level 2: what runs, and where.

```mermaid
flowchart TB
  person(["<b>Person</b>"])
  subgraph host["Host computer"]
    cli["<b>gaia</b><br/>Rust"]
    record[("<b>Record and logs</b><br/>~/.local/state/gaia")]
    worktree["<b>Worktree</b><br/>one per task"]
    layer["<b>Sandbox layer</b><br/>Bash, inside the binary"]
  end
  subgraph docker["Docker"]
    agent["<b>Agent sandbox</b><br/>Claude Code, with the token"]
    diff["<b>Diff sandbox</b><br/>git, no network"]
    checks["<b>Checks sandbox</b><br/>no token"]
    review["<b>Review sandbox</b><br/>Claude Code, with the token"]
  end
  github["<b>GitHub</b>"]
  outside["<b>Model API and packages</b>"]
  person --> cli
  cli --- record
  cli --> layer
  layer -->|"copy of the project"| agent
  agent -->|"changed files"| diff
  diff -->|"change, as text"| worktree
  layer -->|"original and change"| checks
  layer -->|"original and change"| review
  worktree -->|"push"| github
  agent -->|"proxy"| outside
  checks -->|"proxy, packages only"| outside
  review -->|"proxy"| outside
```

| Part | Where | Role |
|---|---|---|
| Task | `src/task.rs` | Picks up the issue, goes through the stages and records how each one ended |
| Queue | `src/queue.rs` | Goes on with a started task, or picks the next approved issue of the listed projects if fewer than 3 things wait for the person. It gives no time and does not ask. See [ADR 29](adr/0029-a-queue-starts-approved-issues.md) and [ADR 30](adr/0030-the-queue-goes-on-with-started-tasks.md). Without the API, it keeps the task and stops: [ADR 37](adr/0037-without-the-api-the-queue-keeps-the-task.md). It starts nothing before a usage limit comes back, also after a stop: [ADR 31](adr/0031-the-queue-remembers-the-usage-limit.md) |
| Stages | `src/plan.rs`, `src/write.rs`, `src/publish.rs` | Contract; code and checks; pull request and CI |
| Adjustment | `src/adjust.rs` | Starts a task from a pull request that is already open, and adds a commit to it |
| Review | `src/review.rs` | The blind reviewer: its sandbox, its two answers and what may stop a change. [`gaia review`](runbook.md#try-the-reviewer-alone) runs it alone. See [ADR 18](adr/0018-a-blind-reviewer-whose-proof-the-code-weighs.md) and [ADR 32](adr/0032-the-review-only-reads.md) |
| Review in the pull request | `src/public.rs` | What of a review becomes public, and how its texts are made harmless |
| Instructions | `stages/` | What the agent reads in each stage |
| Contract checks | `src/stage.rs` | Compares what was promised with what was written |
| Guards | `src/guard.rs` | Texts, secrets, protected paths and risk. Writes the logs of a run, [without the keys that it knows](#what-stays-out-of-the-logs) |
| Record | `src/record.rs` | One SQLite file for every project: tasks, with the limits that the person lowered and how many times each was cut, attempts, the [kind of each stop](#the-kind-of-a-stop), cost and what paid for it, the usage limit that each attempt reached and when it comes back, what its sandboxes used of this computer, [each check and each wait for CI](#how-the-checks-and-ci-are-recorded), [each wait for the person](#how-the-waits-for-the-person-are-recorded), questions, corrections, the merge of each pull request and what each review found (see [what was delivered](#what-was-delivered)). It also makes and checks a [copy of itself](#copies-of-the-record) |
| Usage | `src/usage.rs` | Time, turns, tokens, cost and tools of each stage, from what Claude Code reports. For one that was cut, see [below](#what-a-cut-step-used). A charge and an estimate are never added together. From the events already recorded, also how much the context grew after each turn, which is exact, and an estimate of what each command brought into it. There, an image weighs by its pixels, and is `unknown` without them |
| Report | `src/report.rs` | Cost, time, waits for the person, stops and pull requests of each project in a period, only from the record. Each stop has its [kind](#the-kind-of-a-stop), and one from before the kinds keeps the name of its outcome. It does not interpret the texts of the reasons, and does not ask GitHub about a merge. See [how to read it](runbook.md#see-what-each-project-used-in-a-period) |
| Failed tests | `src/checks.rs` | Reads the names of the tests that failed from what a check printed |
| Measures | `src/measure.rs` | CPU, memory and disk of each sandbox and proxy, of each check and of each long command of the agent. See [how it is measured](#what-a-step-uses-of-this-computer) |
| Retention | `src/keep.rs` | Copies of the project and of the record, worktrees, and the locks of what is at work. Compresses old logs, and deletes them only when the person asks. See [how long logs are kept](#how-long-logs-are-kept) |
| Permissions | `src/private.rs` | Keeps the state folder only for its owner. See [Security](#security) |
| GitHub login | `src/login.rs` | Gives the restricted token to `gh` and to the Git commands that reach GitHub, and to nothing else. See [ADR 45](adr/0045-a-github-token-only-for-gaia.md) |
| Sandbox driver | `src/layer.rs`, `src/agent.rs` | Calls the layer, limits the time and follows the agent |
| Progress | `src/progress.rs` | Shows each tool that the agent uses, and its target, while it works. For checks, preparations and waits, says every 30 seconds how long they have taken, from a thread that never holds them. While there is work, every message goes out through a thread for each output, so one that nobody reads does not hold the task. At the end, 5 seconds in which it takes nothing discard the rest |
| Sandbox layer | `sandbox/lib.sh` | Ten operations: `create`, `limits`, `copy_in`, `run_in`, `get_diff`, `disk`, `host_disk`, `measure`, `fits`, `destroy`. The only file that knows Docker. See [ADR 44](adr/0044-the-operations-of-the-sandbox-layer.md) |
| Escape tests | `sandbox/test.sh`, `sandbox/agent-escape.sh` | Prove the isolation, by script and with a real agent |
| Versions | `scripts/version.sh` | Installs, saves and rolls back. Adds how long each installation took to `~/.local/state/gaia/installs.log`, a text file apart from the record, which never changes how the installation ends. See [how to read it](runbook.md#compare-how-long-installations-take) |
| Commit and PR rules | `scripts/rules.sh` | Used by `gaia`, by the Git hook and by CI |
| CI | `.github/workflows/` | `ci.yml` tests the code and warns about a document that changed without its pair; `rules.yml` checks titles, texts and commits, and the approval of [protected files](#protected-files-at-the-merge) |
| CodeRabbit | `.coderabbit.yaml` | **Planned:** an external service that only comments on pull requests, once the maintainer installs its app. See [ADR 35](adr/0035-coderabbit-only-comments.md) |

## Flow of a task
1. **Issue.** It has to be marked as ready by the person and not edited afterwards. The approved text goes to the record.
   With a secret in its title or text, the task does not start or go on, and the message does not repeat it.
2. **Plan.** The agent reads a copy of the project and writes the contract. Whatever it changes is thrown away. A
   decision becomes a question, and the task waits for the answer, when it goes against the issue, changes how
   something else looks or behaves, or is expensive to undo. The others are written in the contract. The documents that
   have to change are shown by name. The agent knows the limit of changed lines. When it estimates that the task
   does not fit, the contract says so and suggests how to split it; this is only a warning, and the task goes on.
   Apart from that limit, an estimate above `split_above` makes the task ask, once and before any other question, if it
   should be split or go on whole. Whole, it goes on from the same contract. Split, it ends with the suggested parts, which
   the person opens as issues. See [ADR 50](adr/0050-a-task-that-looks-too-large-asks-first.md).
   A contract that comes out wrong goes back to the agent once. The attempts are counted from the record, so running it
   again gives no more of them, and an answer to a question of the contract starts the count again.
3. **Write.** In a new sandbox, with the packages of a pnpm project already installed, the agent writes the code, the
   tests and the documents. It runs only the checks related to the change, one heavy command at a time, and is not asked
   to show that a new test can fail. See [ADR 33](adr/0033-no-proof-that-a-new-test-fails.md). The changed files go to a
   second sandbox, with no network, which returns the change as text.
4. **Check.** The change is compared with the contract. If it does not match, it goes back to the agent at once, and
   the attempt counts. If it does, a third sandbox, without the token and without the model, installs the packages
   again and runs all of the project's checks. Only this run counts; the pull request only names the test of each
   criterion, as the agent reported it. A secret in the change, or in the title or text of the pull request, is also
   wrong. What is wrong goes back to the agent, up to the limit of attempts.
5. **Review.** Another agent, in a new sandbox, looks for what the checks do not see. It only reads and
   searches: it has no terminal, and the packages are not installed. See [ADR 32](adr/0032-the-review-only-reads.md). It
   sees the change before it sees what the author says. The difference it gets has at most 110,000 bytes, without the
   content of lock files and of binary files. A larger one is never cut: the reviewer is not called, and the task waits
   with the checked code kept, to be split. A serious finding with proof goes back to the author once
   for each task, and what changes is compared, checked and reviewed again, by a reviewer that does not know about it. If
   one is still there, the task waits for the person, before anything is sent. One about security waits at once: the
   author writes the texts that become public. If the correction does not pass or has no time, the checked code is kept. The
   review of a task does not start with less than 6 minutes left, counted before its sandbox is prepared: the task waits, as when the
   time ends during it. The reviewer is told how many minutes it has once the sandbox is ready. See
   [ADR 20](adr/0020-a-serious-finding-goes-back-to-the-author-once.md). The rest is shown in the terminal and in `gaia
   status`, and does not stop the task. The review is only good for the exact content that it saw: anything else is reviewed again before the push. What
   stopped a content keeps stopping it for the whole task, even if the author hands it in again with another text.
   A review that worked and found something that stops the change ends as `findings`, and one that broke, as `error`.
   If the change passes and decides something that belonged to the person, the task asks before anything is sent. See
   [ADR 22](adr/0022-the-person-is-asked-once-about-what-was-theirs.md). If the author's round for what the person wants
   instead fails, or hands in the same content, a yes to each refused decision sends the checked code, without an agent. See
   [ADR 47](adr/0047-a-yes-after-a-failed-round-sends-the-checked-code.md).
6. **Publish.** Code computes the risk and refuses secrets and AI attribution, in the title, which is also
   the commit message, and in the text. If there are protected files, it waits for the person, or marks the pull request, if the project
   chose to be asked [at the merge](#protected-files-at-the-merge). Then it commits,
   pushes and opens the pull request, with hooks turned off.
   What the agent decided on its own comes at the top of the text, after the summary and the line that closes the issue
   and before the risk, so that the person reads it first. Before it, in the same section, come the decisions for the
   person that only the review found and nobody asked about. Without either, that section is left out. In an adjustment,
   all this is in its own section. See [ADR 48](adr/0048-decisions-for-the-person-come-first.md).
   The text ends with the rest of what the review of that content found. If a part is about security, neither place shows
   anything of the review, and the terminal says so. See [ADR 23](adr/0023-the-pull-request-shows-the-review-as-data.md).
   The two places show at most 20 items together, and the end counts the rest.
   GitHub accepts 65,536 characters in the text. Near that, the new review
   shows fewer items, and what the pull request already had stays whole. If the text still does not fit, the task waits
   before any commit is sent.
7. **CI.** If the pull request has conflicts with its base, CI does not start: instead of waiting for it, the task waits
   for the person and says which files conflict, when Git finds them here too. `gaia` does not solve them. One failure may go back to the agent once, and what changes is checked and reviewed again. If only a visual check fails, it goes to the person instead: whether
   an image should change is not for the agent to say. The message has the images that changed and the new ones. The agent
   does not get the log of that check when something else fails too, and no correction after CI may change an image, unless
   the person answered with `--images`. By the end of the name, in upper or lower case, these count as images: `.png`,
   `.apng`, `.jpg`, `.jpeg`, `.webp`, `.gif`, `.svg`, `.avif`, `.bmp`, `.ico`, `.tif`, `.tiff`, `.heic`, `.heif` and `.jxl`.
   See [ADR 36](adr/0036-images-change-after-ci-only-when-asked.md). A visual check
   that was skipped also waits for the person, and the message names it too when another one failed. Before the agent is called for a failure, also when its correction was cut
   and goes on, in the writing or in its review, `gaia` checks that the latest commit of the branch on GitHub is the one it
   sent. If it is not, the correction could not be sent: CI is looked at again, and if it did not pass, the task waits and
   the message says how to ask for the correction on top of those commits, with an adjustment. If CI passes with them,
   nothing changes. If those commits leave the branch and CI still fails, a correction that had passed the checks goes
   on from its review. One that did not pass the checks is never sent: each `gaia run` only looks at CI again, without
   the agent, and ends the task if it passed. A pull request without any check does not pass by waiting: the task waits
   for the person, unless
   `allow_no_ci_checks` in `gaia.toml` says that the project has no CI. If `gh pr checks` fails, or its answer cannot be read,
   the task fails, and the next `gaia run` looks again. If only the approval of
   [protected files](#protected-files-at-the-merge) is missing, the task ends and says so, without the agent. Then the
   person reviews and merges. The next `gaia run`, of that issue or of another one, sees the merge and ends the task, and
   so does the queue. The one of that issue sees it before it looks at the issue. A merge during the wait for CI ends the
   task at once, without the agent.
8. **More work on the same issue.** With the pull request merged or closed, `gaia run` compares the title and the text of
   the issue, if it is open, with the ones in the record. If they changed and the person approved them again, a new task
   starts from the current base branch, on another branch, and the earlier one stays in the record as done. Without the
   approval, it asks for it. With the same text, nothing starts.

**What the sandbox has of Git.** The files of the base commit and, for the checks that compare with what was published,
the ones of the last release of each family of tags, such as `v` or `@me/pkg@`. The sandbox makes a new repository with
them: one commit for each release, with its tag, and one for the base. The rest of the history, the messages, the
remotes, the hooks, the configuration and the credentials stay out. The difference is made in another sandbox, from the
files alone, so nothing the agent does to that repository leaves it. The tags come from the server to `refs/gaia/tags`
and do not touch yours.

**Work that was cut.** While the agent writes, the difference is copied to this computer once a minute. If the
usage limit is reached, `gaia` dies or something such as Docker or the network fails, and also if time or disk ends, the next attempt starts from the last copy. It is
only a place to start from: the result goes through the contract, the checks and the review as always. A copy with the
token of the model is not kept, and one that does not apply anymore is put aside. What the agent hands in is searched
the same way before it gets to the folder of the run, whole. The reasons are in [ADR
24](adr/0024-what-an-attempt-was-writing-is-a-place-to-start-from.md).

**Stop.** `gaia stop` (`src/stop.rs`) holds a lock while it works. Each `gaia` at work looks at it, makes a last copy if the
agent is writing, destroys its sandboxes and ends as `interrupted`; the attempt does not count, but its time does. What is being
sent is finished first. One that does not end in 1 minute is forced to, and keeps the copy it had. Nothing new starts meanwhile, and after 2 minutes `gaia stop` fails and says what is still at work.
The file of each place says how far its `gaia` got, for what the record does not know: a start, an adjustment not recorded yet or a review.
It also says when the task is over and only the cleanup is left: that `gaia` is still forced to end, but its message says how the task ended.
It also has the CPUs and memory that this `gaia` started with: they stay the same until it ends, and a second one counts on them.

**Adjustment.** With `gaia correct --apply`, what the person asks for becomes a new task on the same branch, from the
latest commit of the pull request, and goes through the stages 2 to 7. The contract and the difference are about the
adjustment alone, and the limits below count from zero for each one. One that looks too large asks too, and splitting it ends only the
adjustment: it is `done`, and the pull request stays open and takes another one. Publishing adds a commit and a section to the text
of the pull request, and stops if the branch changed in the meantime. In that section, the decisions of the
adjustment come after its summary and before its risk. The contracts of the earlier adjustments go along
only if their commits are in the branch, also after a rebase. The commit that is being sent is kept in
`refs/gaia/sending/`, in your clone, until it is known that it got there or was refused: after a push that only seemed
to fail, the message says that the work may be there. The project's rules come from the last commit that
the pull request shares with its base. The reasons are in [ADR
17](adr/0017-an-adjustment-is-a-new-task-on-the-same-branch.md).

| Limit | Default | When it is reached |
|---|---|---|
| Time of agent, checks and review | 45 minutes | The sandboxes are destroyed and the task waits, with the last copy of the work. Before the pull request, each `gaia run` of the person gives up to 15 more minutes, or up to 10 only for the review if that is what was missing. A review needs 6 minutes to start, also in the extra time. Nothing gives time by itself. See [ADR 19](adr/0019-a-review-may-go-over-the-limit-of-time.md) and [ADR 25](adr/0025-without-time-or-disk-the-task-waits.md) |
| Attempts | 3 | The task stops, with what was still wrong |
| Wrong contracts | 2, counted from the record, since the last answer to a question of the contract | The task waits, and running it again does not call the agent. `--restart`, or the issue changed and approved again, gives new attempts. With a pull request open, another adjustment does |
| Changed lines | 750, without lock files | The task stops |
| Lines that the plan estimates | 400, or what `split_above` says in `config.toml` | The task waits before any code is written, and only the answer `whole` lets it go on. An estimate that is missing, or too high without at least two parts, is a wrong contract |
| Disk | 5 GB for each sandbox, or what `GAIA_DISK` says, in MB, which is what the agent is told, and 10 GB free on this computer, or 20 to start a second task | A sandbox over the limit stops the task, except the one of a copy, which only loses the copy. With less than that free on this computer, the task waits, with the last copy of the work, and does not call the agent before there is space. With no answer about a sandbox for 30 seconds, it stops, and running it again continues from the same stage |
| CPUs and memory | 4 CPUs and 6 GB for each sandbox, in Rust and web projects, or what `config.toml` says | A command over the memory is killed. Zero, an invalid value or more CPUs or memory than Docker has is refused before the sandbox is created, and the message says what to change: `config.toml` in `gaia`, and the variables `GAIA_*` in the scripts of `sandbox/`. A second task only starts if it fits next to the first, counted with the memory that the first started with |
| Memory for the difference | 256 MB, next to the sandbox of the agent | The task fails with the reason, and the next `gaia run` goes on from the last copy. If it was a copy, only the copy is lost |
| Size of the change | 20 MB | The task stops, before the change reaches this computer |
| Difference that the reviewer gets | 110,000 bytes, without the content of lock files and of binary files | The task waits, with the checked code kept, and says to split it. Running it again measures it again, without the agent. `gaia review` has the same maximum |
| What the agent prints | 100 MB | The task stops, except in the review |
| Correction after CI | 1 | The task waits for the person |
| Correction after the review | 1, and none for security | The task waits for the person, with the checked code kept. Being cut by time, or by something around the agent such as a change of the model, does not use it. See [ADR 21](adr/0021-what-uses-up-the-round-of-the-author.md) |
| What the person answers about a decision | 1 | The same, and what was there before is only sent after a yes to each decision that was refused |
| Usage of the subscription or API key | - | The task pauses and continues when the limit resets, from what was already written. After `gaia stop`, the queue still waits for the limit of the subscription. See [ADR 43](adr/0043-at-the-usage-limit-the-task-pauses.md) |

With a pull request already open, reaching a limit makes the task wait instead: what is on GitHub is for the person to
continue. A limit reached in the review, such as the disk of its sandbox or what the agent prints, also makes the task wait, with the
checked code kept: the next `gaia run` repeats only the review. A worktree where the person changed something is never replaced or removed without `--force`. A file that Git
ignores counts too, but not a folder that is ignored as a whole, such as `target/`, or by its content, such as
`build/*`. In the second case, Git may keep nothing there but one `.gitkeep`: with anything else, the files count.

| State | Meaning |
|---|---|
| `running` or `interrupted` | In progress, or stopped by `gaia stop`, with a last copy made then, or `gaia` died in the middle, with a copy up to about a minute old. `gaia run` continues, and so does the queue, unless `gaia` died twice in it |
| `waiting` | A question, also about the size, a permission or something only the person can solve, such as no time, no disk, two wrong contracts, a difference too large to review, a limit reached in the review or a pull request closed without a merge |
| `paused` | The usage limit of the subscription or API key was reached |
| `failed` | Something around the agent failed, such as the network. `gaia run` tries the stage again. In the queue, a failure of Docker, GitHub or the server of the project, or an agent that could not reach the API, leaves the task `interrupted` and stops the queue. If it failed because the settings in its change name the variable of the token or API key, trying again fails the same way: with a pull request open, `gaia correct --apply` accepts it |
| `stopped` | A limit was reached. `gaia run` starts over |
| `done` or `cancelled` | Pull request open with CI passing, or with only the approval of protected files missing, or without checks in a project that allows it, already merged, or closed without a merge and followed by a new task; or given up, or ended to be split |

**Planned:** publishing after the merge. More than one agent on the same task
will also be possible, but only when the person asks for it or accepts a suggestion. The default stays at one.

### Protected files at the merge
With `ask_protected = "merge"` in `gaia.toml`, the files that the project lists in `protected` do not stop a task before it is sent. See
[ADR 49](adr/0049-protected-files-may-wait-at-the-merge.md), and the [runbook](runbook.md#protected-files-at-the-merge) for how to turn it on.

- **The fixed list of `src/guard.rs` still waits before it is sent,** and so does everything without the option.
- **The mark** is a comment that nobody sees and the list of the files, at the top of the text of the pull request. An adjustment adds its
  files to the list. In a pull request that is already open, the mark goes before the commit.
- **The check** is the job `protected` of `rules.yml`, with `scripts/rules.sh protected`. It comes from the base branch, only reads, and
  runs nothing from the pull request. In a marked one, it only passes in the run started by adding the label `protected-approved`. Any other event, such as
  a new commit, an edit or another label, runs it again and it fails, even with the label still there.
- **It does not count as CI for `gaia`.** If no other check shows up, the pull request is one without checks, approved or not.
  If it is the only one that GitHub requires, the others count too.
- **`gaia` never adds the label and never merges.**

### The kind of a stop
Next to its text, each stop has a kind, in the task and in the attempt that it ended, so that they can be counted. It decides
nothing: how a task goes on still comes from its state and from the outcome of its attempts. See [ADR
38](adr/0038-each-stop-says-its-kind.md).

| Kind | What stopped it |
|---|---|
| `time` | The limit of time |
| `disk` | The disk of a sandbox or of this computer |
| `limit` | Another limit: changed lines, size of the change, what the agent prints, difference that the reviewer gets |
| `usage` | The usage limit of the subscription or of the API key |
| `gate` | The contract, the checks of the project or a rule of `gaia` did not pass, also when the attempts ran out |
| `ci` | CI did not pass, did not end or did not start. A conflict is `other` |
| `finding` | What the review found |
| `question` | A question or a permission without an answer, or with one that does not let the change go |
| `refusal` | The model refused, or its token was in the change |
| `interrupted` | `gaia stop`, or `gaia` died |
| `error` | The agent, or something around it, failed |
| `other` | Anything else, such as commits of someone else, a closed pull request or a task given up |

An attempt that did not pass has a kind even if the task went on after it. A stop between two attempts, such as one in CI, is
only in the task. The task keeps only the kind of its latest stop, and loses it when it goes on, so the kind of an earlier stop
between two attempts is not known anymore. What an earlier version recorded has no kind.

## What a cut step used
Claude Code gives its numbers in the last event. An agent that is cut never gets there, so `src/agent.rs` keeps what is known on the
way, and the record gets it with each answer of the model and at least once a second:

- **Time:** measured by `gaia`, from the start of the agent. If `gaia` dies, the last seconds are missing.
- **Turns and tokens read:** added up from the answers. One comes in several events, and counts once.
- **Tokens written and cost:** `unknown`. The events may have less than all of the first, and nothing of the second.
- **What was not said is `unknown`, never zero,** and a total with something missing says so.

The final numbers, when they come, take the place of all these. In a review, which uses the agent twice, the step is the sum of
both, except the cost if the two were paid in different ways: it is `unknown`. What the queue decides with, such as the reading of the usage limit, is still only recorded when the agent ends.

## What was delivered
The record says which tasks were merged and what their reviews found, so that both can be counted across tasks. `gaia report`
shows the merge of each pull request. No command counts the findings yet.

- **The merge** is in the columns `merge_commit` and `merged_at` of the task, in UTC. Only an answer of GitHub that says
  `MERGED` writes them. An adjustment has the same pull request as the task before it, so both get the same merge: count pull
  requests, not tasks.
- **When it is seen:** each `gaia run` asks GitHub about every recorded pull request without a known merge, one at a time. The
  queue also does it when it starts and, while it works or waits, at most once every 10 minutes. `gaia cancel` asks about its
  own. If `gaia` died after it opened the pull request and before it saved the address, they look for it by the branch. It
  only counts if it was merged and its last commit is the one that `gaia` sent. What cannot be read is said, and does not get in the way. `gaia status` never asks.
- **What it changes:** the task ends as `done`. One that was `cancelled` or `stopped` before stays so, and only keeps the merge.
  One that another `gaia` is working on is left to it.
- **A pull request closed without a merge** makes a `done` task wait, each time that it is closed, even if the worktree is
  already gone. Merged after that, the task ends as `done`.
- **What a review found** is in the table `findings`, one row for each finding: its number, file, line, severity, proof, the
  security mark and what was done with it. The task and the run come from its step. The column `findings` of the step says how
  many there are, also when there are none. What a finding says is only in `review.json`.
- **What was done with it** is the last thing: `sent back` to the author, `stopped` the task, or only `reported`, as one that
  the reviewer withdrew. One sent back whose correction does not pass, and then stops the task, is `stopped`.
- **What is not known** stays so. A task from an earlier version has `merge_watched` as 0, and `gaia status` shows its merge as
  `unknown` until GitHub confirms one. A review without a value in the column `findings` is not known either.
- **The number of the format** did not change: an earlier version opens the record after a rollback, and ignores all of this.
  `gaia review`, which has no task, does not write it.

## How the checks and CI are recorded
- **A check** has its command, result, start, duration and exit code. If it did not pass, the names of the tests that failed are read from its
  output. Only the exit code decides the result: reading the names comes after it, and cannot change it.
- **A check whose sandbox ended first** is recorded as cut, with its start and duration, and without an exit code or names: it has no
  result.
- **The output belongs to the project, so it is not trusted.** The names count only if they match the number that the runner gives, in a report with
  its beginning and its end. An output of 1 MB or more may have lost its beginning. In any other case, the names are `unknown`.
- **A wait for CI** is recorded when it starts and gets its duration when it ends, whatever the result. One that was cut stays without a
  duration, which is `unknown`.
- **They are in tables of their own,** `check_details` and `ci_waits`. An earlier version writes the table `checks` without the names of its columns, so
  that one may not get another. The number of the format did not change: an earlier version still reads and writes the record, and ignores the
  new tables.
- **It stays here.** Only `gaia status <issue>` shows it.

## How the waits for the person are recorded
- **What is a wait:** a task that ends up `waiting`, `failed` or `stopped`, or a question at the terminal, which does not stop the task. `gaia stop`, a
  crash, the usage limit, CI at work and the queue are not waits for the person. CI that did not pass is.
- **What is kept:** the reason, which is the [kind of the stop](#the-kind-of-a-stop) with the kinds of its questions, as in
  `question (protected)`, the start and the end.
- **When it ends:** with the last answer that was missing, with the next run that got somewhere, or when the task is given up, started over,
  adjusted or seen as merged. A run gets somewhere when an attempt or a wait for CI starts. One that stops before that, for the same reason, leaves
  the same wait going on. A no about security still waits, because the task cannot go on without a yes.
- **It is written together with the state,** in `save`, `answer` and `save_merge` of `src/record.rs`, so a crash never leaves one without
  the other. It decides nothing.
- **It is in a table of its own,** `person_waits`, and in two columns of the task. The number of the format did not change: an earlier version
  still opens the record, and ignores all of it.
- **What is not known** stays so. `waits_seen` says how this version left the task. If an earlier version changed it after that, or started it,
  its waits are `unknown` until this version goes on with it, and one that was going on has an `unknown` end. So none that ended seems to go on.
- **It stays here.** Only `gaia report` and `gaia status <issue>` show it.

## What a step uses of this computer
While a step works, the operation `measure` asks Docker, through its socket on this computer, what each sandbox of that run
and its proxy use, once a second and also right before and after each check. Nothing runs inside a sandbox for this, so nothing counts
against its limits. The disk of a sandbox is the number that the check of its limit already gets.

- **CPU** is time: 4 CPUs in use for one second are 4 seconds. **Memory** is the highest reading, without the files that Linux only
  keeps in memory while nobody needs the space. The one of the whole step is the most that its sandboxes had at the same time.
- **A check** has its sandbox for itself, so the CPU and the memory measured while it runs are its own. The disk is not:
  it is the one of the whole work folder of the sandbox, with what was there before the check.
- **A command of the agent** gets the peak of its whole sandbox, only if it took 10 seconds or more and no other command of the agent ran at the same
  time. The rest is `not measured`: there is no reliable link. One that runs in the background is known to start and not to end, so it
  counts until the agent ends: it is never a short one, and the next ones did not run alone. What a line leaves running with `&` is
  not seen, and only counts in the peak of the next ones.
- **It never decides anything.** The readings come from a process and a thread that nothing waits for. When one is asked for at
  a certain moment, it is waited for up to 1 second, and not again until Docker answers. What was not read is `unknown`. After 5 seconds
  without a reading, or with a sandbox that was never read, the numbers say `at least`. So does the CPU of the sandboxes of the difference
  and of the copies, and the total with them: the layer destroys them by itself, without a last reading.
- **It is kept** every 5 seconds and at the end, as JSON in the column `measures` of the step, so a crash loses little. The number of the format of the record
  did not change: an earlier version ignores the column. `gaia review`, which has no task, writes `measures.json` next to its logs.
- **It stays here.** Only `gaia status` shows it. It is not in what an agent gets, in a commit or in what goes to GitHub.

## Which sites were tried
All that leaves a sandbox goes through its proxy, whose log is lost with it. Just before the proxy is removed, `sandbox/lib.sh` adds to
`sites.log`, in the folder of the run, a line for each site: sandbox, `allowed` or `refused`, how many times, and the name with the port.

- **However the step ends:** also by a limit, by `gaia stop` or if `gaia` dies, because it is a part of destroying the sandbox.
- **It delays no limit.** The sandbox goes first, and only then is the log of its proxy read, for up to 5 seconds. Without it, a line says so.
- **Only the name.** A whole address may have anything in it. The packages of the gateway and the test that the layer makes are not there.
- **The agent chooses the names,** so a key may be in one. What has 8 characters in a row of the token or API key of the run, also in lower
  case or split by dots, goes, and so does any part of 20 characters or more. Then comes the [search of every log](#what-stays-out-of-the-logs).
  A key that was written in another way, in short pieces, is not recognized.
- **At most 1,000 sites** for each sandbox. The last line says how many more there were.
- **It stays here,** and it is a log: compressed and deleted as the others.

## How long logs are kept
A log is what an agent, a check or an installation printed: `events.jsonl`, `*.log`, `agent-errors.txt` and `measure-errors.txt`, in
the folder of a run. `sites.log` is one of them. See [ADR 39](adr/0039-how-long-logs-are-kept.md).

- **Compressed:** at the end of each `gaia run`, those of all but the 20 newest runs of all projects, with the `gzip` of the system. The
  original only goes after the compressed one was unpacked and compared with it. If that fails, the original stays, a line says why,
  and the task is not affected.
- **Read:** `src/keep.rs` gives a log to `gaia status` in either form.
- **Deleted:** only by `gaia clean --yes`, more than 3 years after the end of the run, if its task is done or cancelled, and so is any
  adjustment that continues it. `gaia clean` alone only lists.
- **At work:** both need the lock of the task, so they skip what another `gaia` is working on.
- **Never touched:** the record, the changes and the reviews. Tasks still read them.

## What stays out of the logs
Before a log is written, `rules.sh redact` replaces each key with a known format by a marker, such as `[removed: AWS key]`. The formats
are the ones that `rules.sh secrets` refuses in a pull request. See [ADR 46](adr/0046-keys-stay-out-of-the-logs.md).

- **Never on the disk:** the text goes from memory to the search, and only the search writes to the log.
- **The events stay valid JSON.** Each text in them is searched apart, and a line without a key does not change.
- **A private key goes whole,** with all its lines, also when each line is a text of the same list in an event. The list gets one
  marker in the place of all of them. There, a key without its last line also goes whole with something before each line: a space, a
  sign, a line number or a few of them, as in `12: `, `3 | ` or `> `.
- **If the search fails,** the log gets a line that says so in the place of the rest, and the task goes on. For events that are not all
  there, `gaia status` shows the tools and the context as `unknown`.
- **Not covered:** the record, requests, changes and reviews, `installs.log`, what the scripts in `sandbox/` write, except `sites.log`, and logs from before
  this. A key may still be there.

## Copies of the record
When a stage begins, and at each turn of a queue that waits, `gaia` copies the record to `backups/`, next to it, if the last copy is
from 24 hours ago or more. Without `gaia` in use there is no copy. The [runbook](runbook.md#go-back-to-a-copy-of-the-record) says how to go back to one.
The decision is in [ADR 42](adr/0042-a-daily-copy-of-the-record.md).

- **It is whole, even while another task writes.** SQLite writes, with `VACUUM INTO`, what the record had at one moment, from a
  connection that can only read. Nobody waits for it to write.
- **It only counts when it is good.** It is made as `gaia-unfinished.db`, checked, and only then gets its name, with the date in UTC.
- **The 7 newest stay.** Older ones are deleted only after a good copy, and only files with the exact name that `gaia` gives.
- **One at a time.** A lock in `backups/` makes two `gaia` at work make a single copy: the second does not wait.
- **A failure is only a warning.** The task goes on, and the next stage tries again.

## Security
The layers of protection, and what they do not cover, are in the [sandbox documentation](../sandbox/README.md).

- **The agent is not trusted.** Whatever comes out of its sandbox is data: it is never executed on the host.
  The lines about what it does lose control, escape and invisible characters, and those that change the direction of the
  text. Only the first line of a command is shown, and only the name of a tool that `gaia` does not know.
- **Settings and hooks of the project stay out of every sandbox.** `.claude/settings*.json` and `.claude/hooks/`, in any
  folder, are left out of the copy of the project and of its last releases. The change is compared with that same copy, so
  they never look deleted. Files that a change adds are kept, shown to the reviewer and sent only with permission.
  Its own review does not load the settings among them: they are in the difference, and `src/review.rs` takes them out of that
  sandbox. The agent that writes still loads them, with their hooks, commands and variables overridden. A change that
  writes over one that the project already has makes the task wait: the agent did not see it. See [ADR 34](adr/0034-settings-and-hooks-stay-out-of-the-sandbox.md).
- **The change is not trusted either.** It is applied by Git with hooks off, and the project's checks never run on the
  host. Git attributes are ignored too: they could run a filter from the person's configuration or hide a file from the
  comparison. The project's rules are read from the base branch, not from the change.
- **The pull request is not trusted.** The workflow that checks commits comes from `main`, not from the pull request.
  The one that looks for the approval of protected files is in the same file, and cannot write.
- **`main` is protected:** squashed pull requests only, up to date with `main`, with the required checks passing and
  no exceptions for administrators.
- **Secrets** stay in the macOS Keychain or in a file outside the repository. An API key is used only
  from the Keychain item that the person names in that run. See [ADR 27](adr/0027-api-key-only-when-asked.md).
  The layer writes which kind it handed over, never the secret, where the agent cannot reach. The record keeps it for each
  step. See [ADR 28](adr/0028-each-step-says-what-paid-for-it.md).
- **The state folder is only for its owner.** The record, the logs, the worktrees and everything else in
  `~/.local/state/gaia` are created without access for other users of this computer. Every command that uses the folder,
  `gaia status` included, first takes that access from what an earlier version left. It changes only permissions:
  the content stays, programs still run, and links are not followed. What cannot be corrected is named, and the command goes on.
  The files that Git creates in a worktree are corrected right after, and until then the folder above them already keeps others out.
  See [ADR 41](adr/0041-the-state-folder-is-only-for-its-owner.md).
- **The images open their own settings.** The files that they are built from are closed too, and the proxy and the agent run as other users.
  So each `Dockerfile` makes its copy readable inside the image. Nothing else about the isolation changes.

## Accepted risks

| Risk | Why it is accepted |
|---|---|
| The agent can read the model token or API key | Claude Code needs it. It only enters during the task, and the network is restricted. If in doubt, revoke it |
| Containers share the kernel with the Docker host | A virtual machine per sandbox would isolate more. See [ADR 1](adr/0001-docker-behind-a-replaceable-layer.md) |
| The proxy filters by name, and the model's domain is on shared servers | Low risk: in the tests, only another site of the same provider was reachable |
| A refusal by the model ends the run | Claude Code would switch to another model by itself. That is turned off, so the model on record is the one that answered |
| The disk limit is a check every second, not a wall | It is for accidents. A file hidden on purpose can fill the disk for a while, and so can a sandbox that gives no answer, for up to 30 seconds. The free space of this computer is checked apart, all the time. Docker needs more privileges to give a volume a fixed size |
| Without a GitHub token, `gaia` uses the person's login | It says so every time. The [runbook](runbook.md#the-github-token) explains how to restrict it |
| A dangerous change in an ordinary file comes out as medium risk | Paths do not explain intent. A person reads every pull request |
| With `ask_protected = "merge"`, the code is on GitHub and runs in CI before the person looks at it | Only a project that chooses it, and never for the fixed list. CI may give its secrets to a script that the change touches. See [ADR 49](adr/0049-protected-files-may-wait-at-the-merge.md) |
| Who can add labels can approve protected files, and who can edit the text of the pull request can take the mark off | They already have access to the repository. The agent has none, and `gaia` does neither |
| A file of the person inside a folder that Git ignores as a whole, such as `target/`, or by its content, such as `build/*`, is lost with the worktree | Builds fill these folders, and asking about each one would stop every task. A loose ignored file makes the task wait |
| A macOS-only bug can reach `main` | CI does not test on macOS for now; installing a version there does. See [ADR 40](adr/0040-ci-tests-only-on-linux.md) |
| Once installed, CodeRabbit may still write in a pull request or commit to its branch when a person types a command | No known option turns these commands off. What it does by itself is off, it is not a required check, and a person reads every pull request. See [ADR 35](adr/0035-coderabbit-only-comments.md) |
| The copies of the record are on the same disk as it | They are for a damaged or deleted record. Losing the disk loses the history; the code is on GitHub |

**Not proven:** large Rust projects within the default 6 GB of memory, or whose difference needs more than the 256 MB of
its sandbox, and the images on Intel or AMD.
