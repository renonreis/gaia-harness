# 2. Nothing mounted from the host; only the diff returns

**Status:** accepted, 2026-12-26

## Context
A mounted folder gives the agent direct access to files on the host. Files written by the agent can also be
dangerous to whoever opens them with other tools, Git included.

## Decision
The project goes in as a copy. No host folder is mounted and `docker.sock` is not available. The diff is made in
another sandbox, with no network, and only its text comes out. The checks run in a third sandbox, without the token.

## Alternatives
None was recorded.

## Consequences
- The agent cannot reach the Git that compares the files, and none of its files are opened on the host.
- Each task pays for the copy and for downloading the dependencies again.
- The layer checks what Docker applied and refuses to run if there is any mount besides its own volume.
