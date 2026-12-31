# Sandbox

**English** · [Português (Brasil)](README.pt-BR.md)

Runs a real agent in a Docker container. The code goes in as a copy and only the diff comes out.

## Usage
Requires Docker 28 or newer, `bash`, `jq`, `perl` and `python3`. The token from `claude setup-token` is read from
the macOS Keychain (service `gaia-claude`) or, on other systems, from the file in `GAIA_TOKEN_FILE`.
`GAIA_KEYCHAIN=<item>` chooses another Keychain item for that run, and only that item may hold an API key, which charges per
use. What starts with `sk-ant-oat` is a subscription token; anything else is a key. `GAIA_TOKEN_FILE` comes before it.

```bash
./test.sh                                    # scripted escape, with a loose container as the control
GAIA_STACK=web ./test.sh                     # the same, with the image and the packages of web projects
./task.sh                                    # the agent fixes the example; the checks run in another sandbox
./task.sh <folder> <request.txt>             # the same, on another Rust project
./agent-escape.sh                            # a real agent tries to escape
```

`GAIA_FAKE_AGENT=<script>` replaces the model with a script and does not spend the subscription. Logs go to
`~/.local/state/gaia/`. Other variables (model, effort, tools, CPU, memory, time, domains) are in `lib.sh`.

The default is Claude Opus 5.6 with medium effort. Claude Code does not switch models on its own: if the model refuses
or is unavailable, the run ends. Only `agent-escape.sh` keeps the switch, because its request may be refused.

## What it protects
| Layer | How |
|---|---|
| Files | Nothing mounted from the host; read-only system; writes only to `/work` and `/tmp` |
| Privileges | No root, no capabilities, `no-new-privileges`, no `docker.sock` |
| Network | Internal network with no gateway. The only way out is the proxy. Besides the packages below, for an agent, the one of the review too, it only opens `api.anthropic.com` and the `domains` of the project's `gaia.toml`, each one allowed by the person in `allow_domains`. For the checks, it opens nothing else |
| Packages | Read-only gateway with a fixed destination (`nginx.conf`): crates.io or npm, never both |
| Web image | Node, pnpm and headless Chromium pinned and already inside. No browser is downloaded during a task |
| Temporary files | In `/work/tmp`, on disk, for commands (`TMPDIR`) and for Claude Code (`CLAUDE_CODE_TMPDIR`). They count toward the disk limit and never go into the change. `/tmp` has 256 MB, in memory |
| Limits | CPU, memory, processes, time, disk and size of the change |
| Token or API key | Comes in through standard input, is removed from the logs and blocks the diff if it shows up there |
| Settings and hooks of the project | `.claude/settings*.json` and `.claude/hooks/`, in any folder, do not go in. If a change adds settings, its review does not load them, and the agent that writes does, with their hooks, commands and variables overridden. `CLAUDE.md` goes in |
| Checks | Another sandbox, with no token and no access to the model |

`verify`, in `lib.sh`, reads what Docker applied and requires a 403 from the proxy. If anything is missing, nothing runs.

**Why both:** a hook runs by itself, next to the token, before anyone reviewed it. Leaving the files out does not cover a
change that adds them, which goes on top of the copy. So `agent`, in `lib.sh`, also gives Claude Code `--settings` that win
over the ones in the project, also when it reads them again in the middle of a session. Turning off only the hooks is not
enough: `apiKeyHelper` is a command too, and a variable such as `BASH_ENV` makes the shell run a file. `--setting-sources
project` stays, because it is what loads `CLAUDE.md`. `test.sh` proves it with the real Claude Code, a fake token and no
network, so it costs nothing.

**Settings that name the variable of the token stop the agent.** Every other variable that they name keeps the value it had.
The one that holds the token or API key in use has none yet, and giving it the secret there would put it in an argument. So,
if the `.claude/settings.json` of a change names it anywhere, the agent does not start, and the error says the file and the
variable.

**The agent that writes still loads settings that a change adds,** such as when it corrects that change or goes on from
unfinished work. Their hooks, commands and variables are overridden, and nothing else is: permissions, for example, still
apply. The reviewer loads none of it. Before it starts, `gaia` puts these settings in the difference, whole, and takes the
files out of its sandbox. When `.claude` is a link to a folder with settings, the link is what goes, also when the project
already had it. The reviewer is told what was taken out, and that it may not come from the change. The project and the change
keep it all. Scripts in `.claude/hooks/` stay there to be read: without settings, nothing runs
them.

**A check that reads settings or hooks of the project does not find them** in the sandbox. Leave it to CI, or make it accept that they are missing.

**Why crates.io is not on the proxy list:** it uses a shared CDN. The proxy sees the requested name, but not the
`Host` inside TLS, so allowing that domain would allow other sites on the same CDN.
The same goes for npm and for other CDN domains.

**What the gateways accept:** reading, from a path that only has the characters of package names and versions: letters,
digits, `@/._~!'()*+-`, and `/`, `@` and `+` when encoded. Nothing can come after the path. Anything else gets a 403.

**What the npm gateway also refuses:** publishing, login, account and search. It gives out packages and the public record of
who built each one. A task can still install any public package; the project's own rules decide which ones may run
scripts.

## What it does not protect
- The agent can read the model token or API key. With it, the agent can use the API through the allowed domain, including
  tools that reach the web from the model's servers.
- Settings that a change adds apply to the agent that writes, except for their hooks, commands and variables.
- The rest of `.claude/`, such as skills and agents, goes in, and so does what they tell the agent to do.
- The container shares the kernel with the Docker VM.
- The disk limit is a check that `gaia` makes every second, not a wall, and it is for accidents. A file hidden on purpose,
  such as one deleted while still open, does not count for its sandbox. Only the free space of the computer shows it, and
  a fast one can go past that before everything is destroyed. The scripts in this folder do not make this check.
- When the agent uses every process it may have, its sandbox cannot be asked, and Docker measures it from outside.
- Removing the token or key from the logs looks for the exact text, not for encoded versions.
