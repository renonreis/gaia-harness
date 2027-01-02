# gaia

**English** · [Português (Brasil)](README.pt-BR.md)

A program that takes a task to a PR using a coding agent: the code controls the steps, the limits and the publishing;
the agent writes inside a [sandbox](sandbox/README.md); a person decides and merges.

This is the first version. It works on Rust and web projects hosted on GitHub, up to two tasks at a time.

## Use
Requires what the [sandbox](sandbox/README.md) requires, plus `git` 2.41 or newer and `gh`, logged in. In the
project folder:

```bash
gaia run 12                    # takes issue 12 to a pull request; run it again to continue
gaia queue                     # goes on with started tasks, then runs the new approved issues of the projects you listed
gaia status                    # every task; with a number, the details of one
gaia report                    # cost, time, stops, waits for you and pull requests of each project in the last 30 days
gaia answer 12 "keep the data" # answers a question that stopped the task
gaia answer 12 split           # ends a task that looks too large and shows its parts; `whole` goes on with it
gaia correct 12 "rename the flag to --quiet" --why "clearer for beginners" --apply
gaia stop                      # stops everything at work on this computer and keeps what was written
gaia cancel 12
gaia clean                     # lists the logs that may be deleted; only with --yes are they deleted
```

While the agent works, each thing it does is one line, with the time since the step began, such as
`1 min 12 s  Read src/main.rs`. What is in the files, what commands print and what the agent thinks are not shown.
A check has a line before it starts. While one runs, a sandbox is prepared, or `gaia` waits for CI or for the usage limit to
reset, a line every 30 seconds says for how long. The one about CI also counts the checks that passed, failed and are pending.

