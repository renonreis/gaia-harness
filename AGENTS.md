# Gaia

An orchestrator that turns a task card into a verified pull request. It runs a coding agent headless in an isolated git worktree, one workflow phase per call, checks the result with the repository's own commands and opens a pull request for a person to approve.

The plan, with every decision and milestone, is `docs/plan.md`. Read the milestone you are working on before changing code. Current state: M6 is done. `gaia run` takes one task from a fresh worktree to a verified branch, through the workflow phases of its depth, each a session and a commit of its own, inside a sandbox and behind guards, and on a `deep` card a reviewer on another model can send it back; `gaia worker` does that for a queue of cards, several at a time, and opens a pull request for each; `gaia eval` measures it against a baseline. M7 is done: `gaia serve` shows the board of a repository in a browser on this machine, where a card can be written down, released from the backlog and followed to its pull request, and runs a worker beside it, so a card released there runs. M7b is done: a card that stops keeps its worktree, its sessions and where it stopped, and goes on from there when a person approves its spec or replies, from `gaia task approve`, `gaia task reply` or the panel; a `deep` card waits for its spec to be approved without holding a slot. M7c comes next: one session on one model per card, in place of the phases, the skills and the reviewer, as decided in `docs/plan.md` after the skills study. M8, the improvement loop, follows once enough real cases are collected.

## Commands

| What | Command |
|---|---|
| Format | `cargo fmt` |
| Build | `cargo build` |
| Lint | `cargo clippy --all-targets -- -D warnings` |
| Test | `cargo test` |
| Test, with the slow fixture proof | `cargo test -- --include-ignored` |
| Validate the config | `cargo run -- config` |
| Eval one task, with the real runtime | `cargo run -- eval fixtures/textkit-tasks --case <task id>` |
| List the cases of a suite, running none | `cargo run -- eval fixtures/textkit-tasks --list` |
| Eval the suite against its baseline | `cargo run -- eval fixtures/textkit-tasks --repeat 3 --max-total-usd 22` |
| Build the panel's page | `cd web && pnpm install --frozen-lockfile && pnpm build` |
| Check and test the page | `cd web && pnpm check && pnpm test` |
| Serve the panel | `cargo run -- serve`, then open http://127.0.0.1:7070/. It runs the cards released in this repository, which costs money |
| Work on the page with hot reload | `cargo run -- serve` and, beside it, `cd web && pnpm dev` |

A change is done when format, build, lint and test all pass. These are the `checks` in `gaia.toml`.

An eval calls Claude Code: it costs money (about $0.20 for a `quick` case, $1 for a `standard` one, $16 for the suite three times) and needs it logged in. Run one task when a change touches `src/run/`, `src/phase.rs`, `src/context.rs`, `src/runtime/`, `src/guard/` or `src/sandbox.rs`, and say in the commit which you ran. Run the whole suite when a change is meant to alter what the agent does. Record a new baseline (`--save-baseline`) only in a commit of its own that says why the old one no longer holds, never to make a regression go away.

## Layout

