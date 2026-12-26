# 5. Personal configuration outside the repository

**Status:** accepted, 2026-12-26

## Context
The project is public, but preferred tools, limits and the form of payment change from person to person. Whatever
enters the Git history stays there, even if deleted later.

## Decision
The repository holds the engine. What belongs to each person stays in `~/.config/gaia/`, logs stay in
`~/.local/state/gaia/`, and secrets stay in the Keychain or in a file outside the repository. Three questions decide
where something goes:

1. Would it change from person to person? Personal configuration.
2. Does everyone working on a project need the same? A file in that project.
3. Is it the same for everyone? This repository.

## Alternatives
None was recorded.

## Consequences
- Everything has to work without a personal configuration, and a test checks that for the command.
- In a conflict about preferences, the project wins. In a conflict about security, the stricter rule wins.
- A project can ask for a domain or lower a limit. Only the personal configuration can allow it or raise one.
