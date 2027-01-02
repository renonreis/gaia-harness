# Runbook

**English** · [Português (Brasil)](runbook.pt-BR.md)

Run everything from the repository folder. The commands were run on macOS before being written here; what could not
be proven is marked **not tested**.

## Install a version
Requires `rustup` and a folder with no uncommitted changes.

```bash
scripts/version.sh install
scripts/version.sh list      # the active one has an asterisk
gaia --version               # needs ~/.local/bin in the PATH
```

If the tests fail or the binary does not start, nothing changes and the current version stays in use.

### Compare how long installations take
Each `scripts/version.sh install` adds one line to `~/.local/state/gaia/installs.log`, or to `installs.log` in the folder
of `GAIA_STATE`, if you set it. It is plain text, and opens without `gaia`:

```
2026-12-30T18:02:11-0300 a1b2c3d4e5 tests=95 build=48 total=144 ok
2026-12-31T09:40:37-0300 b2c3d4e5f6 tests=102 build=- total=103 failed
```

- **In order:** when it ended, the commit, the time of the tests, of the release build and of everything, in seconds, and
  `ok` or `failed`.
- **`-`** is a step that did not run, never zero. The time of a step that failed goes up to the failure.
- **A refusal before the tests,** such as uncommitted changes, is a failed installation too.
- **Compare with care:** `cargo` reuses what it has already built, which makes the times shorter. Installing the same
  commit again says little about how long that version takes.
- **"could not add this installation to":** only the line was lost. The installation ends as it would without the log.

## Go back to the previous version
```bash
scripts/version.sh rollback
```

It works even if the new version does not start. The bad version stays saved, for investigation. Running it again
goes back one more version.

Before going back, finish or cancel every task that `gaia status` does not show as `done` or `cancelled`. An older version
does not know all the stages, answers and outcomes of a newer one, and could send what you did not accept. The kinds of the stops
stay in the record and are not shown.

The waits for you stay in the record too, and the older version ignores them. For a task that it changes, they are `unknown` when you come back to
the newer one.

The merges and the findings of the reviews stay in the record, and the older version ignores them. A task that it starts has
its merge as `unknown` when you come back to the newer one, until GitHub confirms it.