| Path | What lives there |
|---|---|
| `src/` | The `gaia` crate. `lib.rs` exports the modules, `main.rs` is the command line |
| `src/run/` | One task: `mod.rs` starts and sums it up, `card.rs` takes it through the phases: agent, guards, checks, correction, commit |
| `src/phase.rs` | The phases: which ones for each depth, the model, the files and the prompt of each |
| `src/skills.rs`, `build.rs` | The vendored skills, embedded in the binary and unpacked as the plugin `jsm` |
| `src/worker/` | The loop that takes cards out of the queue, runs them in threads and publishes them |
| `src/store.rs`, `src/factory.rs` | The queue of a repository; the daily ceiling and the ledger of the machine, in `~/.gaia/` |
| `src/routing.rs`, `src/land.rs` | The rules that choose a depth; the push and the pull request, behind the `Forge` trait |
| `src/queue.rs`, `src/intake.rs` | The commands `gaia task` and `gaia worker`, part of the command line; what the command line and the panel share to write a card or a reply |
| `src/spec.rs` | The spec of a card: its criteria, its status and which criteria a test names |
| `src/runtime/` | The `AgentRuntime` trait and the adapter for headless Claude Code |
| `src/workspace.rs`, `src/index.rs`, `src/context.rs` | Worktree, repository map and what the agent is told up front |
| `src/verify.rs`, `src/runlog.rs`, `src/redact.rs` | Checks and error compression, the JSONL run log, secret removal |
| `src/guard/` | The card, each tool call (`gaia hook`) and the diff, inspected |
| `src/sandbox.rs`, `src/proxy.rs` | What a task may touch, the macOS sandbox for the checks and the way out to listed hosts |
| `src/process.rs` | Child processes that stop with everything they started |
| `src/eval/`, `src/scorecard.rs` | The suite format, the graders, the report and its comparison, the totals |
| `src/trace.rs` | OpenTelemetry spans, built from a run log |
| `src/serve/` | `gaia serve`: the loopback server of the panel and the board it reads from the store and the run logs |
| `web/` | The panel's page: React, TypeScript, Tailwind. `pnpm build` leaves it in `web/dist/`, which the binary carries |
| `tests/` | Integration tests. None calls the real runtime |
| `.gaia/` | Gaia's state for a repository: the queue, worktrees, run logs, eval results, the map. Never committed |
| `gaia.toml` | Gaia's configuration for this repository |
| `fixtures/textkit/` | A small Rust project the factory is tested on. Not part of the `gaia` crate |
| `fixtures/textkit-tasks/` | Tasks of known difficulty for the fixture, with acceptance tests, reference solutions and the baseline |
| `packaging/observability/` | Docker Compose for the collector and Langfuse. Optional |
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
- Code that needs the runtime takes `&dyn AgentRuntime`, so its tests script a fake one. No unit test starts `claude`.
- Whatever is written to a log goes through `redact`. What the agent reads is never redacted. The collector in `packaging/observability/` looks for the same shapes of secret: change both together.
- Code the agent wrote runs only through `sandbox::Shell`. Gaia's own git runs outside the sandbox, so it goes through `git::git`, which runs no hooks.
- What a phase must leave behind is checked by Gaia, never taken from the agent's word or from the runtime's success. A new phase needs that check in `src/run/card.rs`.
- Only the loop in `src/worker/` changes a card that is running. What its threads find out comes back through the channel.
- What GitHub is asked goes through `land::Forge`, so tests use a list in memory. A test that starts the `gaia` program sets `GAIA_HOME`, or it would write to the real ledger.
- The tables in `src/store.rs` and `src/factory.rs` have a version. A change to them needs a migration from the version before: the files of users hold work that was paid for.
- A guard that cannot decide refuses. So does a sandbox that cannot start.
- A child process starts through `process::Group`, so a timeout or a Ctrl-C stops it with its children.
- A change to what the sandbox or a guard allows needs a test that fails without it. The sandbox tests run only on macOS, and not inside another sandbox: run `cargo test` in a plain terminal.
- A person is using this machine. Tests run one batch at a time, with `RUST_TEST_THREADS=4` and under `nice` when they take long. For a test that fails now and then, keep the output of the first failure and repeat that test alone with `--exact`, for 5 minutes at most; if it does not fail again, say so in the pull request and go on. More load than that is asked for first.
- What a run starts has low priority, which `process::yield_to_others` sets once for all of it.
- A made-up secret in a test is built at run time (`testing::fake_secret`), or secret scanners flag it.
- New dependencies need a reason in the commit message. The fixture takes none.
- The page's packages are managed with pnpm, never npm: `web/pnpm-lock.yaml` is the only lockfile. A package newer than pnpm's minimum release age waits; it gets no exception.
- The panel follows the identity in `docs/decisions.md`, "Regras de construção". What it still marks [confirmar] from the storyboard and the prototype stays out of `web/`; the few choices the code had to make are listed there under "A fatia vertical, feita". The page loads nothing from another host: its fonts come with it.
- `gaia serve` listens on 127.0.0.1 alone and answers only requests addressed to 127.0.0.1 or localhost. It has no login, so a write must carry the token the panel's page was served with, and a browser that names another origin is refused (`src/serve/write.rs`). A new write goes through the same check and changes a card only as the command line can, through the store.
- Code, comments, commit messages and this file are in English. `README.md` and the documents under `docs/` are in Portuguese.
- Commits are small: one logical change, building and passing the checks.

## File ownership

Each workflow skill writes only its own files. Gaia enforces this in the hook and again on the diff of each phase; the lists are in `src/phase.rs`, and this table follows them. A file the task itself names may be changed by the phases that write code.

| Path | Owner |
|---|---|
| `docs/scope/` | `/scope`, kept current by `/sync` |
| `docs/specs/` | `/architect` writes the content. In a `gaia run`, Gaia moves the status when the checks pass: `In Progress` after `/develop`, `Accepted` after `/test` |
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
- The skills were written for a person at the keyboard. Run headless they need the factory preamble in `src/phase.rs`, or they stop to ask.
- They are part of the binary: after editing one, build Gaia and run an eval.
