<img src="assets/icon.svg" width="64" height="64" alt="">

# gaia-harness

Gaia é um orquestrador que transforma um card de tarefa em um Pull Request verificado. Ele roda um agente de código em modo headless numa git worktree isolada, uma fase de workflow por chamada, confere o resultado com os comandos do próprio repositório e abre o PR para uma pessoa aprovar.

Inspirado no [Harnaissance](https://github.com/lucianodiisouza/harnaissance) e disciplinado pelo [JSM Engineering Workflow](https://github.com/JavaScript-Mastery-Pro/skills).

## Estado

**M0 (fundação) concluído.** O que existe hoje:

- `gaia config`: valida o `gaia.toml` e imprime a configuração com todos os padrões preenchidos.
- As 9 skills do JSM vendorizadas em `.claude/skills/`, fixadas num commit.
- Um repositório de bancada (`fixtures/textkit/`) com 7 tarefas de dificuldade conhecida, cada uma com teste de aceite e solução de referência.
- O spike que confirmou como rodar as skills no Claude Code headless: [docs/spikes/m0-headless-runtime.md](docs/spikes/m0-headless-runtime.md).

Ainda não existe `gaia run`. O próximo marco (M1) é a fatia vertical: tarefa → worktree → agente → checks → correção → commit.

O plano completo, com decisões e marcos, está em [docs/plan.md](docs/plan.md).

## Requisitos

- Rust estável e git.
- [Claude Code](https://docs.claude.com/en/docs/claude-code) instalado e logado por você, a partir do M1. O Gaia só inicia o binário `claude`; não lê nem guarda credenciais.

## Uso

```sh
cargo run -- config          # valida o gaia.toml deste repositório
cargo run -- config --file fixtures/textkit/gaia.toml
```

## Desenvolvimento

```sh
cargo fmt --check
cargo build
cargo clippy --all-targets -- -D warnings
cargo test                        # rápido
cargo test -- --include-ignored   # inclui a prova do fixture, que compila cada tarefa
```

As convenções do repositório estão em [AGENTS.md](AGENTS.md).

## Skills de terceiros

As skills em `.claude/skills/` e os agentes em `.claude/agents/` vêm de [JavaScript-Mastery-Pro/skills](https://github.com/JavaScript-Mastery-Pro/skills), licença MIT, no commit registrado em `third_party/jsm-skills/COMMIT`. A licença está em `third_party/jsm-skills/LICENSE`.

```sh
scripts/vendor-skills.sh --check   # mostra o que difere do commit fixado
```
