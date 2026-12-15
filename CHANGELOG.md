# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- `gaia run "<task>"` runs one task in a git worktree on a branch of its own: it gives the agent the repository's rules and a map of its files, runs the checks from `gaia.toml`, sends compressed errors back to the same session when one fails, and commits once they pass. `--base` picks the starting revision and `--max-attempts` the number of tries.
- `gaia index` builds the map of the repository in `.gaia/`, reading only the files that changed.
- Every run writes a JSONL log to `.gaia/runs/` with attempts, turns, cost, tokens, tool calls and check results, with secrets removed.
- `gaia config` validates `gaia.toml` and prints it with every default filled in.
- The JSM workflow skills, vendored at a pinned commit, with a script to copy and compare them.
- The `textkit` fixture with seven tasks, each with an acceptance test and a reference solution.
