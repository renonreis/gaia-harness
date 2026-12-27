# gaia

[English](README.md) · **Português (Brasil)**

Um programa que leva uma tarefa até um PR usando um agente de código: o código controla as etapas, os limites e a
publicação; o agente escreve dentro de um [sandbox](sandbox/README.pt-BR.md); uma pessoa decide e faz o merge.

Esta é a primeira versão. Funciona em projetos Rust hospedados no GitHub, uma tarefa por vez.

## Usar
Precisa do que o [sandbox](sandbox/README.pt-BR.md) precisa, mais o `git` 2.41 ou mais novo e o `gh`, com login feito. Na
pasta do projeto:

```bash
gaia run 12                    # leva a issue 12 até um pull request; rode de novo pra continuar
gaia status                    # todas as tarefas; com um número, os detalhes de uma
gaia answer 12 "keep the data" # responde a uma pergunta que parou a tarefa
gaia correct 12 "renamed the flag" --why "clearer for beginners"
gaia cancel 12
```

- **Você aprova uma issue colocando o rótulo `ready` nela.** Se o texto mudar depois, ela precisa do rótulo de novo.
- **Dê a ele um token do GitHub restrito ao seu projeto.** Sem um, ele usa o seu próprio login, e avisa. O
  [runbook](docs/runbook.pt-BR.md#o-token-do-github) explica como.
- A tarefa para quando chega a um limite e espera quando a decisão é sua. Nada recebe merge.

### O que foi usado
Todo `gaia run` termina com o tempo total, os tokens e quanto eles custariam na API. Com assinatura, esse custo é uma
estimativa, não uma cobrança. O `gaia status <issue>` mostra o mesmo por etapa, e também cada ferramenta, comando,
ferramenta MCP, skill e busca na web: quantas vezes, por quanto tempo e quanto devolveu.

O Claude Code não informa os tokens de cada ferramenta, então eles não aparecem. O que não dá pra saber aparece como
`unknown`.

## Documentação

- **[Arquitetura](docs/architecture.pt-BR.md):** as partes, o fluxo, a segurança e os riscos aceitos.
- **[Registros de decisão](docs/adr/README.md)** (em inglês): o que foi decidido, e por quê.
- **[Runbook](docs/runbook.pt-BR.md):** instalar, voltar de versão, limpar e destravar o CI.

## Desenvolvimento
Precisa do `rustup`, que lê a versão do Rust em `rust-toolchain.toml`, e do `cargo-deny`.

```bash
git config core.hooksPath .githooks                      # uma vez por clone
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo deny --locked check
```

- **PRs:** uma mudança por PR, com squash. O título segue o Conventional Commits.
- **O inglês é o idioma oficial.** Código, comentários, mensagens do programa e dos commits, títulos e descrições de PR,
  nomes de branch, registros de decisão e `AGENTS.md` ficam só em inglês. Os outros documentos também têm uma versão em
  português, em `*.pt-BR.md`: mude os dois no mesmo PR. O CI avisa quando um fica pra trás, mas não confere o idioma.
- **Coautoria e atribuição a IA não são aceitas** em commits, títulos ou descrições de PR. O hook avisa primeiro; o CI
  confere de novo. As regras estão em `scripts/rules.sh`.
- **Antes do merge, rode `scripts/rules.sh merge <number>`.** No squash, o GitHub pode incluir coautores e gravar o e-mail
  da sua conta, e o CI só veria isso depois. Pra evitar, ligue "Keep my email addresses private" no GitHub e use o
  endereço `noreply` nos seus commits.
- Código `unsafe` é proibido.

## Versões
```bash
scripts/version.sh install    # testa e compila o commit atual, confere, guarda e ativa
scripts/version.sh rollback   # reativa a versão anterior
scripts/version.sh list
```

Elas ficam em `~/.local/share/gaia/versions`, e o comando ativo é um link em `~/.local/bin/gaia`. Voltar de versão não
depende do `gaia`: funciona mesmo que a versão nova não abra.

No CI, o teste no macOS é só um aviso, porque o GitHub pode não ter máquina disponível. Por isso o `install` roda os
testes neste computador; se eles falharem, a versão atual continua em uso.

## Configuração
**O projeto,** em `gaia.toml`. Ele é lido da branch base, então uma tarefa não consegue mudar as próprias regras:

```toml
checks = ["cargo fmt --check", "cargo test --locked"]  # sem isto, um projeto Rust recebe formato, lint e testes
base = "main"                       # sem isto, a branch padrão
language = "English"                # dos commits e pull requests
sensitive = ["src/payments/"]       # sempre risco alto
protected = ["sandbox/"]            # só é enviado depois que você permite
domains = ["example.com"]           # pede acesso; só você pode permitir
limits = { minutes = 20, lines = 300 }  # só pode diminuir os seus
```

**Você,** em `~/.config/gaia/`, fora deste repositório. Sem essa pasta, tudo funciona com padrões neutros:

```toml
# config.toml
model = "claude-opus-5-6"
effort = "medium"
contract_language = "Portuguese"    # sem isto, o idioma da issue
ready_label = "ready"
allow_domains = ["example.com"]
notify = ["my-command"]             # recebe o aviso como argumento; sem isto, o macOS mostra uma notificação
limits = { minutes = 30, attempts = 3, lines = 400 }
```

Mais duas coisas dessa pasta chegam ao agente:

- **`preferences.md`:** o que você já decidiu, qualquer que seja o projeto. O agente que planeja segue e não pergunta de
  novo.
- **`golden-paths/`:** um arquivo por stack, como `rust.md`. Só os que o projeto usa.

## Licença
[MIT](LICENSE-MIT) ou [Apache 2.0](LICENSE-APACHE), à sua escolha (`MIT OR Apache-2.0`).
