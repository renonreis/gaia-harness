<img src="assets/icon.svg" width="64" height="64" alt="">

# gaia-harness

Gaia é um orquestrador que transforma um card de tarefa em um Pull Request verificado. Ele roda um agente de código em modo headless numa git worktree isolada, confere o resultado com os comandos do próprio repositório e, quando passam, deixa o trabalho commitado numa branch para uma pessoa aprovar.

Inspirado no [Harnaissance](https://github.com/lucianodiisouza/harnaissance) e disciplinado pelo [JSM Engineering Workflow](https://github.com/JavaScript-Mastery-Pro/skills).

## Estado

**M3 concluído: o agente e os checks rodam num sandbox, com guardrails e teto de custo.** O plano completo, com decisões e marcos, está em [docs/plan.md](docs/plan.md).

O que ainda não existe: fila e painel, abertura de PR e fases do workflow JSM. O sandbox só existe no macOS; em outro sistema o Gaia se recusa a rodar, a menos que você o desligue com `agent.sandbox = false`.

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
4. Roda o Claude Code headless na worktree, dentro do sandbox e isolado dos plugins, servidores MCP e hooks da sua máquina.
5. Roda os `fixes` e confere o que mudou. Mudança em arquivo protegido é desfeita, e um segredo no diff volta ao agente: nos dois casos a tentativa não vale.
6. Roda os `checks` do `gaia.toml`, parando no primeiro que falha. Também no sandbox, porque eles executam o código que o agente escreveu.
7. Se um check falha, devolve ao agente só os erros relevantes, na mesma sessão, até `max_attempts`. Se o agente não mudou nenhum arquivo, diz isso a ele em vez de rodar os checks.
8. Quando os checks passam, confere o diff de novo e commita na branch da tarefa, sem rodar os hooks de git do repositório. Se não passam, as últimas mudanças ficam na worktree, sem commit.
9. Grava o run em `.gaia/runs/<id>.jsonl`: tentativas, turnos, custo, tokens, cada tool call, o que foi barrado e o resultado de cada check, com segredos removidos.

O comando termina com código 0 só quando os checks passaram. Ctrl-C para o agente e os checks, e o custo até ali fica no log.

```sh
gaia run --max-attempts 5 "..."   # sobrepõe max_attempts do gaia.toml
gaia run --base v1.2.0 "..."      # a branch da tarefa parte dessa revisão
gaia run --max-cost-usd 2 "..."    # sobrepõe budget.max_cost_usd
gaia run --accept-flagged-task "..."   # você leu a tarefa barrada por dar ordens ao agente e a aceita
gaia scorecard                    # taxa de sucesso, custo e tempo dos runs em .gaia/runs/
gaia index                        # atualiza o mapa do repositório em .gaia/
gaia config                       # valida o gaia.toml e mostra os padrões
```

## `gaia.toml`

Fica na raiz do repositório. Só `checks` é obrigatório.

```toml
checks = ["cargo build", "cargo clippy --all-targets -- -D warnings", "cargo test"]
fixes = ["cargo fmt"]   # rodam antes dos checks; falha é ignorada
max_attempts = 3

[budget]
max_cost_usd = 1.00     # teto do run inteiro
max_turns = 20          # teto de cada chamada ao agente

[agent]
sandbox = true
timeout_minutes = 45    # teto de cada chamada ao agente e de cada check
idle_minutes = 10       # teto de silêncio de uma chamada ao agente

[routing.models]
develop = "sonnet"      # o modelo que o gaia run usa

[guard]
protected = ["gaia.toml", ".github/**", "evals/**"]   # ninguém altera num run

[sandbox]
allow_read = []         # ex.: ["~/.npmrc"]
allow_write = []        # ex.: ["~/.cargo/registry"]
allow_hosts = []        # ex.: ["index.crates.io", "*.npmjs.org"]

[telemetry]
otlp_endpoint = ""      # ex.: "http://127.0.0.1:4318"; vazio desliga
```

O `gaia.toml` lido é sempre o do seu checkout, nunca o da worktree: o agente não consegue afrouxar a própria definição de pronto.

As demais chaves (`review`, `hillclimb`, `land` e os outros modelos de `routing.models`) já são validadas, mas ainda não têm efeito. Elas entram em uso nos marcos seguintes.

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

Custa dinheiro: cerca de US$ 0,09 por run, ou US$ 1,86 pela suíte com 3 repetições. Nenhum run novo começa depois de US$ 5 gastos (`--max-total-usd`).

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

As skills em `.claude/skills/` e os agentes em `.claude/agents/` vêm de [JavaScript-Mastery-Pro/skills](https://github.com/JavaScript-Mastery-Pro/skills), licença MIT, no commit registrado em `third_party/jsm-skills/COMMIT`. A licença está em `third_party/jsm-skills/LICENSE`. O `gaia run` ainda não as usa.

```sh
scripts/vendor-skills.sh --check   # mostra o que difere do commit fixado
```
