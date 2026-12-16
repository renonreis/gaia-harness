<img src="assets/icon.svg" width="64" height="64" alt="">

# gaia-harness

Gaia é um orquestrador que transforma um card de tarefa em um Pull Request verificado. Ele roda um agente de código em modo headless numa git worktree isolada, confere o resultado com os comandos do próprio repositório e, quando passam, abre um Pull Request para uma pessoa aprovar.

Inspirado no [Harnaissance](https://github.com/lucianodiisouza/harnaissance) e disciplinado pelo [JSM Engineering Workflow](https://github.com/JavaScript-Mastery-Pro/skills).

## Estado

**M6 concluído: você enfileira cards, o worker roda vários em paralelo e abre um PR para cada um. Nos cards `deep`, outro modelo revisa a mudança e a devolve para correção antes do PR.** O merge é sempre seu. O plano completo, com decisões e marcos, está em [docs/plan.md](docs/plan.md).

O que ainda não existe: painel e ciclo de melhoria. O sandbox só existe no macOS; em outro sistema o Gaia se recusa a rodar, a menos que você o desligue com `agent.sandbox = false`.

## Requisitos

- macOS, para o sandbox.
- Rust estável e git.
- [Claude Code](https://docs.claude.com/en/docs/claude-code) instalado e logado por você (`claude auth login`). O Gaia só inicia o binário `claude`; não lê nem guarda credenciais.
- Para a fila: [GitHub CLI](https://cli.github.com) logado (`gh auth login`) e um remoto no GitHub.

## Uso

```sh
cargo install --path .
cd seu-repo            # precisa de um gaia.toml na raiz
gaia run "corrija o teste que falha em src/parser.rs"   # uma tarefa, agora, até uma branch
gaia task add "corrija o teste que falha em src/parser.rs" --release   # ou na fila, até um PR
gaia worker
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
gaia run --depth quick "..."      # quick, standard ou deep; sobrepõe as regras de routing
gaia run --max-attempts 5 "..."   # sobrepõe max_attempts do gaia.toml
gaia run --base v1.2.0 "..."      # a branch da tarefa parte dessa revisão
gaia run --max-cost-usd 2 "..."    # sobrepõe budget.max_cost_usd
gaia run --accept-flagged-task "..."   # você leu a tarefa barrada por dar ordens ao agente e a aceita
gaia scorecard                    # taxa de sucesso, custo e tempo dos runs em .gaia/runs/
gaia index                        # atualiza o mapa do repositório em .gaia/
gaia config                       # valida o gaia.toml e mostra os padrões
```

## Fila

```sh
gaia task add "título e descrição" --label bug   # no backlog; a primeira linha é o título
gaia task release 3             # do backlog para a fila
gaia task hold 3                # da fila de volta ao backlog, se ainda não começou
gaia task add "título" --release   # direto na fila
gaia task list                  # estado de cada card e gasto das últimas 24 horas
gaia task show 3                # o texto, os runs, onde parou, o que você respondeu, o custo e o PR
gaia task approve 3             # aprova a spec de um card deep que espera
gaia task reply 3 "use o nome antigo"   # responde a um card parado, que continua de onde parou
gaia task retry 3               # de volta à fila, do zero, se falhou ou foi rejeitado
gaia task remove 3              # sai do quadro e da fila, mas fica guardado com os runs
gaia task list --removed        # os cards removidos
gaia task restore 3             # volta ao quadro, no estado em que estava
gaia task sync                  # consulta os PRs agora; o worker faz isso a cada minuto
gaia worker                     # trabalha até você parar; veja Interrupções
gaia worker --until-empty       # termina quando a fila esvazia
```

```text
ready → running → review → done         o PR foi mesclado
   ↑        │  │      └──→ rejected     o PR foi fechado sem merge
   │        │  └──→ waiting             um card deep espera a aprovação da spec
   └────────┴→ failed                   gaia task reply continua; gaia task retry recomeça
```

- **Paralelismo.** Até `queue.max_parallel` cards ao mesmo tempo, cada um na sua worktree, a partir do último commit de `land.base` no remoto. Cards que mexem no mesmo trecho geram PRs em conflito; resolver é com você. Tudo roda com prioridade baixa, para a máquina continuar utilizável.
- **Publicação.** O Gaia envia o commit que passou e abre o PR. O texto é o da fase `/document`, com uma linha do que o Gaia conferiu, incluindo critérios que nenhum teste cita. A worktree é removida e a branch fica; a de um card que falhou continua lá para você olhar. Se o PR não abre, o `retry` só publica, sem rodar o card de novo.
- **Teto diário.** Quando o gasto das últimas 24 horas chega a US$ 20, nenhum card novo começa; os que estão rodando terminam. `gaia run` e `gaia eval` contam para o teto, mas não param nele. O valor é da máquina inteira, em `~/.gaia/config.toml`:

  ```toml
  max_daily_usd = 20.0
  ```

- **Limite de uso da sua conta.** O card volta à fila, sem contar como falha, e o worker espera o limite voltar. Depois ele continua de onde parou, na mesma worktree.
- **Parar e responder.** Um card `deep` para depois de escrever a spec, em `waiting`, sem ocupar vaga: `approve` manda seguir para o código, e `reply` pede ao `/architect` que revise. Um card que falhou guarda a worktree e as sessões, e `reply` passa a sua resposta a quem estava trabalhando quando ele parou: o autor do código, se foram os checks, o verify ou o review; a própria fase, se foi o teto ou o tempo. As fases já feitas não rodam de novo, e cada continuação ganha o teto e as tentativas de novo. Um card em Review também aceita `reply`, e o push atualiza o mesmo PR. A resposta passa pelo mesmo guard do texto de um card. Se a sessão não pode ser retomada, a fase continua numa sessão nova. `retry` descarta tudo isso e recomeça do zero.
- **Interrupções.** O primeiro Ctrl-C deixa terminar os cards que estão rodando, com os PRs deles, e não começa nenhum outro; o segundo para tudo na hora. Um card cortado no meio recomeça do zero, por isso o primeiro espera. Se o worker para no meio, o próximo devolve à fila os cards que estavam rodando. Dois cards seguidos que falham por um motivo que não é deles, como login expirado, param o worker.

### O painel

```sh
gaia serve                      # o quadro em http://127.0.0.1:7070/
gaia serve --port 7071
```

O painel mostra o quadro do repositório e deixa anotar um card, liberar do backlog, aprovar uma spec, responder a um card parado, tentar de novo e remover. A spec, o review e o run log de um card abrem numa aba nova. Ao lado dele roda um worker: liberar um card é mandar rodar, e isso custa dinheiro. Um card anotado fica no backlog até você liberar. Se um `gaia worker` já está rodando no repositório, é ele quem pega a fila, e o painel só mostra o que ele faz. O Ctrl-C funciona como no worker: o primeiro deixa terminar o que está rodando e o segundo para na hora.

### Regras de profundidade

Sem regras, vale `routing.default_depth`. A primeira regra em que todas as condições escritas batem decide, e `--depth` no card passa por cima:

```toml
[[routing.rules]]
depth = "deep"
paths = ["src/auth/**"]        # cita algum arquivo destes

[[routing.rules]]
depth = "quick"
labels = ["bug", "typo"]       # tem um destes rótulos

[[routing.rules]]
depth = "quick"
only_paths = ["**/*.md"]       # cita arquivos, e todos são destes
max_words = 80                 # há também min_words
```

Só contam como arquivos os caminhos que existem no repositório.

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
- Quando o review pede mudanças ou aponta um bloqueador, a mudança volta à sessão que escreveu o código, é verificada de novo e passa por outra leitura. Isso acontece até `review.max_rounds` vezes e custa cerca de US$ 0,65 por rodada. Se ainda houver um bloqueador, o card falha como `review_failed`; se restarem só mudanças pedidas, o PR abre com o veredito em destaque.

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

[review]                # só nos cards deep
enabled = true
max_rounds = 1          # quantas vezes o revisor pode devolver o card

[queue]
max_parallel = 2        # cards ao mesmo tempo, de 1 a 16

[land]
remote = "origin"       # para onde vão a branch e o PR
base = "main"           # de onde os cards partem e onde entram
language = "en"         # descrição do PR: "en" ou "pt" (ou "pt-br"); o título fica em inglês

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

As chaves de `hillclimb` já são validadas, mas ainda não têm efeito.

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
gaia eval fixtures/textkit-tasks --list                   # os casos, sem rodar nenhum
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
