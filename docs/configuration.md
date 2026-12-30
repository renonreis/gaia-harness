# Configuration

**English** · [Português (Brasil)](configuration.pt-BR.md)

## `gaia.toml`: the project's file, at the root of the repository
- `base = "develop"`: branch to start from and to open the pull request against. Default: the default branch, which is also where this option is read from. `gaia run --base` comes first.
- `language = "Portuguese"`: language of commits and pull requests. Default: English.
- `checks = ["npm test"]`: commands that have to pass, in order. Default: format, lint and tests with `cargo` in a Rust project; required in any other.
- `visual_checks = ["Visual regression"]`: names of the CI checks that compare images, as they appear in the pull request. When only these fail, the task waits for the person, with the new images, the ones that differ and the files compared, and the agent does not try to fix it. When something else fails too, the agent gets only the other logs, and the fix may not change an image, unless you asked for something else with `--instead`. If one of these checks is skipped, no image was compared, so the task waits too. They come from the log of Playwright, as it writes them; with another tool, or without the log, `gaia` says that it does not know. They have to pass even if GitHub does not require them, so a name that never shows up also makes the task wait. Default: none.
- `allow_no_ci_checks = true`: says that the project has no CI, so a pull request without any check may end the task, after 7 looks in a row, about 2 minutes, without one. Without this option, the task waits for the person after about 30 minutes. It never excuses a check that GitHub requires, one in `visual_checks` or one that shows up in the pull request during those looks, and an error of GitHub is never taken for a project without checks. Do not set it if the project has CI: checks that take longer than that to show up would not be waited for. It is only for new tasks, because each one keeps the rules it started with. An earlier version of `gaia` refuses this option. Default: `false`.
- `domains = ["example.com"]`: domains the agent needs, besides the model and the packages (crates.io or npm). This only asks: the task stops unless the person has each one in `allow_domains`. Default: none.
- `sensitive = ["src/auth/"]`: folders (ending in `/`) or files that make a change high risk, besides the built-in ones. Default: none.
- `protected = ["scripts/"]`: folders or files whose changes wait for the person before being sent, and are high risk, besides the built-in ones. Default: none.
- Limits, which can only lower the person's; a higher value has no effect. Default: the person's limit. `limits.minutes = 20`: time of agent, checks and review, all attempts together. `limits.attempts = 2`: times the code may be written before giving up; a failure in CI gets one more, and so does a serious finding of the review. `limits.lines = 200`: added and removed lines, binary files included, lock files aside.

## `config.toml`: the personal file, in `~/.config/gaia/`
The same folder may have `preferences.md` and `golden-paths/`, explained in the [README](../README.md#configuration).

- `model = "claude-opus-5-6"`: model the agent uses. Default: the one in the example.
- `effort = "high"`: how much the model thinks, as in the `--effort` option of Claude Code. Default: `medium`.
- `contract_language = "Portuguese"`: language of the contract and its questions. Default: the language of the issue.
- `ready_label = "approved"`: label that marks an issue as ready. Default: `ready`.
- `allow_domains = ["example.com"]`: domains a project may use if it asks for them. Default: none.
- `notify = ["notify-send", "gaia"]`: command that receives each warning as its last argument. Default: a notification on macOS, nothing elsewhere.
- `projects = ["/home/me/project"]`: whole paths of the folders whose started tasks and approved issues `gaia queue` takes. Default: none, and the queue does not start. An earlier version of `gaia` refuses this option.
- `cpus = 4`: CPUs of each sandbox, in Rust and web projects, as a whole number from 1. With more than Docker has, the task stops and says how many there are. Default: the one in the example. `GAIA_CPUS`, in the environment, comes first.
- `memory = "6g"`: memory of each sandbox, as a whole number above zero with `g` or `m`. With more than Docker has, the task stops and says how much there is. A [second task](runbook.md#two-at-the-same-time) needs room for both. Default: the one in the example. `GAIA_MEMORY`, in the environment, comes first.
- `cpus` and `memory` are only for this file, because the computer is yours: `gaia.toml` refuses them. A change is for the next command; a `gaia` at work, the queue too, keeps what it started with. An earlier version of `gaia` refuses both options.
- Limits, for every project; these may be above the default. For one task, `gaia run --minutes`, `--attempts` and `--lines` can only lower them; `gaia queue` and `gaia correct --apply` keep what the last `gaia run` of the task lowered. `limits.minutes = 60`: time of agent, checks and review, all attempts together. If it ends before the pull request, each `gaia run` gives up to 15 more minutes, or 10 only for the review if that is what was missing, or fewer with `--minutes`. A review needs 6 minutes to start: with a lower limit here or in the project, it only runs in that extra time, and with a `--minutes` below 6 it does not run at all. Default: 30. `limits.attempts = 5`: times the code may be written before giving up; a failure in CI gets one more, and so does a serious finding of the review. Default: 3. `limits.lines = 500`: added and removed lines, binary files included, lock files aside. Default: 400.