- **You approve an issue by adding the label `ready` to it.** If the text changes later, it needs the label again.
- **Give it a GitHub token restricted to your project.** Without one, it uses your own login, and says so. The
  [runbook](docs/runbook.md#the-github-token) explains how.
- **Another agent reviews the change before it is sent.** A serious and proved problem goes back to be corrected
  once, and makes the task wait for you if it stays. The review counts in the time limit, with the writing and the checks. It only starts with 6 minutes or more left. If there
  are fewer, or the time ends there, the checked code is kept, and running the task again continues from the review.
- **It uses your Claude subscription.** To pay for one run with an API key instead, ask for it: `GAIA_KEYCHAIN=<item> gaia run 12`.
  The [runbook](docs/runbook.md#use-an-api-key-in-one-run) explains how.
- **A task that looks too large asks before it writes.** When the plan estimates more than 400 changed lines, or your
  `split_above`, you choose: split it into the suggested parts, which you open as issues, or go on whole from the same
  contract. The [runbook](docs/runbook.md#a-task-stopped) explains both.
- **`gaia queue` does not wait for your answers:** it goes on to the next issue, and comes back to a task after you answer it. With 3 things
  waiting for you, such as open pull requests, it takes no new issue. See the [runbook](docs/runbook.md#the-queue).
- The task stops at a limit, and waits when a decision is yours or when time or disk ends. Nothing is merged.

### When the result needs an adjustment
`gaia correct <issue> "<what>" --why "<reason>" --apply` has it done in the open pull request: a new contract about the
adjustment alone, the same sandbox, comparison, checks and review, and one more commit. It starts from what the pull request has
on GitHub now, so commits from other people stay, and nothing is ever replaced. It needs the task to be waiting or done,
with no open question. It also accepts a task that failed because the settings in its change name the variable of your
token or API key. If the pull request was merged or closed, has conflicts, or changes in the meantime, `gaia` stops
and says why.

Each adjustment has the same limits of time, attempts and lines as the task, also the ones you lowered in its last `gaia run`,
counted from zero. An issue with adjustments can
use more in total than one without.

Without `--apply`, the correction is only recorded, for example after you changed it yourself.

### What it used
Every `gaia run` ends with the total time, tokens and their cost. It says if you pay about that (`Charged to an API key`)
or if it is only an estimate, with a subscription (`Estimate at API prices`). Both in one task appear apart, never added
together. A stage from before `gaia` recorded this is `Unknown`: it does not guess. The pull request shows no cost.

`gaia status <issue>` shows the same for each stage, with its turns, and each tool, command, MCP tool, skill and web search: how many times,
for how long, and how much it returned.

A stage that was interrupted, failed without a result or ran out of time shows what was known until then: the time that `gaia` measured, and the turns
and the tokens read, from each answer of the model. Its cost and the tokens it wrote are `unknown`, because Claude Code only says
them at the end. If `gaia` itself died, the last seconds are missing. A total without all the costs or all the tokens says so.

It also shows where the tokens of each stage went, for tasks already recorded too, and without calling the agent:

- **How much the context grew after each turn.** This is exact, from what Claude Code reports for each message. A turn is one
  answer of the model. If the context was made smaller, the drop appears.
- **The five commands that brought the most into it,** file reads included. This is an estimate, because Claude Code does not
  report tokens per tool: the growth after a turn is divided by the size of each answer, and includes what the agent wrote.
  Identical commands are added up, and only the first line of each is shown. Reads of different parts of a file are different
  commands, so the same file may appear more than once.

An agent started by the agent is left out: it has a context of its own. What is not known, such as what came after the last turn
of an interrupted stage, appears as `unknown`.

### How the checks and CI went
`gaia status <issue>` also shows each check of each step, and each wait for CI, with the time on the clock of this computer:

```
  Check cargo fmt --check: passed, started 2026-12-31 10:02:11, duration 1 s, exit code 0
  Check cargo test --locked: failed, started 2026-12-31 10:02:12, duration 48 s, exit code 101
    Failed tests:
    - tests::says_hello

Wait for CI: started 2026-12-31 10:09:40, duration 3 min 20 s
```

The names of the tests that failed are read from what `cargo test`, Vitest and Playwright print. If they cannot be read, or not all of
them, `gaia` says `unknown`. So is anything else that was not recorded, such as in a task from before `gaia` recorded this, or the duration
of a wait for CI that was cut. None of it changes the result of a check or goes to GitHub. The
[runbook](docs/runbook.md#see-how-the-checks-and-ci-went) says how to read it.

### What it used of this computer
`gaia status <issue>` also shows, for each step, the CPU time, the peak memory and the disk of every sandbox and of its proxy, and
of all of them together. With them you can see if tasks fit side by side:

```
Sandboxes, all together: CPU 3 min 20 s, peak memory 2,310 MB, disk 1,204 MB
  - agent: CPU 2 min 5 s, peak memory 2,300 MB, disk 804 MB
  - agent-proxy: CPU 0.4 s, peak memory 12 MB, disk 0 MB
Each check:
  - cargo test --locked: CPU 41.2 s, peak memory 1,480 MB, disk 400 MB
Commands of the agent, with the peak memory of its whole sandbox while each one ran:
  - 48 s, 2,300 MB: Bash cargo test --locked
  - 37 of less than 10 s: not measured
```

It is read from outside about once a second, so a shorter peak may be missed. What could not be read is `unknown`, never zero, and
`at least` marks a number that may be higher. Steps from before `gaia` measured this are `unknown` too. The numbers stay on this
computer: no issue, pull request or agent gets them. The [runbook](docs/runbook.md#see-what-a-task-used-of-this-computer) says how to
read them.

### How long the logs are kept
- **At the end of each `gaia run`,** the logs of all but the 20 newest runs are compressed with the `gzip` of the system, without
  losing anything. `gaia status <issue>` shows the same with them.
- **Nothing deletes a log by itself.** `gaia clean` lists the ones that may go, in every project: more than 3 years after the end of
  their run, and only of tasks that are done or cancelled. `gaia clean --yes` deletes them, with no way back.
- **The record, the changes and the reviews stay.** What came from a deleted log appears as `unknown`.

The [runbook](docs/runbook.md#old-logs) says how to read a compressed log.

### What each project used in a period
`gaia report --since 2026-12-01 --until 2026-12-31` shows, for each project, the cost, the time, how long its tasks waited for you,
why they stopped and their pull requests. Without dates, it is the last 30 days. It works from any folder and only reads the record:

```
o/r: 9 step(s) of 3 task(s)
  Charged to an API key, about: US$ 0.75.
  Estimate at API prices, with a subscription: US$ 6.40. Without the cost of 1 step(s).
  Agent: 52 min 7 s, and unknown in 1 step(s). Checks: 11 min 30 s
  Waited for you: 1 d 2 h 10 min (1 still going on, counted until now)
    - question (contract): 1 d 2 h 10 min (1 still going on, counted until now)
  Stops:
    - question (contract): 2
    - usage: 1
  Pull requests: 1
    - https://github.com/o/r/pull/10 (merge: 3f2a9c1e7b5d4806a1c2e3f4b5d6a7c8e9f01234 at 2026-12-20T14:03:11Z)
```

A charge, an estimate and a cost of unknown origin are never added together, and what was not recorded is `unknown`, never zero. Each
stop has the kind that `gaia status` shows, and each pull request the merge that `gaia` recorded, or `none seen`. A wait
for you goes from when the task stopped until your last missing answer, or until the next run that got somewhere. `gaia status <issue>`
shows each one of a task. Waits from before `gaia` recorded them are `unknown`. The
[runbook](docs/runbook.md#see-what-each-project-used-in-a-period) says what counts and what each reason means.

## Documentation

- **[Architecture](docs/architecture.md):** the parts, the flow, the security and the accepted risks.
- **[Decision records](docs/adr/README.md):** what was decided, and why.
- **[Runbook](docs/runbook.md):** install, roll back, clean up and unblock CI.

## Development
Requires `rustup`, which reads the Rust version from `rust-toolchain.toml`, and `cargo-deny`.

```bash
git config core.hooksPath .githooks                      # once per clone
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo deny --locked check
```

- **PRs:** one change per PR, squashed. The title follows Conventional Commits.
- **English is the official language.** Code, comments, program and commit messages, PR titles and descriptions, branch
  names, decision records and `AGENTS.md` are only in English. The other documents also have a Portuguese version, in
  `*.pt-BR.md`: change both in the same PR. CI warns when one is left behind, but does not check the language.
- **Co-authorship and AI attribution are not accepted** in commits, PR titles or PR descriptions. The hook warns
  first; CI checks again. The rules are in `scripts/rules.sh`. The name of a tool inside a path, such as
  `.claude/settings.json` or `CLAUDE.md`, is not attribution; in a link or a domain, it still is.
- **Before merging, run `scripts/rules.sh merge <number>`.** On squash, GitHub may add co-authors and record your
  account e-mail, and CI would only see that afterwards. To avoid it, turn on "Keep my email addresses private" on
  GitHub and use the `noreply` address in your commits.
- **Tests stay away from your login.** `tests/isolated/run.sh` runs each one with a temporary home. `gh` and the Keychain
  are replaced, and a test that calls them fails. `git` refuses the network, but that alone does not fail the test.
- `unsafe` code is forbidden.

## Versions
```bash
scripts/version.sh install    # tests and builds the current commit, checks it, saves it and activates it
scripts/version.sh rollback   # reactivates the previous version
scripts/version.sh list
```

They are kept in `~/.local/share/gaia/versions`, and the active command is a link in `~/.local/bin/gaia`. Rolling
back does not depend on `gaia`: it works even if the new version does not start.

CI tests only on Linux for now, because the macOS machines of GitHub were often too slow. That is why `install` runs the
tests on this computer; if they fail, the current version stays in use.

Each `install` adds a line to `~/.local/state/gaia/installs.log` with how long it took, also when it fails. The
[runbook](docs/runbook.md#compare-how-long-installations-take) says how to read it.

## Configuration
[This page](docs/configuration.md) has every option, with its default and an example to copy.

- **The project,** in `gaia.toml`. It is read from the base branch, so a task cannot change its own rules.
- **You,** in `~/.config/gaia/`, outside this repository. Without that folder, everything works with neutral defaults.
  - **`config.toml`:** your options, such as the model, the limits and the domains you allow.
  - **`preferences.md`:** what you have already decided, whatever the project. The agent that plans follows it and does
    not ask again.
  - **`golden-paths/`:** one file per stack, such as `rust.md`. The agent gets only the ones the project uses.

## License
[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your choice (`MIT OR Apache-2.0`).
