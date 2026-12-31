# 36. Images change after CI only when the person asked

**Status:** accepted, 2026-12-31

## Context
In a project with `visual_checks`, a correction after CI may not change an image: a new one would pass the visual check
without anyone looking at it. But any answer with `--instead`, about anything, allowed all of them
([record 22](0022-the-person-is-asked-once-about-what-was-theirs.md)). The list of images also missed some formats.

## Decision
- **Only `--images` allows it,** in `gaia answer <issue> no --instead "<what you want>" --images`. Without `--instead` it is
  refused, because alone it does not say what to do.
- **The person is told about it.** The command shows the option with the question, and warns when an answer comes without
  it. At the terminal, `gaia run` asks; an empty answer leaves the question for later. Both only where there are
  `visual_checks`.
- **It is recorded apart from the text of the answer.** Nothing guesses it from the words of the person or of the agent.
- **An answer from an earlier version does not allow images,** because it did not record this.
- **More formats count as images:** APNG, BMP, ICO, TIF, TIFF, HEIC, HEIF and JXL, besides PNG, JPG, JPEG, WebP, GIF, SVG
  and AVIF.

## Alternatives
| Alternative | Why not |
|---|---|
| Keep `--instead` as enough | An answer about a text would let any image change |
| Look for words such as "image" in the answer | It is a guess: "do not touch the image" has the word too |

## Consequences
- Who wants an image after CI has to say it twice, in the text and in the option. If they forget, the only round of the
  author ends without it, and `gaia correct --apply` asks for it.
- `--images` is for the whole task, not for one file. An adjustment is another task, and starts without it.
- The number of the format of the record stays, so an earlier version still opens it.
- It worked if, after CI, an image only changes in a task with `--images` in the record.
- To undo it, revert the change or use `scripts/version.sh rollback`.
