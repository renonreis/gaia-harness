# 36. Without the API, the queue keeps the task

**Status:** accepted, 2026-12-31

## Context
[Record 30](0030-the-queue-goes-on-with-started-tasks.md) says that an agent that fails is about the task. So a connection
that dropped while the agent worked made the task `failed`, and the queue did not go on with it anymore.

## Decision
This changes that part of record 30. The rest of it stays.

- **An agent that could not reach the API is like Docker or GitHub failing:** the queue leaves the task as it was, stops
  and says why. The next start goes on with it, at any stage. Each start tries it once, and only the person starts the
  queue, so it does not repeat without an end.
- **It counts when there was no whole answer:** the agent could not connect, the connection dropped in the middle, or the
  wait ran out, also when it is the proxy of the sandbox that does not connect.
- **An error that the API answered does not count,** such as a 503 or a refused token, and neither does an agent that ends
  without a result. The task fails, as before.
- **Claude Code says which one it was,** in the field `api_error` of its last event, and not in the text, which may quote the
  API. A response that stops in the middle has no such field in version 2.1.354, so there its whole text is compared.
- **`gaia run` still ends in `failed`,** as with Docker. The person is there, and running it again tries the stage again.

## Alternatives
Looking for "Unable to connect to API" in the text: the real text changes with the cause, and an answer of the API may have
the same words.

## Consequences
- A connection that always fails stops each start of the queue at the same task, until it is solved or `gaia cancel`.
- The time that the agent spent trying counts in the limit of the task.
- A new version of Claude Code may name these errors in another way. Then the task fails, as before, and is not repeated.
- A task that was already `failed` stays so. `gaia run` goes on with it.
