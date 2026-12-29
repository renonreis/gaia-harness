# 23. The pull request shows the review, as data and without security

**Status:** accepted, 2026-12-29

## Context
What the review of [record 18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md) finds and does not stop the change
was only in the terminal and in the record. Whoever reads the pull request did not know about it.

## Decision
The code writes a section "Review" from the record of the review of exactly the content that is sent: findings, false
claims, decisions that the author did not mention or that nobody asked about, and what the person answered.

- **Nothing about security goes there, nor a sign of it.** What one review of the task marked stays out for all of them,
  with whatever has the same words or names the same file, because the next review may not mark it. With only that, the
  section says the same as with nothing.
- **Each text goes as code, in one line and cut,** with mentions and references to issues broken apart. The code looks for
  secrets and attribution in the whole text, before the cut, and in what is shown. If it finds one, no text of the review is shown.

## Alternatives
| Alternative | Why not |
|---|---|
| Say that something about security was left out | It tells everyone that there is a weakness to look for |
| Show the text as Markdown, without the dangerous parts | Any part that the code does not know about would work |
| Refuse to send the pull request when the text has a secret | The change is right, and only the text about it is not |

## Consequences
- The mark of the reviewer is what keeps something about security out. If no review marks it, it becomes public.
- Something harmless about the same file stays out too, and only the terminal and the record show it.
- The answers of the person to the review become public. The ones about the contract stay on this computer.
- Copying a piece of code from the section may bring a space that nobody sees.
