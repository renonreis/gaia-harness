# 44. The operations of the sandbox layer

**Status:** accepted, 2026-12-31. Replaces the part of [ADR 1](0001-docker-behind-a-replaceable-layer.md) that says that the rest of the
project only knows five operations. The rest of it stays. Written after the change, from the code and the documents.

## Context
ADR 1 named five operations: create, copy in, run, get the diff and destroy. The project now uses more than
these, and only `sandbox/lib.sh` knows Docker.

## Decision
The layer has ten operations. The five of ADR 1 are `create`, `copy_in`, `run_in`, `get_diff` and `destroy`. The others are:

| Operation | What it is for |
|---|---|
| `limits` | Says the CPUs and memory of a sandbox. Inside it, tools show the whole machine |
| `disk` | Says if a sandbox uses too much disk. Docker has no such limit for a volume |
| `host_disk` | Says if this computer has enough free disk, without asking Docker |
| `measure` | Reads the CPU, memory and disk that the sandboxes use. It only informs |
| `fits` | Says if a second task fits next to the first ([record 26](0026-two-tasks-at-a-time-with-a-lock-each.md)) |

The same file also has helpers that `gaia` calls: to build the images, start the agent, look for the token in a file and destroy
everything of a run. The credentials and the network rules stay there too.

## Alternatives
None was recorded.

## Consequences
- Replacing the engine still means rewriting one file and passing the same escape tests, but there is more to rewrite.
- The layer of folders that the tests use ([record 10](0010-the-sandbox-layer-goes-inside-the-command.md)) has to follow it.
- A new operation changes this list: the header of `sandbox/lib.sh` and the [architecture](../architecture.md#parts) have it too.
