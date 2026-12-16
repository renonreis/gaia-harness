# Review, gaia/give-the-new-card-a-title-field-of-its-o, 2026-12-16

**Reviewed by**: opus (author on sonnet)
**Scope**: 10 files, branch vs 04c0143
**Verdict**: Approve with nits

## Summary

The change gives the new card a title of its own on the panel, on the command line (`gaia task add --title`) and in `POST /api/cards` and `POST /api/route`. Inside, `intake::compose` joins title and description into one text with the title on the first line, so the store, the board, the branch and the commits keep working with no migration, as the spec chose (Option 1). The guard judges the joined text, a title that is empty or has more than one line is refused as `untitled`, and calls without a title behave as before. The code is small, follows the spec closely, and every criterion has a test that names it. I found nothing that blocks a merge; only a few small things you may want to tidy.

## Minor

### 🟡 `{}` sent to `POST /api/cards` changed from 400 to 422, `src/serve/write.rs:91`

**Problem**: `text` now has `#[serde(default)]`, so a body with neither `title` nor `text` is no longer a malformed request (400) but an empty card (422, `refusal: "empty"`). The same holds for `POST /api/route`, which now routes an empty draft instead of refusing it.
**Why it matters**: It is harmless and arguably better (the test at `src/serve/mod.rs:446` pins it), but it is a small change to the API contract that AC-13 ("Sem `title`, a API se comporta como hoje") did not ask for. Worth knowing it is deliberate.
**Suggested fix**: Nothing needed if you agree it is better; otherwise mention it in the pull request text so the contract change is visible.

## Nits

- ⚪ `src/queue.rs:160` and `src/serve/write.rs:225`, the `Refusal::Untitled` arms in the reply paths can never be reached, since `intake::answer` never composes a title (AC-15). They exist only because the match must be exhaustive; a short comment saying so would save the next reader a search.
- ⚪ `src/serve/write.rs:164`, the preview falls back to `format!("{title}\n\n{}", text)` without trimming when `compose` refuses. It only affects which depth Auto shows for a title the add would refuse anyway, and the panel never asks with an empty title, so it is cosmetic.
- ⚪ `web/src/NewCard.tsx:129`, the read only title box in the flagged view uses `break-words` while the description box uses `whitespace-pre-wrap`; leading spaces of a title are kept in the input but collapsed in the read only copy. Purely visual.

## Strengths

- Joining title and description into the existing text (instead of a new column) keeps every reader of the title correct with no table change, exactly as the spec argues, and `compose` is the one place that decides the shape.
- The guard still sees one text, so a secret or an order split between title and description is still caught (tested in `src/intake.rs`, `the_title_and_the_description_are_judged_as_a_card_is`).
- The panel tests cover the subtle cases of AC-11 and AC-14 well: the excerpt in the title, in the description, in both and across the two, and where Edit puts the focus in each case.
- The command line keeps its old behavior without `--title`, and the integration tests check the exact messages and exit codes of AC-7 to AC-9.

## Test coverage

Every criterion from AC-1 to AC-15 has a test tagged with `covers:`. Rust unit tests cover `compose` through `intake::add` (trimming, kept casing and accents, one line refusal, nothing stored on refusal, guard on both parts). `src/serve/mod.rs` covers the API with and without `title`, the `untitled` refusal, routing of the joined text, unknown fields, and a reply with a title (400). `tests/queue.rs` covers the command line end to end. `web/src/write.test.tsx` covers the field order and focus, placeholders, disabled buttons and ⌘↵ with an empty title, the route preview, underlining, read only state, Edit focus and the reset after a card is written. AC-16 is a documentation change, checked by reading `docs/decisions.md`: the F1 and F3 lines of scene 09 say what the spec asks. I found no untested new logic.
