<img src="assets/icon.svg" width="64" height="64" alt="">

# gaia-harness

Gaia é um orquestrador que transforma um card de tarefa em um Pull Request verificado. Ele roda um agente de código em modo headless numa git worktree isolada, confere o resultado com os comandos do próprio repositório e, quando passam, deixa o trabalho commitado numa branch para uma pessoa aprovar.

Inspirado no [Harnaissance](https://github.com/lucianodiisouza/harnaissance) e disciplinado pelo [JSM Engineering Workflow](https://github.com/JavaScript-Mastery-Pro/skills).

## Estado

**M1 concluído: `gaia run` funciona de ponta a ponta.** O plano completo, com decisões e marcos, está em [docs/plan.md](docs/plan.md).

O que ainda não existe: fila e painel, abertura de PR, fases do workflow JSM, sandbox e hook de tools, evals e telemetria. Hoje o agente roda **sem sandbox**, limitado pelo modo de permissão do Claude Code e por uma lista de comandos permitidos.

## Requisitos

- Rust estável e git.
- [Claude Code](https://docs.claude.com/en/docs/claude-code) instalado e logado por você (`claude auth login`). O Gaia só inicia o binário `claude`; não lê nem guarda credenciais.

## Uso

```sh
cargo install --path .
cd seu-repo            # precisa de um gaia.toml na raiz
gaia run "corrija o teste que falha em src/parser.rs"
```

O que `gaia run` faz:

1. Cria uma worktree em `.gaia/worktrees/<slug>`, numa branch nova `gaia/<slug>`. O seu checkout não é tocado.
2. Monta o contexto: o `AGENTS.md` do repositório, um mapa dos arquivos com os nomes que cada um define, e os arquivos citados na tarefa.
3. Roda o Claude Code headless na worktree, isolado dos plugins, servidores MCP e hooks da sua máquina.
4. Roda os `fixes` e depois os `checks` do `gaia.toml`, parando no primeiro que falha.
5. Se um check falha, devolve ao agente só os erros relevantes, na mesma sessão, até `max_attempts`. Se o agente não mudou nenhum arquivo, diz isso a ele em vez de rodar os checks.
6. Quando os checks passam, commita na branch da tarefa. Se não passam, as últimas mudanças ficam na worktree, sem commit.
7. Grava o run em `.gaia/runs/<id>.jsonl`: tentativas, turnos, custo, tokens, cada tool call e o resultado de cada check, com segredos removidos.

O comando termina com código 0 só quando os checks passaram.

```sh
gaia run --max-attempts 5 "..."   # sobrepõe max_attempts do gaia.toml
gaia run --base v1.2.0 "..."      # a branch da tarefa parte dessa revisão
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

[routing.models]
develop = "sonnet"      # o modelo que o gaia run usa
```

O `gaia.toml` lido é sempre o do seu checkout, nunca o da worktree: o agente não consegue afrouxar a própria definição de pronto.

As demais chaves (`agent`, `guard`, `review`, `telemetry`, `hillclimb`, `land` e os outros modelos de `routing.models`) já são validadas, mas ainda não têm efeito. Elas entram em uso nos marcos seguintes.

## Desenvolvimento

```sh
cargo fmt --check
cargo build
cargo clippy --all-targets -- -D warnings
cargo test                        # rápido
cargo test -- --include-ignored   # inclui a prova do fixture, que compila cada tarefa
```

Os testes de ponta a ponta rodam o Claude Code de verdade numa tarefa do fixture e conferem o resultado com o teste de aceite da tarefa. Custam dinheiro (entre US$ 0,06 e US$ 0,11 por tarefa nas execuções feitas até agora), então só rodam quando pedidos pelo nome:

```sh
GAIA_E2E=1 cargo test --test e2e -- --ignored --nocapture wrap_counts_bytes
```

As convenções do repositório estão em [AGENTS.md](AGENTS.md).

## Skills de terceiros

As skills em `.claude/skills/` e os agentes em `.claude/agents/` vêm de [JavaScript-Mastery-Pro/skills](https://github.com/JavaScript-Mastery-Pro/skills), licença MIT, no commit registrado em `third_party/jsm-skills/COMMIT`. A licença está em `third_party/jsm-skills/LICENSE`. O `gaia run` ainda não as usa.

```sh
scripts/vendor-skills.sh --check   # mostra o que difere do commit fixado
```
