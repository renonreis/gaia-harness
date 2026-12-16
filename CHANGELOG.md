# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- `gaia serve` shows the board of a repository at http://127.0.0.1:7070/, in the six columns Backlog, Queue, Needs you, Running, Review and Done, and follows it live. A card opens in place with its last steps; Details opens the drawer, with each phase, who holds the card and what it cost. The page is built in `web/` and carried inside the binary.
- From the panel a card can be written down, released, tried again and removed. Each write carries the token the page was served with, and a browser that names another origin is refused.
- `gaia serve` runs a worker beside the panel, so a card released there runs. When a `gaia worker` already runs in the repository, the panel only shows what it does.
- A new card waits in the backlog; `gaia task release` puts it in the queue and `gaia task hold` takes it back while no worker has taken it. `gaia task add --release` skips the backlog.
- A new card has a title of its own. In the panel, New card has a Title field, one line and required, above the description. On the command line, `gaia task add --title "<title>" "<description>"` does the same, and the description may be left out. The title is kept as written, with no translation, and the board, the branch and the commits show it as before. Without `--title`, the first line is still the title. The title and the description go through the same guard, and a title of more than one line is refused (see spec 0002).
- `gaia task remove` only marks a card: it keeps its runs and logs, `gaia task list --removed` shows it and `gaia task restore` brings it back.
- On a `deep` card, what the reviewer wants changed goes back to the session that wrote the code, up to `review.max_rounds` times. The change is then verified and reviewed again. A blocker that is left ends the card as `review_failed`; requested changes that are left show in the pull request.
- `gaia task add | list | show | retry | remove | sync` keep a queue of cards in `.gaia/gaia.db`.
- `gaia worker` takes cards out of the queue, `queue.max_parallel` at a time, each in a worktree of its own from the latest `land.base`, and opens a pull request for each with `gh`. Cards follow their pull requests to `done` or `rejected`. `--until-empty` ends with the queue.
- `gaia run`, `gaia worker` and `gaia eval` run at a low priority, with the agent and the checks they start, so the machine stays usable.
- `land.language` is the language of the description of a pull request, `en` or `pt`, also written `pt-br`. Titles stay in English.
- `[[routing.rules]]` choose the depth of a card by its labels, the files it names and its length.
- A daily ceiling, `max_daily_usd` in `~/.gaia/config.toml`, $20 by default: once the last 24 hours reach it, over every repository, the worker starts no card.
- At the usage limit of the account a card goes back to the queue and the worker waits for it to open again. A `gaia run` ends as `limited`, which is not counted as a failure.
- `gaia run` takes a task through the phases of the JSM workflow, each a skill in a session of its own, on the model `[routing.models]` names, ending in a commit of its own. `--depth`, or `routing.default_depth`, picks them: `quick` develops, verifies and documents; `standard` also writes a spec with numbered criteria and a test for each; `deep` adds scope, audit, a review by another model and sync.
- A phase changes only its own files. What belongs to another is refused, or undone, and shows in the log.
- What fails goes back to the session that wrote the code, with the `/debug` skill: a check, or a verification that saw the program misbehave.
- The status of the spec follows the card up to `Accepted`, and criteria no test names are reported.
- The text for the pull request is kept beside the run log, in `.pr.md`.
- `budget.max_cost_usd` takes a table with a ceiling for each depth. One number still works for all.
- `sandbox.web_search` lets the phases that design search the web. It is off by default.
- `gaia eval` runs each case at the depth it names, and its report has what each phase cost.
- The agent and the checks run in a sandbox on macOS: they write only in the worktree, read nothing else of the home but toolchains, see no secret from the environment and reach no network. `[sandbox]` in `gaia.toml` opens folders and hosts. Where there is no sandbox Gaia refuses to run unless `agent.sandbox` is off.
- Guards. A card with a secret is refused, and one that gives the agent orders waits for `--accept-flagged-task`. Each tool call is decided by `gaia hook`. A change to a protected path is undone and a secret in the diff is never committed. What was barred is in the run log and in the trace.
- `agent.timeout_minutes` and `agent.idle_minutes` stop a call that takes too long or goes silent; the first also limits each check. Ctrl-C stops the agent and the checks with everything they started. In `gaia worker` and `gaia serve` the first Ctrl-C lets the cards that run end, and the second stops them.
- `gaia eval <suite>` runs frozen cases with the real runtime and grades them with acceptance tests the agent never saw and the list of protected files. It prints a scorecard, keeps the log and patch of each run in `.gaia/evals/`, and exits with 1 on a regression against the suite's baseline. `--repeat`, `--case`, `--max-cost-usd`, `--max-total-usd` and `--save-baseline` shape the run.
- `gaia eval <suite> --list` prints the cases of a suite, one per line with its id, kind, difficulty and depth, and runs none. It calls no runtime, spends nothing and writes no report. `--case` narrows the list, and a suite that does not load is still an error.
- `gaia scorecard` sums up the runs recorded in `.gaia/runs/`.
- Each run can be sent as an OpenTelemetry trace to the collector in `telemetry.otlp_endpoint` or `GAIA_OTLP_ENDPOINT`. `gaia trace <log>` sends a past run.
- `packaging/observability/`: a Docker Compose file with the collector, which removes secrets a second time, and Langfuse.
- `gaia run --max-cost-usd` overrides the cost ceiling for one run.
- The run log records when each model turn, tool call and check ran.
- `gaia run "<task>"` runs one task in a git worktree on a branch of its own: it gives the agent the repository's rules and a map of its files, runs the checks from `gaia.toml`, sends compressed errors back to the same session when one fails, and commits once they pass. `--base` picks the starting revision and `--max-attempts` the number of tries.
- `gaia index` builds the map of the repository in `.gaia/`, reading only the files that changed.
- Every run writes a JSONL log to `.gaia/runs/` with attempts, turns, cost, tokens, tool calls and check results, with secrets removed.
- `gaia config` validates `gaia.toml` and prints it with every default filled in.
- The JSM workflow skills, vendored at a pinned commit, with a script to copy and compare them.
- The `textkit` fixture with seven tasks, each with an acceptance test and a reference solution, and a baseline of three runs of each.

### Fixed

- The test that checks the priority of a run also passes inside the macOS sandbox. It reads the value with `perl` when `ps` cannot run there.
