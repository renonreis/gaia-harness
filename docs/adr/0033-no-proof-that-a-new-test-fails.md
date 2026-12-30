# 33. No proof that a new test fails

**Status:** accepted, 2026-12-30

## Context
The agent that writes had to see each new test fail with the behavior broken, undo the break, clear what the build had
cached and run the test again. It reported this in `proofs` and `proof_notes`, and an answer without them was refused.
Each proof cost builds and turns: here, `cargo test --locked` takes about 190 seconds in the clean sandbox of the
checks. Nothing verified what was reported, and the pull request said so.

## Decision
- **The agent is not asked to break code or to clear what the build cached.** While it works, it runs only the targeted
  tests, and never `cargo clean`.
- **`proofs` and `proof_notes` leave the answer and the pull request,** with the section "Proof of the new tests".
- **Each criterion still needs a test.** The code refuses a report without one.
- **An earlier report is still read.** Its proofs stay in the record, and do not go to a new
  pull request.
- **Who goes on with interrupted work is still told that it may have code broken on purpose.** An earlier version may
  have left it there.

## Alternatives
Verifying by code that a new test fails without the change: it was left out of this change, and nothing here prevents it.

## Consequences
- A new test that would pass with the behavior broken is easier to miss. The reviewer, which reads what each test
  asserts, and the person are what is left to catch it.
- It worked if the next tasks show no `cargo clean` and no code broken on purpose.
- To undo it, revert the change or use `scripts/version.sh rollback`. The earlier version reads the new reports.
