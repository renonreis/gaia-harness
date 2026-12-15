# Gaia

An orchestrator that turns a task card into a verified pull request. It runs a coding agent headless in an isolated git worktree, one workflow phase per call, checks the result with the repository's own commands and opens a pull request for a person to approve.

The plan, with every decision and milestone, is `docs/plan.md`. Read the milestone you are working on before changing code. Current state: M0 (foundation) is done; `gaia config` is the only command.

## Commands

| What | Command |
|---|---|
| Format | `cargo fmt` |
| Build | `cargo build` |
| Lint | `cargo clippy --all-targets -- -D warnings` |
| Test | `cargo test` |
| Test, with the slow fixture proof | `cargo test -- --include-ignored` |
| Validate the config | `cargo run -- config` |

A change is done when format, build, lint and test all pass. These are the `checks` in `gaia.toml`.

## Layout

| Path | What lives there |
|---|---|
| `src/` | The `gaia` crate. `lib.rs` exports the modules, `main.rs` is the command line |
| `tests/` | Integration tests |
| `gaia.toml` | Gaia's configuration for this repository |
| `fixtures/textkit/` | A small Rust project the factory is tested on. Not part of the `gaia` crate |
| `fixtures/textkit-tasks/` | Tasks of known difficulty for the fixture, with acceptance tests and reference solutions |
| `.claude/skills/`, `.claude/agents/` | The JSM workflow skills, vendored. See "Vendored skills" |
| `third_party/jsm-skills/` | License and pinned commit of the vendored skills |
| `docs/plan.md` | The build plan |
| `docs/spikes/` | Experiments and what they found |
| `docs/specs/`, `docs/reviews/` | Written by the workflow skills. See "File ownership" |

## Conventions

- Rust, stable toolchain, edition 2024. Errors with `anyhow` at the edges; no `unwrap` outside tests.
- A module starts with a `//!` comment that says what it is for. Comments explain why, not what.
- Test names are sentences that state the behavior: `the_reviewer_cannot_share_the_developer_model`.
- Config structs reject unknown keys (`deny_unknown_fields`). A new key gets a default, a validation rule when it has a limit, and a test.
- No placeholder commands or stub modules. A command exists when it works.
- New dependencies need a reason in the commit message. The fixture takes none.
- Code, comments, commit messages and this file are in English. `README.md` and the documents under `docs/` are in Portuguese.
- Commits are small: one logical change, building and passing the checks.

## File ownership

Each workflow skill writes only its own files. Gaia enforces this on the diff of each phase.

| Path | Owner |
|---|---|
| `docs/scope/` | `/scope` |
| `docs/specs/` | `/architect` writes the content, `/develop` and `/test` move the status |
| `AGENTS.md`, `CLAUDE.md` | `/audit`, kept current by `/sync` |
| `docs/reviews/` | `/check` |
| Source and tests | `/develop`, `/test`, `/debug` |
| `CHANGELOG.md`, pull request text | `/document` |

## Protected paths

No agent changes these inside a task; a person does, in a commit of their own:

- `gaia.toml`
- `.github/**`
- `evals/**`

## Fixture

- `fixtures/textkit/` has bugs planted on purpose (`wrap` counts bytes, `stats` miscounts lines, the command line panics on bad arguments). They are what the tasks ask an agent to fix. Do not fix them in the fixture.
- A new task needs an `acceptance/` and a `solution/` overlay and an entry in `tasks.toml`. `cargo test --test fixture -- --include-ignored` must pass.

## Vendored skills

- `.claude/skills/` and `.claude/agents/` are copied from `JavaScript-Mastery-Pro/skills` (MIT) at the commit in `third_party/jsm-skills/COMMIT`.
- `scripts/vendor-skills.sh --check` shows how the copy differs from that commit. Run it before and after editing a skill, and say in the commit what changed and why.
- The skills were written for a person at the keyboard. Run headless they need the factory preamble in `docs/spikes/m0-headless-runtime.md`, or they stop to ask.
