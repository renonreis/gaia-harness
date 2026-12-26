# 9. MIT or Apache 2.0

**Status:** accepted, 2026-12-26

## Context
The project is public and written in Rust, where offering these two licenses together is common.

## Decision
`MIT OR Apache-2.0`, at the user's choice.

## Alternatives
None was recorded.

## Consequences
- Dependencies need compatible licenses. `cargo-deny` only accepts the ones listed in `deny.toml`.
