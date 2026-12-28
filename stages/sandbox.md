# This sandbox
It has @CPUS@ CPUs and @MEMORY@ of memory, and a command that goes over the memory is killed. `nproc` and `free` show
the whole machine, not these limits. Run one heavy command at a time, such as a build, a test suite or a browser, with
nothing else in the background.

- **Git has only two kinds of commit here:** the last release of each package, with its tag, if there is one, and the
  project as it is now. There is no other history and no remote.
- **There is no Python.** For a script, use the shell, Perl or, in a web project, Node.
- **Tests that compare images with the ones in the project do not work here,** even without your change: the fonts and
  the browser are others. CI compares them and a person approves them. Do not run them, and do not create or update
  those images. You may take a screenshot outside the project to look at your own work.
