# 10. The sandbox layer goes inside the command

**Status:** accepted, 2026-12-26

## Context
`gaia` needs the sandbox, and the isolation was proven on a shell script, `sandbox/lib.sh`.

## Decision
The command carries that same script inside the binary and calls it, one process per operation. The tests replace it
with a layer made of folders, which is only accepted together with a fake agent.

## Alternatives
| Alternative | Why not |
|---|---|
| Rewrite the layer in Rust | The escape tests would no longer prove what the command uses, or there would be two versions to keep equal |

## Consequences
- The escape tests and the command use the same file. A change in it is proven once.
- The computer needs `bash`, `jq` and `perl`, besides Docker.
- An installed version keeps its own copy of the layer, and rolling back also brings the old one back.
