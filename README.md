# gaia

Em construção. Um programa que leva uma tarefa até um PR usando um agente de código: o código controla
etapas, limites e publicação; o agente escreve dentro de um sandbox; uma pessoa decide e faz o merge.

Por enquanto existem o [sandbox](sandbox/README.md) e a base do comando, que só mostra a versão.
As instruções da etapa de planejar estão em [etapas/planejar.md](etapas/planejar.md), mas o comando ainda não as usa.

## Desenvolver
É preciso `rustup`, que lê a versão do Rust em `rust-toolchain.toml`, e `cargo-deny`.

```bash
git config core.hooksPath .githooks                      # uma vez por clone
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo deny --locked check
```

- **PR:** uma mudança por PR, com squash. O título segue Conventional Commits.
- **Commits e PRs em inglês:** mensagem de commit, título e texto do PR e nome da branch. É o padrão, e cada projeto
  poderá trocar o idioma na própria configuração quando o `gaia` existir. O CI não confere o idioma.
- **Coautoria e atribuição a IA não são aceitas** em commits, título ou texto do PR. O hook avisa antes; o CI
  confere de novo. As regras estão em `scripts/regras.sh`.
- **Antes do merge, rode `scripts/regras.sh merge <número>`.** No squash, o GitHub pode acrescentar coautores e
  gravar o e-mail da sua conta, e o CI só veria isso depois. Para evitar, ligue "Keep my email addresses
  private" no GitHub e use o `noreply` nos commits.
- Código `unsafe` é proibido.

## Versões
```bash
scripts/versao.sh instalar   # testa e compila o commit atual, confere, guarda e ativa
scripts/versao.sh voltar     # reativa a versão anterior
scripts/versao.sh listar
```

Ficam em `~/.local/share/gaia/versoes`, e o comando ativo é um link em `~/.local/bin/gaia`. A volta não
depende do `gaia`: funciona mesmo que a versão nova não abra.

No CI, o teste no macOS é só um aviso, porque pode faltar máquina no GitHub. Por isso `instalar` roda os testes
neste computador; se falharem, a versão atual continua em uso.

## Configuração
O que é de cada pessoa fica fora deste repositório, em `~/.config/gaia/`. Sem essa pasta, tudo funciona com
padrões neutros. Hoje o comando ainda não lê nada de lá.

## Licença
[MIT](LICENSE-MIT) ou [Apache 2.0](LICENSE-APACHE), à sua escolha (`MIT OR Apache-2.0`).
