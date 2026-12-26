# gaia

Under construction. A program that takes a task to a PR using a coding agent: the code controls the steps,
the limits and the publishing; the agent writes inside a sandbox; a person decides and merges.

For now there are the [sandbox](sandbox/README.md) and the base of the command, which only shows the version.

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
- **Everything in English:** code, comments, documentation, program messages, commit messages, PR titles and
  descriptions, and branch names. This is the default, and each project will be able to change the language in its
  own configuration once `gaia` supports it. CI does not check the language.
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
Whatever belongs to each person stays outside this repository, in `~/.config/gaia/`. Without that folder, everything
works with neutral defaults. [This page](docs/configuration.md) has every option, including those of `gaia.toml`.

## License
[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your choice (`MIT OR Apache-2.0`).
