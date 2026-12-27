# gaia

**English** · [Português (Brasil)](README.pt-BR.md)

A program that takes a task to a PR using a coding agent: the code controls the steps, the limits and the publishing;
the agent writes inside a [sandbox](sandbox/README.md); a person decides and merges.

This is the first version. It works on Rust projects hosted on GitHub, one task at a time.

## Use
Requires what the [sandbox](sandbox/README.md) requires, plus `git` 2.41 or newer and `gh`, logged in. In the
project folder:

```bash
gaia run 12                    # takes issue 12 to a pull request; run it again to continue
gaia status                    # every task; with a number, the details of one
gaia answer 12 "keep the data" # answers a question that stopped the task
gaia correct 12 "renamed the flag" --why "clearer for beginners"
gaia cancel 12
```

- **You approve an issue by adding the label `ready` to it.** If the text changes later, it needs the label again.
- **Give it a GitHub token restricted to your project.** Without one, it uses your own login, and says so. The
  [runbook](docs/runbook.md#the-github-token) explains how.
- The task stops at a limit and waits when a decision is yours. Nothing is merged.

### What it used
Every `gaia run` ends with the total time, tokens and what they would cost on the API. With a subscription, that cost is an
estimate, not a charge. `gaia status <issue>` shows the same for each stage, and each tool, command, MCP tool, skill and
web search: how many times, for how long, and how much it returned.

Claude Code does not report tokens per tool, so there are none to show. What is not known appears as `unknown`.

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
  first; CI checks again. The rules are in `scripts/rules.sh`.
- **Before merging, run `scripts/rules.sh merge <number>`.** On squash, GitHub may add co-authors and record your
  account e-mail, and CI would only see that afterwards. To avoid it, turn on "Keep my email addresses private" on
  GitHub and use the `noreply` address in your commits.
- `unsafe` code is forbidden.

## Versions
```bash
scripts/version.sh install    # tests and builds the current commit, checks it, saves it and activates it
scripts/version.sh rollback   # reactivates the previous version
scripts/version.sh list
```

They are kept in `~/.local/share/gaia/versions`, and the active command is a link in `~/.local/bin/gaia`. Rolling
back does not depend on `gaia`: it works even if the new version does not start.

In CI, the macOS test is only a warning, because GitHub may have no runner available. That is why `install` runs the
tests on this computer; if they fail, the current version stays in use.

## Configuration
**The project,** in `gaia.toml`. It is read from the base branch, so a task cannot change its own rules:

```toml
checks = ["cargo fmt --check", "cargo test --locked"]  # without it, a Rust project gets format, lint and tests
base = "main"                       # without it, the default branch
language = "English"                # of commits and pull requests
sensitive = ["src/payments/"]       # always high risk
protected = ["sandbox/"]            # not sent before you allow it
domains = ["example.com"]           # asks for access; only you can allow it
limits = { minutes = 20, lines = 300 }  # can only lower yours
```

**You,** in `~/.config/gaia/`, outside this repository. Without that folder, everything works with neutral defaults:

```toml
# config.toml
model = "claude-opus-5-6"
effort = "medium"
contract_language = "Portuguese"    # without it, the language of the issue
ready_label = "ready"
allow_domains = ["example.com"]
notify = ["my-command"]             # gets the warning as an argument; without it, macOS shows a notification
limits = { minutes = 30, attempts = 3, lines = 400 }
```

Two more things in that folder go to the agent:

- **`preferences.md`:** what you have already decided, whatever the project. The agent that plans follows it and does not
  ask again.
- **`golden-paths/`:** one file per stack, such as `rust.md`. Only the ones the project uses.

## License
[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your choice (`MIT OR Apache-2.0`).