A version from before the [markers in the logs](#a-task-stopped) writes keys to the new logs again. What was already replaced does not
come back.

Take out the settings that the older version does not know, because it refuses the whole file:

- **In your [`config.toml`](configuration.md):** `cpus`, `memory`, `projects` and `split_above`.
- **In the `gaia.toml` of each project:** `allow_no_ci_checks` and `ask_protected`. The file is read from the base branch, so the change has to be there.

A version from before the [compressed logs](#old-logs) does not read them, and `gaia status <issue>` shows their tools and context as
`unknown`. Nothing is lost. To have them back as they were:

```bash
find ~/.local/state/gaia/runs -name '*.gz' -exec gunzip {} +
```


A version from before the state folder was only for its owner needs to read the files of its images again. Otherwise its
proxy does not start, and the task fails with `network or proxy did not start` or `proxy did not refuse a site outside the
list`. After going back, run this (**not tested** with Docker):

```bash
chmod -R go+rX ~/.local/state/gaia/layer
chmod -R go+rX ~/.local/state/gaia/reviews/layer   # only exists if you used `gaia review`
```

Other users still cannot reach them, because the folder above stays closed. The next command of a newer version closes them
again.

A version from before [`sites.log`](#see-which-sites-the-agent-tried) writes no more of them, and keeps the ones that are there.

The copies of the record in `backups/` stay after a rollback. A version from before them makes no more and deletes none.

## Is it working or stuck?
While the agent works, the terminal shows a line for each thing it does, in `gaia run`, `gaia correct --apply` and
`gaia review`:

```
1 min 12 s  Read src/main.rs
1 min 30 s  Bash cargo test --locked
```

A check, the preparation of the sandbox, and the waits for CI and for the usage limit have a line every 30 seconds, also in
a file that gets the output:

```
30 s  Preparing the sandbox
run  cargo test --locked
30 s  Running cargo test --locked
ok   cargo test --locked (48 s)
1 min 0 s  Waiting for CI: 2 passed, 0 failed, 1 pending
30 s  Waiting for the usage limit to reset, 11 min 30 s left
```

- **The time** of what the agent does counts from the beginning of the step, and starts again in the next one. In the other
  lines, it counts from the beginning of that check, preparation or wait.
- **No new line for some minutes:** the agent may be thinking or waiting for a long command, which is the last line. The
  limit of time ends it if it does not go on. To end it before that, use `gaia stop`.
- **Nobody reads the output,** as with Ctrl+S or a program that stopped reading it: the work goes on, and the lines wait for who
  reads. At the end, `gaia` gives up on them after 5 seconds in which the output takes nothing. Commands that only answer, such as
  `gaia status`, still wait.
- **Waiting for another `gaia`** has no line every 30 seconds. `gaia` says it once, as in "waiting for another gaia that is
  using the same clone", which lasts up to 5 minutes. `gaia queue` also says only once why it waits, and `gaia stop` says
  nothing while it waits for the others, for up to about 2 minutes.
- **The line about CI** counts the checks that `gaia` waits for, as of its last look at GitHub. A cancelled one counts as
  failed, and skipped ones appear apart, if there are any.
- **A check whose time goes on for too long** may be stuck. The limit of time ends it, and so does `gaia stop`.
- **A line that ends in `…` was cut** to fit 80 columns. A smaller window breaks it in two. The whole event is in
  `events.jsonl`, in the [logs of the attempt](#a-task-stopped) or, for a `gaia review`, in
  `~/.local/state/gaia/reviews/runs/<run>`.

## A task stopped
```bash
gaia status <issue>      # why it stopped, what was asked, and the run of each attempt
gaia run <issue>         # continues, with more time if it had none; starts over if it had reached a limit that stops it
```

The logs of each attempt are in `~/.local/state/gaia/runs/<run>`: `events.jsonl` has what the agent did, `change.diff`
what it wrote, `check-*.log` the checks, `review.json` what the reviewer found, `sites.log` [the sites that were tried](#see-which-sites-the-agent-tried), and `measure-errors.txt` why something could not be measured.
The name of an [old log](#old-logs) ends in `.gz`.

- **`[removed: ...]` in a log:** a key with a known format was there, and the marker says its kind. It was never written to the log
  and does not come back. If the key is real, revoke it: whoever printed it could read it. It may still be in
  [what is not a log](architecture.md#what-stays-out-of-the-logs).
- **"the search for keys failed, so the rest was not written here":** that part of the log is lost, and the task was not affected.
  `gaia status <issue>` shows the tools and the context of that attempt as `unknown`. The search needs `bash` and `perl`: see if
  `echo test | scripts/rules.sh redact`, in this repository, prints `test`.

`gaia status` shows the kind of each stop, such as `time`, `gate` or `finding`: after the state in the list, and as `Kind` in the
details, for the task and for each attempt that did not pass. The [table](architecture.md#the-kind-of-a-stop) says what each
one means. What was recorded before the kinds has none.

- **`findings` or `failed`:** a review that worked and found something that stops the change ends as `findings`. An attempt that
  did not match the contract or pass the checks ends as `failed`. In the record of an earlier version, both are `failed`.
- **`interrupted`:** you stopped it with `gaia stop`, or `gaia` died in the middle. `gaia run <issue>` cleans up what was
  left and continues. If the agent was writing, it starts from the last copy: `gaia stop` makes one at that moment, and
  after a crash, or when forced to end, it is up to about a minute old.
- **"Not included" or "Not all the tokens are included", after the total:** some step did not say its cost or all its tokens, such as
  one that was cut or a review whose two answers were paid in different ways, so the task used more than the total shows. `gaia status <issue>` says which: what is missing is `unknown`. The
  Console has the whole cost of an API key.
- **"does not apply, so this attempt starts without it":** the copy of an attempt that was cut could not be used, so the
  work starts over. The copy stays in the folder that the message shows, and there is nothing for you to do.
- **You merged the pull request while the task was waiting:** the next `gaia run`, of any issue, or the queue sees the merge
  and ends the task as done, even with the issue closed or with commits from someone else. If you closed it without a merge,
  `gaia run <issue>` explains how to cancel or start over. This also works if `gaia` died right after it opened the pull
  request, unless someone sent another commit to it before the merge.
- **A task that was done is `waiting` again:** its pull request was closed without a merge. If you open it again,
  `gaia run <issue>` goes on. If you merge it, the task ends as done.
- **"the text of the pull request would have ... characters":** GitHub accepts 65,536, so neither the text nor any new commit
  was sent. In an adjustment, make the text of the pull request shorter on GitHub and run `gaia run <issue>`: it goes on
  without calling the agent. In the other cases, do what the message says.
- **You cancel a task whose pull request was merged:** `gaia cancel <issue>` records it as done, and says so. With "could not
  check if ... was merged", GitHub did not answer and the task was cancelled: if there was a merge, the next `gaia run`
  records it, but the task stays cancelled. With "the pull request of the branch ...", its address was not saved, and the
  next `gaia run` does not look for it.
- **`Merge:` in `gaia status <issue>`** has the commit and the date, in UTC, as of the last time `gaia` asked GitHub: the status
  works without internet and does not ask. Without the line, no merge was seen. `unknown` is only for a task from an earlier
  version, until GitHub confirms a merge.
- **"What was done with each finding"** says which ones went back to the author, stopped the task or were only reported. It is
  `unknown` in a review from an earlier version.
- **"could not see if ... pull request(s) were merged":** GitHub did not answer about them, or your token does not reach them. The rest goes
  on, and the next `gaia run` asks again.
- **You want more work on an issue whose pull request was merged or closed:** reopen the issue if it is closed, change its
  text, then remove and add the label `ready`. `gaia run <issue>` starts a new task from the current base branch and opens
  another pull request. The earlier task stays as done. If the text is the same, nothing starts.
- **"changed while the adjustment was being made":** someone sent a commit to the pull request, and nothing of the
  adjustment was sent. Ask for it again with `gaia correct ... --apply`; it starts from the new commit. If it also says
  that the branch **was rewritten**, look at it first: what was there before may be gone.
- **"changed after a push that seemed to fail":** the connection failed while the adjustment was being sent, and then
  the branch changed. The adjustment may be there, for example under a rebase, or not. Look at the branch, and ask again
  only for what is missing. The next adjustment gets the contract of this one only if its commit is there.
- **"has commits that gaia did not make", after CI did not pass:** someone sent a commit to the branch, for example a merge
  to settle a conflict or the "Update branch" button of GitHub. The agent was not called, and those commits stay. Have the
  correction done on top of them with `gaia correct <issue> "<what>" --why "<reason>" --apply`. If you correct it yourself
  and CI passes, `gaia run <issue>` ends the task. If those commits leave the branch, `gaia run <issue>` goes on with a
  correction that was ready. If the message says that the branch **was rewritten**, look at it first: what `gaia` sent
  may be gone.
- **"CI did not pass" and "attempt(s) were not enough":** the correction did not pass the checks, so it was not sent. If
  CI failed by chance, run it again on GitHub: once it passes, `gaia run <issue>` ends the task. Until then, it only
  looks at CI and does not call the agent. To have it corrected again, use `gaia correct ... --apply`.
- **"has commits that gaia did not make", when publishing:** someone sent a commit to the branch before `gaia` could
  finish, for example while the agent was correcting a failure in CI. The agent may already have been called, and those
  commits stay. The message says if the change **was not sent**, if it **was already sent** and is under those commits,
  because only the step of the pull request failed, or if the branch **may not have it anymore**, as after a rebase or a
  push that seemed to fail: look at it first. CI passing does not end the task, and `gaia run <issue>` alone gives the
  same answer while the pull
  request is open or there is none.
  - **With the pull request open:** `gaia correct <issue> "<what>" --why "<reason>" --apply` starts from those commits.
    A change that was not sent does not go along, so ask for it too. It is in `change.diff`. One that was already sent
    does not have to be asked for again: if nothing else is missing, merge the pull request.
  - **No pull request, or it was closed without a merge:** `gaia run <issue> --restart` starts over on another branch,
    which does the work again and uses more tokens. `gaia cancel <issue>` gives up. If the change was
    already sent, you can also open the pull request yourself, from that branch. A pull request that `gaia` did not open
    or record counts as none, because `gaia correct` refuses it.
  - **The pull request was merged:** the next `gaia run` ends the task.
- **"another gaia did not stop using":** the other one has had the clone for 5 minutes, probably in a download that hangs.
  End that one, if it does not end by itself, and run it again: both go on from where they were.
- **"the disk could not be checked":** for 30 seconds, neither the sandbox nor Docker said how much disk it uses. See if
  Docker is working and run it again: it continues from the same stage. The agent goes
  on from the last copy of what it had written.
- **"the sandbox that makes the difference used all of its 256 MB of memory":** what the agent wrote did not come out.
  `gaia run <issue>` goes on from the last copy. If it happens again, stop: each time uses the agent. Look for a very large
  file in the project.
- **"Docker has ... CPUs, and a sandbox is set to take ...":** nothing was created, and `gaia` does not lower it by itself. Put the
  number that the message shows in `cpus`, in your [`config.toml`](configuration.md), or give Docker more CPUs. If
  `GAIA_CPUS` is set, it comes before the file. Then run it again. The scripts in `sandbox/` do not read the file, and their message
  says the variable to set.
- **"Docker has ... MB of memory, and a sandbox is set to take ...":** the same, with `memory` and `GAIA_MEMORY`. Docker says a
  little less than what you gave it, so one set to 6 GB does not take a sandbox of `6g`. The number in the message is all
  the memory of Docker: a lower one leaves some for Docker itself and other containers.
- **"invalid CPUs" or "invalid memory for a sandbox":** nothing was created. `GAIA_CPUS` or `GAIA_MEMORY` is zero, too small or not
  a size. Correct it, or unset it to use your `config.toml`.
- **"the change writes over ..., which the project already has":** the task needed to edit `.claude/settings*.json` or
  something in `.claude/hooks/`. They stay out of the sandbox, so the agent could not see what it would erase, and nothing
  of that attempt was sent. Renaming or deleting one counts too. If an earlier version of `gaia` saved the change, the task
  waits before the agent is called. Make that edit yourself, in a commit of yours.
  - **No pull request yet:** say in the issue that it is done. Changing the issue asks for the approval again, and then
    `gaia run <issue>` starts over.
  - **With a pull request open,** as in an adjustment or after a failure in CI: send the commit to its branch, and do not
    change the issue. Then ask for the rest with `gaia correct ... --apply`, which starts from it.
- **"the agent did not start: .claude/settings.json, which the change adds, names ...":** an earlier attempt wrote settings
  that name the variable of your token or API key, which could take its place. The task fails, and running it again gives the
  same answer, without using the agent. The file is in `change.diff` or `unfinished.diff`, in the logs of the attempts.
  - **No pull request yet:** say in the issue that the settings must not name that variable and approve it again, or start
    over with `gaia run <issue> --restart`.
  - **With a pull request open:** do not change the issue. Ask for what is missing with `gaia correct ... --apply`, which
    accepts a task that failed this way and starts from the pull request. If the settings were not sent yet, say there that
    they must not name that variable. If they are already in the pull request, they do not stop this one: they stay out of
    the sandbox, so edit them yourself, in a commit to its branch, if they need it.
- **A check fails only in the sandbox because it does not find `.claude/settings.json` or a hook:** they are not there on
  purpose. Make the check accept that, or take it out of `checks` in `gaia.toml` and leave it to CI.
- **A worktree was left behind:** it stays until the pull request is merged or closed, and the next `gaia run` removes
  it. To remove it now, `gaia cancel <issue>`.
- **"the review found ... serious problem(s)":** this content was not sent. `gaia status <issue>` has each finding, with its
  proof. Running it again gives the same answer, because the content is the same. Before it stops, the author gets one
  round to correct it, shown as `rework`, unless it is about security. The message says how that ended. If a
  lower `--minutes` left no time for it, `gaia run <issue>` without it still does the correction.
  - **No pull request yet:** make the issue clearer and approve it again, or start over with `--restart`.
  - **With a pull request open,** as in an adjustment or after a failure in CI: it stays as it was. Ask for what is missing
    with `gaia correct ... --apply`, which starts from it. Do not use `--restart` or change the issue: both start from zero
    and open another pull request.
  - **Never copy a finding about security to the issue or the pull request:** they may be public. A correction stays on this
    computer, but the text of the pull request is written from it: say what to do, not what the weakness is.
  - **If you do not agree,** the change is in `change.diff`, for you to send by hand.
- **"The change decided this, and it was yours":** nothing was sent yet. `gaia answer <issue> yes` keeps the decision, and
  `gaia answer <issue> no --instead "use blue"` says what you want in its place: the author does it once, shown as
  `revise`, and it is checked and reviewed again. No other answer is recorded, and **the pull request shows what you
  write in `--instead`**. Then `gaia run <issue>`. About security, the answer is only yes or no. With a no the task waits,
  and a yes is still accepted later.
  - **To change an image,** in a project with `visual_checks`: add `--images`, as in
    `gaia answer <issue> no --instead "Add an image" --images`. Without it, a correction after CI cannot change any image,
    whatever the text says. It is refused without `--instead`. At the terminal, `gaia run` asks it with each answer, and an
    empty answer leaves the whole question for later. One yes, or one `--images`, counts for the whole task.
  - **"If you asked for an image and it is missing":** no answer had `--images`, so the correction after CI changed no
    image. Ask for it with `gaia correct <issue> "..." --why "..." --apply`. This comes at the end after any `--instead`
    without `--images`, because `gaia` does not guess if the text asks for an image: if it does not, ignore it.
  - **To see what each answer allowed,** in a project with `visual_checks`: `gaia status <issue>` shows
    `Lets a correction after CI change images` after each answer with `--instead`. One recorded by an earlier version does
    not allow them, and shows `no`.
  - **"what you asked for did not pass" or "what came back is the change that you did not want":** the author's round is over, and the
    checked code is kept. To send it as it was, accept the decision after all with `gaia answer <issue> yes`, once for each one that
    you refused, and then `gaia run <issue>`, which calls no agent. Another `--instead` is not recorded. If you still do not want it, start
    over with `--restart` or, with a pull request open, ask with `gaia correct ... --apply`. A round that only had no time goes on instead.
- **"This task looks too large":** the plan estimates more changed lines than your [`split_above`](configuration.md), and no code was
  written. It is asked once per task, before the other questions of the contract, and only these two answers are recorded:
  - **`gaia answer <issue> split`,** which is what it recommends, ends the task at once and shows the parts, each with a title and
    a text. `gaia` creates no issue: open them yourself, or leave one part in this issue and approve it again. `gaia status <issue>`
    shows them again.
  - **`gaia answer <issue> whole`** and then `gaia run <issue>` go on from the same contract, without planning again. If the
    contract has other questions, they come next, and their answers still make a new one.
  - **In an adjustment,** `split` ends only the adjustment. The pull request stays open and as it was: ask for one part at a
    time with `gaia correct ... --apply`.
  - **If it asks too often or too little,** change `split_above`. The estimate is of the agent, and can be wrong.
- **"the contract came out wrong twice":** nothing was written, and the message says what was wrong. `gaia run <issue>` gives the
  same answer without calling the agent, also after an interruption.
  - **No pull request yet:** make the issue clearer and approve it again, or start over with `--restart`. Both give two new
    attempts.
  - **With a pull request open,** as in an adjustment: it stays as it was. Ask again with `gaia correct ... --apply`.
- **"the difference has ... bytes and the reviewer gets at most 110000":** the code is written and checked, and it is kept, but
  nobody reviewed it and nothing was sent. `gaia run <issue>` measures it again and gives the same answer, without using
  the subscription. No option raises the maximum: split the task.
  - **No pull request yet:** leave one part in the issue, approve it again and run it, which starts over. The other parts go in
    other issues. What was written stays in `change.diff`.
  - **With a pull request open,** as in an adjustment or after a failure in CI: it stays as it was. Ask for one part at a time
    with `gaia correct ... --apply`.
- **"the time ran out during the review":** the code is written and checked, and it is kept. `gaia run <issue>` continues from
  the review, with up to 10 more minutes only for it: nothing is written or checked again. If they also end, the task waits
  again, and nothing adds time by itself. Each time uses more tokens, so from the second one on the message
  also says how to start over, or to ask again if a pull request is open, and how to give up.
- **"... so the review did not end":** it reached another limit, such as the disk of its sandbox or 100 MB of output. The code is written
  and checked, and it is kept. `gaia run <issue>` repeats only the review, which uses more tokens. If it always ends like this, the
  message says how to start over, or to ask again if a pull request is open.
- **"the review did not start":** less than 6 minutes were left, too little for a review to end, so the agent was not called.
  The rest is as above: the checked code is kept, and `gaia run <issue>` gives the review up to 10 minutes. With `--minutes`
  below 6 it does not start then either, and the message says so: run it without that, or with 6 or more.
- **"the limit of ... minute(s) for this task was reached", before the pull request:** the task waits, with the last copy of
  what was written. Each `gaia run <issue>` gives it up to 15 more minutes and goes on from there. Nothing gives time by
  itself. The message also says how to start over or give up.
- **"... MB of disk is free, and gaia needs ... MB":** the task waits, with the last copy of what was written. Free some
  space and run it again. While there is none, it ends at once and does not call the agent.
- **"the limit of ... minute(s) for this task was reached", with a pull request open:** there is no time left to write, for
  example, the fix of a failure in CI. Running it again does not call the agent. Ask for what is missing with `gaia correct
  ... --apply`, which has its own limit of time. If only a lower `--minutes` ended it, the message says so: `gaia run
  <issue>` without it goes on.
- **"has changes that gaia did not make" or "has files that Git ignores":** you worked in the worktree, and `gaia` does not
  touch it. Send or copy what you want to keep. `gaia cancel <issue> --force` deletes the worktree and its local branch.
  Folders that Git ignores as a whole, such as `node_modules/`, or by their content, such as `build/*`, do not count,
  and neither does `.DS_Store`: keep nothing of yours in them, because it is deleted with the worktree and does not come
  back. A folder such as `build/*` still counts if Git keeps more there than one `.gitkeep`.
- **"could not clean up":** start Docker and run it again.

### It says that other users may still have access to a file
`gaia` keeps `~/.local/state/gaia` only for you, and corrects it in every command. This file could not be corrected, usually
because it belongs to another user, such as after a `sudo`. The task goes on. See whose it is with `ls -l`, and take it back:

```bash
sudo chown "$(id -un)" <file>
gaia status      # corrects it, and the warning is gone
```

To check that nothing is open to others, this has to print nothing:

```bash
find ~/.local/state/gaia ! -type l \( -perm -040 -o -perm -020 -o -perm -010 -o -perm -004 -o -perm -002 -o -perm -001 \)
```

## See how the checks and CI went
```bash
gaia status <issue>
```

Each step that ran checks has a line for each one, in order, and `Failed tests` under the ones that did not pass. The waits for CI come after the
steps, one line each: another `gaia run` is another wait. The times are the ones of the clock of this computer.

- **`Failed tests: unknown`:** the names could not be read. The check may not be a test, may have failed before the tests, such as in the build, or uses a
  runner other than `cargo test`, Vitest and Playwright. It may also have been cut, or printed 1 MB or more. The end of the output is in
  `check-*.log`, in the [logs of the attempt](#a-task-stopped).
- **`exit code unknown`:** a signal ended the check, the check was cut, or it was not recorded.
- **`duration unknown` in a wait for CI:** `gaia` died in the middle of it, or is still waiting.
- **Everything `unknown`:** the version that ran it did not record this yet.
- **`cut` in place of the result:** the sandbox ended before the check did, such as by `gaia stop` or by a limit. It says nothing about the
  change. If `gaia` itself was killed or forced to end, that check has no line.

After [going back to an earlier version](#go-back-to-the-previous-version), these details stay in the record and are not shown. What that version
runs is `unknown` later.

## See how long a task waited for you
```bash
gaia status <issue>
```

After the waits for CI comes one line for each time that the task waited for you:

```
Wait for you: question (contract), started 2026-12-31 10:03:20, ended 2026-12-31 12:13:20, duration 2 h 10 min

Wait for you: ci, started 2026-12-31 12:30:00, still going on, duration until now 45 min 12 s
```

- **It ends** with your last missing answer, or when the next `gaia run` starts an attempt or looks at CI. Canceling, starting over, an adjustment or
  a merge that `gaia` sees also end it. A run that stops before that, for the same reason, does not.
- **After a no about security** it still goes on: the task only continues with a yes, or if you start over.
- **`Waits for you: unknown`:** the version that ran it did not record this. With `until` and a time, the ones after it are recorded.
- **`ended unknown`:** an earlier version ended it, after you [went back to it](#go-back-to-the-previous-version).

`gaia report` [adds them up](#see-what-each-project-used-in-a-period).

## See what a task used of this computer
```bash
gaia status <issue>
```

Each step has a line for all its sandboxes together and one for each: `agent`, `agent-diff`, which makes the difference,
`agent-copy`, which makes the copies of the work, `checks`, `review`, and the proxies. `4x` means that 4 had that name. Then come each check and
each long command of the agent.

- **To know if two tasks fit together,** add the highest `peak memory` of `Sandboxes, all together` of each one, and compare it with the
  memory of Docker. This is what they used, not what they may use: `gaia` still only starts a second task if the limits of both fit.
- **`unknown`:** nothing was read. It is not zero. A sandbox that lasted less than a second or two may not be seen, and neither is the memory of a
  short check. If everything is `unknown` in a new step, look at `measure-errors.txt` in the logs of the attempt.
- **`at least`:** a part was not read, and the end of the line says which: sandboxes `not measured`, or how long it was `without a reading`.
  The CPU of `agent-diff` and of `agent-copy`, and the total with them, always say it: what they used after their last reading is not known.
- **`not measured`:** a command of the agent that took less than 10 seconds, or that ran at the same time as another one. One that is
  `in the background` has no known end, so it counts as running until the agent ends, and the ones after it did not run alone.
- **"Docker has no socket on this computer":** the Docker in use is on another one, and only a local one is measured. The task is
  not affected.
- **A `gaia review`** has no task: the last lines say where its `measures.json` is, with the CPU in milliseconds and the rest in bytes.

If a measurement fails, the task goes on without it. After going back to an earlier version, the numbers stay in the record and are not
shown.

## See which sites the agent tried
```bash
cat ~/.local/state/gaia/runs/<run>/sites.log      # `gaia status <issue>` shows the run of each attempt
```

```
agent allowed 41 api.anthropic.com:443
agent refused 2 docs.rs:443
```

Each line has the sandbox, the result, how many times and the site with its port. It is written when the sandbox is destroyed, also by a limit
or by `gaia stop`. It is only on this computer, and no command shows it.

- **`refused`:** the site is not on the list of the project, or the port is not 443. The agent did not reach it. To allow one, put it in
  `domains` in `gaia.toml` and in `allow_domains` in your [`config.toml`](configuration.md). Claude Code also tries some by itself.
- **`allowed`:** it was let through, even if the site did not answer.
- **No file:** nothing was tried, the log is [older](#old-logs) and ends in `.gz`, or the version that ran it did not write it yet.
- **`[removed: ...]` in a name:** it had a part of the token or of a key, or was too long. If it was your token or key, the agent tried to put it in
  the name of a site: look at `events.jsonl`, and revoke it.
- **"the log of its proxy could not be read to the end":** there may have been more sites. Docker did not answer in 5 seconds.

## See what each project used in a period
```bash
gaia report                                         # the last 30 days, today included
gaia report --since 2026-12-01 --until 2026-12-31   # both days included
```

It works from any folder and shows every project of the record with a step, or a wait for you, in the period. With only `--until`, the period is the 30 days that end
there; with only `--since`, it goes until today.

- **What counts** is each step that started in these days, in the local time of this computer. A step that goes past midnight counts whole on
  the day it started.
- **Cost:** what was charged to an API key, the estimate with a subscription and what has no known origin are in different lines, never
  added together. `Without the cost of 1 step(s)` means that the amount is missing that one.
- **Time:** of the agent and of the checks. `unknown in 1 step(s)` means that the real time may be higher. A check that was cut
  adds the time until then. If `gaia` itself died, the check at work left no time, so its step appears as `unknown`. So does a step that
  was cut without a cut check in the record, because an earlier version did not record it.
- **`Waited for you`** is how long the tasks waited for an answer, or for anything only you can solve, such as a failure, a limit or CI that did
  not pass. Then comes each reason, as in the stops below. Each wait counts whole on the day it started, so one that started before the period does not
  appear. Tasks that waited at the same time add up. See [each wait of a task](#see-how-long-a-task-waited-for-you).
  - **`still going on, counted until now`:** those waits did not end yet, so the number grows each time you look.
  - **`unknown in 1 task(s)`:** part of its waits was not recorded, because an earlier version ran it. It is not zero.
  - **Not here:** the waits for CI, for the usage limit and for the queue, and the time after `gaia stop` or after `gaia` died.
- **Stops** have the [kind](architecture.md#the-kind-of-a-stop) that `gaia status` shows:

  | Reason | What happened |
  |---|---|
  | `time`, `disk`, `limit` | The time, the disk or another limit ended |
  | `usage` | The usage limit was reached |
  | `gate` | The contract, the checks or a rule of `gaia` did not pass, and there was no other attempt |
  | `ci` | CI did not pass, did not end or did not start |
  | `finding` | The review found something that stops the change. A correction that did not pass, or did not get to its end because of a limit, the time or the agent, is part of this stop, also after you start over |
  | `question (...)` | It asked you about the contract, its size (`size`), protected files, or a decision that the review found (`review` or `security`). Questions asked together count once, even if you answered at once: `question (review, security)` has both kinds, and so does `question (contract, size)` |
  | `question` | What came back after your answer was still the change that you did not want |
  | `refusal` | The agent refused, or the token of the model was in the change |
  | `interrupted` | `gaia stop`, or `gaia` died, in the middle of a step or between two, such as while it waits for CI |
  | `error` | Something failed, such as Docker or the network, or the agent had nothing to hand in |
  | `other` | Anything else, such as a conflict or a closed pull request |
  | `unknown` | The record does not say why |

- **Stops from before the kinds** keep the name of how the step ended, because nothing guesses the kind: `failed`, `limit`,
  `out of time`, `no space`, `paused`, `refused`, `gave up`, `error` or `waiting`. If the reason was only a text, it is `unknown`.
- **A stop between two steps,** such as CI that did not pass, is only known while it is the current state of the task: earlier ones are
  not counted. Giving up with `gaia cancel` is not a stop.
- **`Still at work`:** a step that did not end yet. It is not a stop, and its cost and time are still `unknown`.
- **Pull requests** are the ones of the tasks with a step in the period, each one once, also with adjustments. They may have been opened before
  it: the date is not recorded.
- **`merge:`** has the commit and the time, in UTC, of the merge in the record. This command does not ask GitHub: a merge appears
  after a `gaia run` or the queue sees it. `none seen` means that no merge was seen until now, and `unknown` is only for a task
  from an earlier version, until GitHub confirms a merge.

## Try the reviewer alone
Everything it reads is in files, and so is the result. It works on the same kinds of project as a task:

```bash
gaia review --base <commit or folder> --diff change.diff --request request.md --contract contract.md \
  --answers answers.md --report report.md --output result.json
```

- **`--base`:** a commit, from inside its project, or a folder with the project **before** the change. The rules and the
  checks come from the `gaia.toml` that is there. In a folder, what `.gitignore` names is left out.
- **`--diff`:** what `git diff --binary` writes. The end counts: a patch cut short is refused. So is one that would show the reviewer more
  than 110,000 bytes, the same maximum of a task: split it.
- **`--answers`:** what the person answered. Leave it out if there were no questions.
- **`--report`:** what the author says. The reviewer gets it only after its first answer.
- **Its time** is the limit of a task, and the reviewer is told how much is left. Here it starts even with less than 6 minutes.
- **`--output`:** a new file. `review` has both answers, `blocking` the numbers of the findings that would stop the
  change, `uses` what each answer cost and how long it took, and `seconds` the whole time. If it fails, `error` says why.
  In `uses`, `paid_by` is `api_key` if the cost was charged, `subscription` if it is an estimate, or `null` if it is not known.
  An answer that was cut, as when the time ends, has the time, turns and tokens read until then, and `null` in what is not known.

It uses the subscription, or the [API key you ask for](#use-an-api-key-in-one-run), the limits and the place of a task: it runs next to one, but not next to two or to another review. It does not reach GitHub or open the
record of the tasks. Its logs are in `~/.local/state/gaia/reviews/runs/<run>`, and not in the folder of the logs of the tasks. They include
[what it used of this computer](#see-what-a-task-used-of-this-computer). If it does not fail, `logs` in the `--output` file has that folder.

## The queue
`gaia queue` goes on with the started tasks and then runs the new issues with `ready`, from the one labeled first, in the `projects` of your [`config.toml`](configuration.md). It works until `gaia stop`, and does not start with the computer. Before a rollback, take `projects` out: the earlier version refuses it.

- **It goes on** with a task that was interrupted, whose pause ended or whose questions you answered, if the issue still has `ready` and the same text. It keeps the `--minutes`, `--attempts` and `--lines` of your last `gaia run`, and never gives time.
- **"3 things wait for you":** no new issue starts while 3 tasks have a pull request without a merge, a question or a failure, old ones too. One without a pull request that is at work in another terminal does not count. Merge, answer, or give up with `gaia cancel <issue>`, in its folder. An approval that failed before its task counts until you approve it again or remove the label.
- **"was cut twice":** `gaia` died twice in that task, also by Ctrl+C or in `gaia run`. See why, then use `gaia run <issue>`. `gaia stop` does not count.
- **"is from an earlier version":** its lower limits are not known. Use `gaia run <issue>` once, with them if you want.
- **It waits** without issues, and while the last reading says that more than 70% of the 5 hour window or 85% of the weekly one is used. A reading counts for 5 hours or 7 days from when it came, even if its step ended later. Without one, a single task starts, unless a usage limit already came back before. With `GAIA_KEYCHAIN` or next to another queue, it does not start.
- **"the usage limit was reached, until it comes back":** nothing starts or goes on before that time, also if you stop the queue and start it again. `gaia run <issue>` does not wait for it, and does not release the queue. When the 5 hour limit comes back, its old reading does not count anymore, even if its step ended after that, but the weekly one still does. What an API key reached does not hold the queue.
- **It stops** after two failures in a row, as without internet (no listed project can be read), and when the usage limit has no known time to come back. A task without time or disk counts as a failure if it has no pull request, and so does an issue that could not be read. A question, a secret in the issue or an open pull request that needs you does not count as a failure.
- **"its task was left as it was":** Docker, GitHub or the server of the project failed, or the agent could not reach the API, as without internet. It was not the task, so the queue stopped. Solve what the message says and start the queue again: it goes on with that task. If it always stops there, give up on it with `gaia cancel <issue>`, in its folder.
- **"the agent could not reach the API":** it did not connect, the connection dropped or the wait ran out. In the queue, start it again when the connection is back. After `gaia run`, the task is `failed`: run it again. An error that the API answered, such as a 503, fails the task in both.
- **"was skipped":** the message says why. Go on with a task that failed, or whose pause has no known end, with `gaia run <issue>`, in its folder. If no task began, as when GitHub did not let the issue be read, approve it again: remove and add the label. Or use `gaia run <issue>`: once it begins the task, the queue does not repeat the old error.

## Two at the same time
Run each one in its own terminal. `gaia run`, `gaia correct --apply`, `gaia review` and `gaia queue`, even while it only waits, take one of two places;
`gaia cancel` takes none, and is refused only while its own issue, or an earlier version of `gaia`, is at work. When one does not start, nothing was spent:

- **"2 are already at work":** wait for one to end. `gaia status` shows the tasks, but not a `gaia review`.
- **"a second task does not fit now":** the message says how much memory of Docker or free disk is missing. Close other
  containers, give Docker more memory, or wait for the first one to end. With the default of 6 GB for each sandbox, two
  tasks need about 14 GB of Docker memory, besides the other containers. A lower `memory` in your
  [`config.toml`](configuration.md) needs less, but the first task counts with what it started with.
- **"an earlier version" or "another version of gaia is at work":** wait for that one to end.

## Stop everything
`gaia stop` works from any folder, says where each issue stopped and how to go on, and starts nothing by itself.

- **"forced to end":** that `gaia` did not answer for 1 minute. A recorded task goes on from the copy before. If its
  task had already ended, the message says how, and `gaia status <issue>` says what is next.
- **"ended by itself":** nobody stopped it. The message has the project and the state of the task, and `gaia status <issue>`, in its
  folder, has the rest. "with no task recorded" or "with no adjustment recorded" means that it ended before that, and only its
  terminal says why.
- **"had not started its task":** run the same command again. If it was `gaia run`, it starts the task, or goes on with the one
  that was there.
- **"before it was recorded" or "starts over":** an adjustment or a review, which `gaia run` does not bring back. Run the same
  command again, with a new `--output` for a review.
- **"still at work" or "an earlier version of gaia is at work":** end that one in its terminal and run `gaia stop` again.

## Old logs
At the end of each `gaia run`, the logs of all but the 20 newest runs are compressed. The first time may take a while, if there are many.
To read one without changing it:

```bash
gzip -dc ~/.local/state/gaia/runs/<run>/events.jsonl.gz | less
```

To delete the ones that are more than 3 years old, of tasks that are done or cancelled, in every project:

```bash
gaia clean          # only lists them
gaia clean --yes    # deletes them, with no way back
```

The record, `change.diff` and `review.json` stay. `gaia status <issue>` then shows the tools and the context of those runs as `unknown`.

- **"could not be compressed and stay as they are":** the message says why, such as no `gzip` or no free disk. The task is not affected,
  and the next `gaia run` tries again.
- **"its issue is being worked on, so its logs stay":** run it again when that `gaia` ends.

## Go back to a copy of the record
`gaia` copies `~/.local/state/gaia/gaia.db`, the only history of the tasks, to `backups/`, next to it. It does so when a stage
begins or while the queue waits, if the last copy is from 24 hours ago or more. The 7 newest stay. The date in each name is in
UTC. Without `gaia` in use there is no new copy, and all of them are on the same disk: losing it loses everything.

Going back loses what came after the copy: newer tasks leave the history, and the others return to the stage where they
were. First run `gaia stop`, and go on only if nothing is still at work.

**If `gaia stop` fails because the record is damaged,** as with "file is not a database" or "database disk image is malformed", it
asked every `gaia` to stop, but does not say if they all did. Do not move anything yet. Look for the ones that are left
(**not tested** on macOS):

```bash
ps -A -ww -o pid= -o args= | grep '[g]aia'
```

Each line has the number of a process and its command. The ones to end are those whose command is `gaia`, with or without a folder
before it, such as `gaia run 12` or `gaia queue`. End each one with Ctrl+C in its terminal, or with `kill <number>`, and run the
command above again. Go on only when none of them is left, and start no other `gaia` until the copy is in place.

Then choose a copy:

```bash
ls ~/.local/state/gaia/backups
```

Put its name in the place of `<copy>`. The current record is kept in a new folder, `before-restore-…`. Its `-wal` and `-shm`
files have to go together, because they would damage the restored one. `mv` fails if there is no record anymore, and that is fine.
`cp -n` does not write over a record that is still there:

```bash
cd ~/.local/state/gaia
OLD=$(mktemp -d before-restore-XXXXXX)
mv gaia.db* "$OLD"/
cp -n "backups/<copy>" gaia.db
```

`gaia status` has to show the tasks. A test runs these commands on Linux; on macOS they were **not tested** by hand. To undo it, stop
everything in the same way, move the `gaia.db*` files out of the way and bring back the ones in `before-restore-…`.

- **Before `gaia run` or `gaia queue`:** look at GitHub for pull requests that the copy does not know. Take `ready` out of
  their issues, or `gaia` may do that work again. Worktrees and branches from after the copy are still there too.
- **"the record could not be copied":** the task goes on, and `gaia` tries again in the next stage. The message says why, such as a
  full disk or a `backups` folder that cannot be written. The older copies stay.
- **Files with other names** in `backups/` are never deleted. To keep a copy for longer, copy it with another name.

## Clean up an abandoned sandbox
`gaia` and the scripts clean up after themselves, and the next `gaia run` cleans up what a crash left. The steps below are
for the scripts in `sandbox/`, which leave something behind only if they are killed by force or the computer shuts down.

```bash
pgrep -fl '(task|test|agent-escape)\.sh'      # is anything still running?
docker ps -a --filter label=gaia --format '{{.Label "gaia"}}  {{.Status}}  {{.Names}}'
```

The first column is the run. If it is not in use, remove only that one:

```bash
RUN=<run>
docker ps -aq --filter "label=gaia=$RUN" | xargs docker rm -fv
docker network ls -q --filter "label=gaia=$RUN" | xargs docker network rm
```

The logs in `~/.local/state/gaia/runs/<run>` are not touched.

## Change the model token
1. Create the new token with `claude setup-token`. **Not tested here.**
2. Store it. The command asks for the value, so it does not end up in the shell history:

   ```bash
   security add-generic-password -U -a "$USER" -s gaia-claude -w
   ```

   On other systems, save it in a file only you can read and set `GAIA_TOKEN_FILE` to its path.
3. Check that it is there, without showing it:

   ```bash
   security find-generic-password -a "$USER" -s gaia-claude >/dev/null && echo found
   ```
4. Run `sandbox/task.sh`, which uses the subscription, to confirm that it works.
5. Revoke the old token in your Claude account. **Not tested here.**

## Use an API key in one run
It charges your Console account for each use, so `gaia` never does it by itself, not even when the subscription runs out.

1. Store the key in a Keychain item of its own, never in `gaia-claude`. The command asks for the value:

   ```bash
   security add-generic-password -U -a "$USER" -s gaia-api -w
   ```
2. Name the item in each run that should use it. Do not `export` the variable: every run would be charged.

   ```bash
   GAIA_KEYCHAIN=gaia-api gaia run 12
   ```

It also works with `gaia correct --apply` and `gaia review`. The next `gaia run` without the variable goes back to the subscription,
even for the same issue. `gaia status <issue>` says which stages were charged to a key and about how much, apart from the
estimates of the subscription. The Console shows what was charged.

- **"does not hold a subscription token":** there is an API key in `gaia-claude` or in `GAIA_TOKEN_FILE`, and the run did not
  ask for it. Nothing was charged. Store the token there again, and the key in an item of its own.
- **`GAIA_TOKEN_FILE` comes before `GAIA_KEYCHAIN`** and only accepts a subscription token. Leave it unset to use a key.
  Without the macOS Keychain, there is no way to use one.

## The GitHub token
With it, `gaia` reaches only the repositories you choose. Without it, `gaia` uses your own login, which reaches everything.

1. On GitHub, create a **fine-grained** personal access token, with an expiration date and only the repositories of your projects:

   | Permission | Access |
   |---|---|
   | Contents, Pull requests | Read and write |
   | Issues, Actions, Commit statuses | Read |

   Do not add Workflows. GitHub then refuses a change to `.github/workflows/`, and you send that one yourself.
2. Store it. The command asks for the value:

   ```bash
   security add-generic-password -U -a "$USER" -s gaia-github -w
   ```

   On other systems, save it in a file only you can read and set `GAIA_GITHUB_TOKEN_FILE` to its path. A `GH_TOKEN` that is
   already set comes before both.
3. Run any task. The warning about your own login is gone.

`gaia` warns when 14 days or less are left. To change the token, repeat the steps and delete the old one on GitHub.

`gaia` gives it only to `gh` and to the Git commands that reach GitHub. Those go over HTTPS, even if `origin` uses SSH, and your
Git configuration does not change.

## Protected files at the merge
With `ask_protected = "merge"`, a change to the files in `protected` goes to a pull request without a question, and the check
`protected` holds the merge until you approve it. **What is lost:** the code is on GitHub, and runs in CI, before you look at it. If CI
gives secrets to a script that is in `protected`, think twice.

### Turn it on
In this order, because **nothing holds the merge before step 3:**

1. Have the check on the default branch: `.github/workflows/rules.yml` and `scripts/rules.sh`. In another project, copy the job `protected`, with the
   events at the top of the file, and the script. If an Actions policy limits `pull_request_target`, allow that file.
2. Create the label:

   ```bash
   gh label create protected-approved --description "The protected files of this pull request were read"
   ```
3. Require the check `protected` on the base branch: on GitHub, in Settings > Rules > Rulesets, under "Require status checks to pass". In a
   pull request that was already open, it only starts after an event, such as a new commit or an edit.
4. Put `ask_protected = "merge"` in `gaia.toml`, on the base branch. It is for the tasks that start after that.

To turn it off, take out the option first. Approve or close the pull requests that are marked, and only then stop requiring the check.

### Approve
Read the files of the list, at the top of the pull request, in its latest commit. Then add the label. `gaia` never does it:

```bash
gh pr edit <number> --add-label protected-approved
```

- **The check fails and the label is there:** a new commit, an edit of the title or the text, or another label came after it. Read what
  changed, remove the label and add it again:

  ```bash
  gh pr edit <number> --remove-label protected-approved
  gh pr edit <number> --add-label protected-approved
  ```
- **"Only `protected` did not pass, because it waits for you":** the task is done. What is missing is your approval and the merge.
- **The task still asks before sending:** the file is on the fixed list, such as `.github/`, `gaia.toml` or `AGENTS.md`, or the task started before the option.
- **Who can approve:** anyone who can add labels in the repository. Who can edit the text can also take the mark off.
- **A pull request that `gaia` did not open has no mark,** so this check passes in it.

## CI is stuck
```bash
gh pr checks <number>
gh run list --branch <branch>
```

- **A required check is waiting for a machine:** cancel it and run it again.

  ```bash
  gh run cancel <run-id>
  gh run rerun <run-id> --failed
  ```
- **"This one did not run", next to a visual check that failed:** CI skipped it, so none of its images was compared. Run it
  too before you decide.
- **The pull request has conflicts:** CI does not start, and `gaia` says which files conflict. Merge the base into the branch,
  solve them and push. Then do what the message says: run `gaia run <issue>` again, or ask for the adjustment again.
- **"no CI check showed up":** GitHub listed no check for about 30 minutes, and none is required. The one of
  [protected files](#protected-files-at-the-merge) does not count, even if it passed. If the project has CI, see
  why it did not start, for example with `gh run list`, and run `gaia run <issue>` again. If it has none, set
  `allow_no_ci_checks = true` in `gaia.toml`, on the base branch. It is only for new tasks: to end this one, review and
  merge the pull request, then run `gaia run <issue>`.
- **"gh pr checks failed", "the answer of gh pr checks could not be read" or "gave a result that gaia does not know":** nothing
  is known about CI, so the task fails instead of passing. Run the first command above to see the error, solve it and run
  `gaia run <issue>`: it looks at CI again, without calling the agent. If only the answer is not understood, update `gh` or
  `gaia`.
- **The branch is out of date:** `gh pr update-branch <number>`. The checks run again.

## A required check never starts
Compare what `main` requires with what the pull request reports:

```bash
gh api 'repos/{owner}/{repo}/rules/branches/main' \
  --jq '.[] | select(.type == "required_status_checks") | .parameters.required_status_checks[].context'
gh pr checks <number>
```

| What you see | Likely cause | What to do |
|---|---|---|
| A required name that no job reports | The job was renamed, or the branch predates the rename | Update the branch. If the name changed on `main`, change it in the ruleset too |
| `rules` fails before starting | The Actions policy does not allow `pull_request_target` in that file | Check the file in the policy, with the commands below |
| `rules` fails because of the title or text | The rule worked | Fix the title or text. The check runs again by itself |
| `protected` fails | The pull request changes protected files, and nobody approved its latest version | Read them and [approve](#approve) |

```bash
gh api 'repos/{owner}/{repo}/actions/policies' --jq '.policies[] | "\(.id) \(.name)"'
gh api 'repos/{owner}/{repo}/actions/policies/<id>' --jq '.conditions.workflow_path.include'
```

Do not remove a required check to unblock a merge. Change the name, keeping the same number of checks.
