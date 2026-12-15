# JSM Engineering Workflow skills

Source: https://github.com/JavaScript-Mastery-Pro/skills
License: MIT (`LICENSE` in this folder), copyright JavaScript Mastery
Pinned commit: the one line in `COMMIT`

What is copied, unchanged:

| Upstream | Here |
|---|---|
| `skills/<name>/` (9 skills) | `.claude/skills/<name>/` |
| `.claude/agents/scout.md`, `researcher.md` | `.claude/agents/` |
| `LICENSE` | `third_party/jsm-skills/LICENSE` |

`scripts/vendor-skills.sh` copies the pinned commit, `--check` shows how the copy differs from it, and passing a commit moves the pin. Copying overwrites local edits to the skills.
