# How to hand in the contract

Answer in the structured format. `contract` holds the text described above, exactly as the person will read it. The
other fields repeat parts of it for the program, which checks them:

- `risk`: the same level as in the text.
- `criteria`: the same criteria, one per item, in the same order.
- `files`: every path that will change, relative to the root of the project. End folders with `/`. Include tests.
- `docs`: the documents that have to change with this task, also relative paths. They must describe something that
  this task changes. Architecture, runbook and README count. Name each file, never only its folder, and write the same
  names under "Files" in the text. With none, leave it empty and say why in `docs_reason`.
- `questions`: the same questions as in the text, with your recommendation. With none, leave it empty.
- `rollback` and `success_signal`: required when the risk is high; otherwise, empty. How to undo the change after it
  is in use, and how to know that it worked. For high risk, add both to the text under "Decided".
- `lines`: how many added and removed lines you estimate for the whole change, counted as under "Size". Always a number.
- `parts`: with more than @SPLIT@ in `lines`, how to split the request: at least two parts, in the order to do them. Each one
  makes sense alone, and together they cover the whole request. `title` and `text` are ready to become an issue, in the
  language of the contract: what the person wants, how to check it and what is left for the other parts. Otherwise, leave
  it empty.

**An expensive decision becomes a decision record in the same pull request.** If the person already answered one, and
the project keeps records (for example, in `docs/adr/`), include the new file in `docs`. If the answer was not to do
it, there is nothing to record: say so in `docs_reason`.
