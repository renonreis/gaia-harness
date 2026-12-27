# Architecture

A short [arc42](https://arc42.org) description of what exists today. What does not exist yet is marked **planned**.
The reasons behind the main choices are in the [decision records](adr/README.md); day-to-day operation is in the
[runbook](runbook.md).

## Goal
Take a task to a pull request with a coding agent, keeping three things out of the agent's hands: the limits, the
checks and the publishing.

| Quality | What it means here |
|---|---|
| Isolation | The agent cannot read the host's files or reach the network beyond a short list |
| Verifiable results | The checks run away from the agent, in a clean sandbox |
| Easy to undo | A bad version goes back with one command |
| No personal data | Everything works without a personal configuration |

## Limits
- The sandbox needs Docker 28 or newer. It runs Linux containers; the tools around it run on macOS and Linux.
- The agent is Claude Code, in a pinned version. Tasks are Rust projects.
- One task at a time, started by hand. The `gaia` command only shows its version and help.

## Context
C4 level 1: who and what the project talks to.

```mermaid
flowchart TB
  person(["<b>Person</b><br/>Asks, reviews and merges"])
  gaia["<b>gaia-harness</b><br/>Runs an agent in isolation<br/>and checks the result"]
  model["<b>Model API</b><br/>api.anthropic.com"]
  crates["<b>crates.io</b><br/>Rust packages"]
  github["<b>GitHub</b><br/>Code, pull requests and CI"]
  person -->|"starts a task, reads the diff"| gaia
  person -->|"opens and merges pull requests"| github
  gaia -->|"agent requests"| model
  gaia -->|"downloads, read-only"| crates
```

The harness does not talk to GitHub yet. Opening the pull request from a finished task is **planned**.

## Parts
C4 level 2: what runs, and where.

```mermaid
flowchart TB
  person(["<b>Person</b>"])
  subgraph host["Host computer"]
    scripts["<b>Sandbox scripts</b><br/>Bash, sandbox/"]
    cli["<b>gaia</b><br/>Rust, version and help only"]
    versions[("<b>Saved versions</b><br/>~/.local/share/gaia")]
    runs[("<b>Run logs</b><br/>~/.local/state/gaia/runs")]
  end
  subgraph docker["Docker"]
    agent["<b>Agent sandbox</b><br/>Claude Code, with the token"]
    diff["<b>Diff sandbox</b><br/>git, no network"]
    checks["<b>Checks sandbox</b><br/>cargo, no token"]
    proxy["<b>Agent proxy</b><br/>Squid and nginx"]
    proxy2["<b>Checks proxy</b><br/>Squid and nginx"]
  end
  model["<b>Model API</b>"]
  crates["<b>crates.io</b>"]
  person --> scripts
  person --> cli
  cli --- versions
  scripts -->|"copy of the project, token"| agent
  agent -->|"changed files"| diff
  diff -->|"diff"| scripts
  scripts -->|"original and diff"| checks
  scripts --> runs
  agent --> proxy
  checks --> proxy2
  proxy --> model
  proxy --> crates
  proxy2 --> crates
```

| Part | Where | Role |
|---|---|---|
| Sandbox layer | `sandbox/lib.sh` | Five operations: `create`, `copy_in`, `run_in`, `get_diff`, `destroy`. The only file that knows Docker |
| Task | `sandbox/task.sh` | Runs the agent, takes the diff out and runs the checks |
| Escape tests | `sandbox/test.sh`, `sandbox/agent-escape.sh` | Prove the isolation, by script and with a real agent |
| Proxy image | `sandbox/Dockerfile.proxy` | Allowed domains (`squid.conf`) and the crates.io gateway (`nginx.conf`) |
| Command | `src/` | `gaia`, still only the base |
| Versions | `scripts/version.sh` | Installs, saves and rolls back |
| Commit and PR rules | `scripts/rules.sh` | Used by the Git hook and by CI |
| CI | `.github/workflows/` | `ci.yml` tests the code; `rules.yml` checks titles, texts and commits |

## Flow of a task
1. The project is packed and copied into the agent sandbox. Nothing is mounted.
2. The layer reads back what Docker applied and requires an explicit refusal from the proxy. If anything is missing,
   it stops.
3. The agent receives the request and the token through standard input, and works on the copy.
4. The changed files go to a second sandbox, with no network, which compares them with the original and returns a
   diff. If the diff is empty or contains the token, it stops.
5. A third sandbox, without the token and without the model domain, applies the diff and runs format, lint and
   tests. The new tests also run on the old code, where they should fail.
6. The logs, with the token removed, stay on the host. All containers and networks are destroyed.

**Planned:** a contract written before the code, a worktree per task, limits on attempts, a record of every task,
and the pull request at the end.

## Security
The layers of protection, and what they do not cover, are in the [sandbox documentation](../sandbox/README.md).

- **The agent is not trusted.** Whatever comes out of its sandbox is data: it is never executed on the host.
- **The pull request is not trusted.** The workflow that checks commits comes from `main`, not from the pull request.
- **`main` is protected:** squashed pull requests only, up to date with `main`, with the required checks passing and
  no exceptions for administrators.
- **Secrets** stay in the macOS Keychain or in a file outside the repository.

## Accepted risks

| Risk | Why it is accepted |
|---|---|
| The agent can read the model token | Claude Code needs it. It only enters during the task, and the network is restricted. If in doubt, revoke it |
| Containers share the kernel with the Docker host | A virtual machine per sandbox would isolate more. See [ADR 1](adr/0001-docker-behind-a-replaceable-layer.md) |
| The proxy filters by name, and the model's domain is on shared servers | Low risk: in the tests, only another site of the same provider was reachable |
| A refusal by the model ends the run | Claude Code would switch to another model by itself. That is turned off, so the model on record is the one that answered |
| `/work` has no disk limit | Known gap |
| A macOS-only bug can reach `main` | See [ADR 8](adr/0008-macos-check-does-not-block.md) |

**Not proven:** large Rust projects within the default 3 GB of memory, and the image on Intel or AMD.
