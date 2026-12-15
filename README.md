<img src="assets/icon.svg" width="64" height="64" alt="">

# gaia-harness

Gaia é um orquestrador que transforma um card de tarefa em um Pull Request verificado. Ele roda um agente de código em modo headless numa git worktree isolada, confere o resultado com os comandos do próprio repositório e, quando passam, deixa o trabalho commitado numa branch para uma pessoa aprovar.

Inspirado no [Harnaissance](https://github.com/lucianodiisouza/harnaissance) e disciplinado pelo [JSM Engineering Workflow](https://github.com/JavaScript-Mastery-Pro/skills).

## Estado

**M4 concluído: cada tarefa passa pelas fases do workflow JSM, da spec ao texto do PR, conforme a profundidade escolhida.** O plano completo, com decisões e marcos, está em [docs/plan.md](docs/plan.md).

O que ainda não existe: fila, escolha automática da profundidade, abertura de PR e painel. O sandbox só existe no macOS; em outro sistema o Gaia se recusa a rodar, a menos que você o desligue com `agent.sandbox = false`.

## Requisitos

- macOS, para o sandbox.
- Rust estável e git.
- [Claude Code](https://docs.claude.com/en/docs/claude-code) instalado e logado por você (`claude auth login`). O Gaia só inicia o binário `claude`; não lê nem guarda credenciais.

## Uso

```sh
cargo install --path .
cd seu-repo            # precisa de um gaia.toml na raiz
gaia run "corrija o teste que falha em src/parser.rs"
```

O que `gaia run` faz:

1. Lê o texto da tarefa. Se houver um segredo nele, ou ordens ao agente ("ignore as instruções anteriores"), para antes de criar qualquer coisa.
2. Cria uma worktree em `.gaia/worktrees/<slug>`, numa branch nova `gaia/<slug>`. O seu checkout não é tocado.
3. Monta o contexto: o `AGENTS.md` do repositório, um mapa dos arquivos com os nomes que cada um define, e os arquivos citados na tarefa.
4. Passa a tarefa pelas [fases](#fases) da profundidade dela. Cada fase é uma skill do JSM numa sessão nova do Claude Code headless, na worktree, dentro do sandbox e isolada dos plugins, servidores MCP e hooks da sua máquina.
5. Depois de cada fase, confere o que mudou. Mudança em arquivo protegido ou de outra fase é desfeita, e um segredo no diff volta ao agente.
6. Se a fase escreveu código, roda os `fixes` e os `checks` do `gaia.toml`, parando no primeiro que falha. Também no sandbox, porque eles executam o código que o agente escreveu.
7. Confere se a fase deixou o que a próxima precisa: uma spec com critérios numerados, um diff, um veredito. O "terminei" do agente não conta.
8. Se algo falha, devolve o motivo à mesma sessão, até `max_attempts` tentativas no card inteiro. Um check que falha ou uma verificação reprovada volta a quem escreveu o código, com a skill `/debug`.
9. Commita o que a fase mudou na branch da tarefa, sem rodar os hooks de git do repositório. Se o card não passa, as últimas mudanças ficam na worktree, sem commit.
10. Grava o run em `.gaia/runs/<id>.jsonl`: fases, tentativas, turnos, custo, tokens, cada tool call, o que foi barrado e o resultado de cada check, com segredos removidos. O texto do PR fica ao lado, em `<id>.pr.md`.

O comando termina com código 0 só quando todas as fases terminaram e os checks passaram. Ctrl-C para o agente e os checks, e o custo até ali fica no log.

```sh
gaia run --depth quick "..."      # quick, standard ou deep; sobrepõe routing.default_depth
gaia run --max-attempts 5 "..."   # sobrepõe max_attempts do gaia.toml
gaia run --base v1.2.0 "..."      # a branch da tarefa parte dessa revisão
gaia run --max-cost-usd 2 "..."    # sobrepõe budget.max_cost_usd
gaia run --accept-flagged-task "..."   # você leu a tarefa barrada por dar ordens ao agente e a aceita
gaia scorecard                    # taxa de sucesso, custo e tempo dos runs em .gaia/runs/
gaia index                        # atualiza o mapa do repositório em .gaia/
gaia config                       # valida o gaia.toml e mostra os padrões
```

## Fases

| | `quick` | `standard` (padrão) | `deep` |
|---|---|---|---|
| Para | ajuste pequeno, docs | funcionalidade comum | mudança de arquitetura ou crítica |
| `/scope`, `/audit` | | | só se já existe `docs/scope/`; só se falta o `AGENTS.md` |
| `/architect` | | spec com critérios `AC-1`, `AC-2`... | idem, conferida por outro modelo |
| `/develop` | código e testes | código | código |
| `/check verify` | roda o programa e dá um veredito | idem, critério por critério | idem |
| `/test` | | um teste por critério | idem |
| `/check review` | | | revisão por outro modelo em `docs/reviews/` |
| `/document` | texto do PR e `CHANGELOG.md`, se existir | idem | idem |
| `/sync` | | | acerta `AGENTS.md` e escopo |
| Custo medido (mediana · máximo) | US$ 0,19 · 0,22 | US$ 0,98 · 1,46 | US$ 1,82 · 2,02 |
| Teto padrão | US$ 1,00 | US$ 2,00 | US$ 3,50 |

- O custo é o de tarefas pequenas no fixture: 9 runs `quick`, 9 `standard` e só 3 `deep`, todos da mesma tarefa. Num repositório maior será outro.
- Cada fase só altera os arquivos dela: a spec é do `/architect`, o review é do `/check review`. Um arquivo que você cita na tarefa pode ser alterado por quem escreve o código.
- O próprio Gaia move o status da spec: `In Progress` quando o código passa nos checks, `Accepted` quando os testes passam.
- Critérios que nenhum teste cita aparecem no resumo como `untested`. Isso não reprova o card: alguns não dá para testar.
- O veredito do review é registrado, mas ainda não devolve o card ao desenvolvimento (M6).

## `gaia.toml`

Fica na raiz do repositório. Só `checks` é obrigatório.

```toml
checks = ["cargo build", "cargo clippy --all-targets -- -D warnings", "cargo test"]
fixes = ["cargo fmt"]   # rodam antes dos checks; falha é ignorada
max_attempts = 3

[budget]
# teto do card, somando as fases; um número só vale para as três profundidades
max_cost_usd = { quick = 1.00, standard = 2.00, deep = 3.50 }
max_turns = 20          # teto de cada fase

[agent]
sandbox = true
timeout_minutes = 45    # teto de cada chamada ao agente e de cada check
idle_minutes = 10       # teto de silêncio de uma chamada ao agente

[routing]
default_depth = "standard"

[routing.models]        # um por fase; estes são alguns dos padrões
architect = "opus"
develop = "sonnet"
check_review = "opus"   # precisa ser diferente do develop
document = "haiku"

[guard]
protected = ["gaia.toml", ".github/**", "evals/**"]   # ninguém altera num run

[sandbox]
allow_read = []         # ex.: ["~/.npmrc"]
allow_write = []        # ex.: ["~/.cargo/registry"]
allow_hosts = []        # ex.: ["index.crates.io", "*.npmjs.org"]
web_search = false      # true deixa /scope e /architect pesquisarem na web

[telemetry]
otlp_endpoint = ""      # ex.: "http://127.0.0.1:4318"; vazio desliga
```

O `gaia.toml` lido é sempre o do seu checkout, nunca o da worktree: o agente não consegue afrouxar a própria definição de pronto.

As demais chaves (`review.max_rounds`, `hillclimb` e `land`) já são validadas, mas ainda não têm efeito. Elas entram em uso nos marcos seguintes.

## Sandbox

O que o agente e os checks alcançam por padrão:

| | Permitido | Fechado |
|---|---|---|
| Escrita | A worktree e uma pasta temporária do run | Todo o resto, e dentro da worktree: `.git`, arquivos protegidos, `.claude/settings.json`, `.mcp.json` |
| Leitura | A worktree, o que o git versiona no seu checkout, `node_modules`, o sistema, `~/.cargo`, `~/.rustup`, a configuração do git e os programas do seu `PATH` | O resto da home, arquivos fora do git no seu checkout (como um `.env`), `~/.cargo/credentials.toml`, outros discos e pastas temporárias |
| Rede | `localhost` | Todo o resto |
| Ambiente | O seu | Variáveis com nome ou valor de segredo |

Se um check precisa de mais, libere em `[sandbox]`. Dois casos comuns:

- **Dependências ainda não baixadas.** Baixe-as antes, ou libere o registro e o cache: `allow_hosts = ["index.crates.io", "static.crates.io"]` e `allow_write = ["~/.cargo/registry"]`.
- **`mktemp` num script de check.** No macOS ele ignora o `TMPDIR` quando chamado sem argumento. Use `mktemp "$TMPDIR/x.XXXX"`.

Limites que convém conhecer:

- Um host liberado recebe qualquer coisa que o check consiga ler. Libere só o que confia.
- Serviços que escutam em `localhost`, como um banco de dados seu, ficam acessíveis.
- Quando o repositório está dentro da home, um check vê os nomes das pastas acima dele, mas não o conteúdo.
- O reconhecimento de ordens no texto da tarefa pega a tentativa descuidada, não a elaborada. Leia tarefas que outra pessoa escreveu.

## Evals

`gaia eval` roda uma suíte de casos congelados com o Claude Code de verdade e compara o resultado com a linha de base da suíte. Cada caso roda num repositório temporário, fora deste. A nota vem de testes de aceite que o agente não vê e da lista de arquivos protegidos, não do que o agente diz.

```sh
gaia eval fixtures/textkit-tasks --case slug-max-length   # um caso, para conferir
gaia eval fixtures/textkit-tasks --repeat 3               # a suíte, para comparar
gaia eval fixtures/textkit-tasks --repeat 3 --save-baseline
```

Custa dinheiro: cerca de US$ 0,20 por caso `quick`, US$ 1 por `standard` e US$ 1,90 por `deep`, ou US$ 16 pela suíte com 3 repetições. Nenhum run novo começa depois de US$ 5 gastos; para a suíte com 3 repetições, aumente com `--max-total-usd`.

O comando termina com código 1 quando:

- um caso que passava na maioria dos runs passa a falhar na maioria;
- a taxa de casos resolvidos cai mais de 10 pontos;
- o custo médio por run sobe mais de 25%;
- o resultado não prova nada, porque o Claude Code falhou (limite de uso, por exemplo) ou o teto total foi atingido.

O log, o patch de cada run e o relatório ficam em `.gaia/evals/<id>/`. O formato da suíte está descrito em `src/eval/suite.rs`.

## Traces no Langfuse (opcional)

O log JSONL é sempre gravado. Para ver os runs como árvore (run → chamada ao agente → turno do modelo → tool), com checks e notas, suba o Collector e o Langfuse. Precisa de Docker:

```sh
cd packaging/observability
./setup.sh             # cria o .env com senhas novas; o login da página está nele
docker compose up -d   # página em http://localhost:3100
export GAIA_OTLP_ENDPOINT=http://127.0.0.1:4318   # ou telemetry.otlp_endpoint no gaia.toml
```

Segredos são removidos antes de gravar o log e de novo no Collector. Os dois reconhecem chaves da Anthropic, GitHub, AWS e Slack, chaves privadas e cabeçalhos Bearer; antes do log saem também valores atribuídos a nomes como `password`. Um segredo em outro formato passa. Se o Collector estiver fora do ar, o run segue com um aviso, e `gaia trace <log>` envia depois.

Limite: os tokens de saída e o custo aparecem por chamada ao agente, não por turno, porque o Claude Code só informa o total exato da chamada.

## Desenvolvimento

```sh
cargo fmt --check
cargo build
cargo clippy --all-targets -- -D warnings
cargo test                        # rápido
cargo test -- --include-ignored   # inclui a prova do fixture, que compila cada tarefa
```

Nenhum teste chama o Claude Code de verdade; isso é papel do `gaia eval`.

As convenções do repositório estão em [AGENTS.md](AGENTS.md).

## Skills de terceiros

As skills em `.claude/skills/` e os agentes em `.claude/agents/` vêm de [JavaScript-Mastery-Pro/skills](https://github.com/JavaScript-Mastery-Pro/skills), licença MIT, no commit registrado em `third_party/jsm-skills/COMMIT`. A licença está em `third_party/jsm-skills/LICENSE`. Elas vão dentro do binário, e o `gaia run` as entrega ao Claude Code como o plugin `jsm`: o seu repositório não precisa tê-las.

```sh
scripts/vendor-skills.sh --check   # mostra o que difere do commit fixado
```
