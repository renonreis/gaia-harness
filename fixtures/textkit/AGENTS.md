# textkit

A small Rust library and command-line tool for text: word wrap, slugs and counts.

## Commands

- Build: `cargo build`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Test: `cargo test`

## Conventions

- Standard library only: no dependencies in `Cargo.toml`.
- One module per feature in `src/`, each with unit tests in a `tests` module.
- Tests of the `textkit` command live in `tests/` and run the built binary.
- Never edit or delete an existing test to make it pass: fix the code.
- Public functions have a doc comment that states the behavior at the edges.
