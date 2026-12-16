# Review: `gaia eval --list`

**Date**: 2026-12-16
**Scope**: `git diff 085095c955f0c957a4636d3638f55ddc97385b47` (`src/main.rs`, `src/eval/suite.rs`, `tests/eval.rs`), read against `docs/specs/0001-gaia-eval-list.md`
**Reviewer model**: Opus 5.5 (the author ran on Sonnet)
**Tests**: configured (`cargo test`, unit and integration)

**Verdict**: Approve with nits

## Summary

The change adds `--list` to `gaia eval` as the spec designed it: an early branch in `src/main.rs` that loads the suite, picks the cases with `Suite::select` and writes `listing(...)` to stdout with `write_all`. It never reaches `git::repo_root`, `load_config`, `Report::load` or `eval::run`. The code is small and clear, and every criterion from AC-1 to AC-11 has a test that names it. I found no blockers and no majors, only two small nits you may take or leave.

## Acceptance criteria

| AC | Where | Test |
|---|---|---|
| AC-1 | `src/main.rs` `list_cases` | `list_prints_one_aligned_line_per_case_in_the_order_of_the_manifest` |
| AC-2 | `src/eval/suite.rs` `listing`, `Kind::name`, `Difficulty::name` | `a_listing_aligns_its_columns_to_the_cases_it_prints`, `kinds_and_difficulties_are_named_as_the_manifest_writes_them` |
| AC-3 | `Suite::select` | `selected_cases_come_once_each_in_the_order_of_the_manifest`, `list_prints_only_the_named_cases_once_each_in_the_order_of_the_manifest` |
| AC-4 | `Suite::select` checks every id with `Suite::case` first | `list_with_an_unknown_case_prints_nothing_and_exits_with_1` |
| AC-5, AC-6 | branch returns before anything that runs, writes or reads the baseline | `list_calls_no_runtime_writes_nothing_and_reads_neither_baseline_nor_config` |
| AC-7 | same `Suite::load` error as a run | `list_of_a_suite_that_does_not_load_gives_the_error_a_run_gives` (compares stderr with a real run) |
| AC-8 | `conflicts_with_all` on the clap field | `list_refuses_the_options_that_only_a_run_has` |
| AC-9 | no `git::repo_root` on the list path | `list_works_outside_a_git_repository` |
| AC-10 | `run_eval` and `eval::run` unchanged | existing `tests/eval.rs` tests untouched |
| AC-11 | doc comment on the field and on the command | `the_help_of_eval_says_that_list_runs_no_case` |

## Blockers

None.

## Major

None.

## Minor

None.

## Nits

### ⚪ Column widths count bytes, not characters, `src/eval/suite.rs:196`

`field.len()` is the length in bytes, and `format!("{a:id$}")` pads by characters. A case id with a character outside ASCII would get a column a little too wide. Ids in `tasks.toml` are slugs today, so nothing shows this now. If you want it exact, `field.chars().count()` matches what the padding counts.

### ⚪ A closed pipe ends as an error line, `src/main.rs:346`

`write_all` with `?` turns a closed pipe into `gaia: Broken pipe (os error 32)` on stderr and exit 1, instead of a panic. That is what the spec asked for, and with a list this short a reader like `head -1` rarely closes the pipe before the write ends. You may leave it; a person piping a very large suite might see that line.

## What is good

* `select` checks every id before filtering, so the first unknown id is the error and nothing is printed (AC-4), and the filter keeps the manifest order and drops repeats without extra code.
* The AC-7 test compares the stderr of `--list` with the stderr of a real run on the same broken suite, which proves "the same error" literally.
* The AC-6 test puts a broken `baseline.json` beside the suite and checks the ledger folder in `GAIA_HOME` is never created.
* Names, `//!` and doc comments follow `AGENTS.md`; no `unwrap` outside tests.

## Assumptions

* The skill would ask which model reviews; the task already fixed it (this review, on another model than the author), so no subagent was started.
* I read the diff and the tests and did not run the commands again: the factory runs build, lint and test after every change, and this phase changes no code.
