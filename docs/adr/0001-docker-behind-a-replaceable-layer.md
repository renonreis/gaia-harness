# 1. Docker, behind a replaceable layer

**Status:** accepted, 2026-12-26

## Context
The agent runs commands on its own, so it needs isolation from the computer. The project is open source, so the
isolation should work with tools that people already have.

## Decision
Use Docker. The rest of the project only knows five operations: create, copy in, run, get the diff and destroy.
Credentials and network rules stay inside that layer, in `sandbox/lib.sh`.

## Alternatives
| Alternative | Why not |
|---|---|
| Docker Sandboxes (`sbx`) | First choice, dropped before being tested: it is proprietary and requires a login, which would keep part of the users away |
| microsandbox | One kernel per sandbox and a design that keeps the key out of it, but still in beta. To be reviewed when it leaves beta |
| `bwrap` and `sandbox-exec` | They run directly on the system; useful only with a person watching |
| Apple `container` | macOS only, with no documented domain list |
| Lima | Network rules and keys would be up to us |

## Consequences
- Containers share the kernel with the Docker host, which isolates less than a virtual machine.
- The model token is visible to the agent.
- Replacing the engine means rewriting one file and passing the same escape tests.
