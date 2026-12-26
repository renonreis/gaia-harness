# 12. The change sets the risk

**Status:** accepted, 2026-12-26

## Context
The agent says in the contract which risk it expects. It may be wrong, and it may change more than it said.

## Decision
Code computes the risk from the files and lines that were actually changed. The higher of the two values wins. Files
with instructions, limits or CI are not sent before the person allows that exact content.

## Consequences
- The rules look at paths and at a few words. They do not understand the code: a dangerous change in an ordinary file
  comes out as medium. The person still reads every pull request.
- Each project adds its own paths in `gaia.toml`, under `sensitive` and `protected`.
