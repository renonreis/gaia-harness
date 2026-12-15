# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- `gaia eval <suite>` runs frozen cases with the real runtime and grades them with acceptance tests the agent never saw and the list of protected files. It prints a scorecard, keeps the log and patch of each run in `.gaia/evals/`, and exits with 1 on a regression against the suite's baseline. `--repeat`, `--case`, `--max-cost-usd`, `--max-total-usd` and `--save-baseline` shape the run.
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
