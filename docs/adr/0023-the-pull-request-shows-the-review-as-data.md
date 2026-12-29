# 23. The pull request shows the review, as data and without security

**Status:** accepted, 2026-12-29

## Context
What the review of [record 18](0018-a-blind-reviewer-whose-proof-the-code-weighs.md) finds and does not stop the change
was only in the terminal and in the record. Whoever reads the pull request did not know about it.

## Decision
The code writes a section "Review" from the record of the review of exactly the content that is sent: findings, false
claims, decisions that the author did not mention or that nobody asked about, and what the person answered.

- **With anything about security, it shows nothing.** One mark, in any review of the task or of the ones before it in the
  same pull request, is enough. The line is the same as when there is nothing to show, and the terminal tells the person.
- **Each text goes as code, in one line and cut,** with mentions and references to issues broken apart. The code looks for
  secrets and attribution in the whole text, before the cut, and in what is shown. If it finds one, that same line goes
  in its place.

## Alternatives
| Alternative | Why not |
|---|---|
| Leave out only what is marked | Another review may say the same without the mark, in other words or about another file |
| Say that something about security was left out | It tells everyone that there is a weakness to look for |
| Show the text as Markdown, without the dangerous parts | Any part that the code does not know about would work |
| Refuse to send the pull request when the text has a secret | The change is right, and only the text about it is not |

## Consequences
- The mark of the reviewer is what keeps something about security out. If no review marks it, it becomes public.
- One mark hides everything else that the review found. The terminal and the record still show it.
- The answers of the person to the review become public. The ones about the contract stay on this computer.
- Copying a piece of code from the section may bring a space that nobody sees.
