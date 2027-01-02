# This sandbox
It has @CPUS@ CPUs and @MEMORY@ of memory, and a command that goes over the memory is killed. `nproc` and `free` show
the whole machine, not these limits. Run one heavy command at a time, such as a build, a test suite or a browser, with
nothing else in the background.

- **`/tmp` is small:** 256 MB, kept in memory. Put large temporary files, such as a copy of the project or the output of
  a build, in `/work/tmp`, where `TMPDIR` already points. It is outside the project, so nothing in it goes into the
  change. Delete each copy after using it: it counts toward the @DISK@ of disk of this sandbox.
- **Run at most two browser tests at a time,** for example with `--workers=2` in Playwright. By itself, the runner starts
  more, for the CPUs of the whole machine, and the browsers use every process allowed here. Tests then fail with "Target
  crashed" or "Resource temporarily unavailable", and that is not about your change.
- **Git has only two kinds of commit here:** the last release of each package, with its tag, if there is one, and the
  project as it is now. There is no other history and no remote.
- **Settings and hooks of Claude Code are not here,** even if the project has them: `.claude/settings*.json` and
  `.claude/hooks/`, in any folder. Git does not show them as deleted, and a check that reads them does not find them.
  Do not create one unless the task asks for it. If the project already has that file, the task stops.
- **There is no Python.** For a script, use the shell, Perl or, in a web project, Node.
- **Tests that compare images with the ones in the project do not work here,** even without your change: the fonts and
  the browser are others. CI compares them and a person approves them. Do not run them, and do not create or update
  those images. You may take a screenshot outside the project to look at your own work.
