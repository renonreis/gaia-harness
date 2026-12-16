# 0001. Teste: um teste de fumaça para `gaia --version`

**Status**: In Progress
**Data**: 2026-12-16
**Modo**: ENHANCEMENT
**Tier**: Beta

## Summary

O cartão diz só "Teste". Você lê isso como um pedido de um teste pequeno e seguro, que passe pela fábrica inteira sem mudar o que o Gaia faz. A decisão: um teste de integração novo que roda o programa `gaia` com `--version` e confere o que ele imprime. A flag já existe (`version` no `#[command(...)]` de `src/main.rs`), então não há código de produção a mudar.

## Requirements

- **AC-1**: Existe o arquivo `tests/version.rs` com pelo menos um teste, de nome em forma de frase (por exemplo `the_version_flag_prints_the_name_and_the_crate_version`).
- **AC-2**: O teste roda o binário do Gaia (`env!("CARGO_BIN_EXE_gaia")`) com o argumento `--version`, com `GAIA_HOME` apontando para uma pasta temporária, e confere que o processo termina com código 0.
- **AC-3**: O teste confere que a saída padrão, sem espaços nas pontas, é igual a `gaia ` seguido de `env!("CARGO_PKG_VERSION")`. A versão vem do `Cargo.toml`, nunca escrita à mão no teste.
- **AC-4**: Nenhum arquivo em `src/` muda, e nenhuma dependência nova entra no `Cargo.toml`.
- **AC-5**: `cargo fmt --check`, `cargo build`, `cargo clippy --all-targets -- -D warnings` e `cargo test` passam.

## Decision

- **O que o cartão deixa em aberto, decidido aqui**: o que testar. Você escolhe `--version` porque é a menor coisa observável do binário, não chama o runtime, não toca a rede nem o sandbox, e não depende do macOS.
- **Onde**: um arquivo novo em `tests/`, como os outros testes que iniciam o programa (`tests/run.rs`, `tests/queue.rs`). Um arquivo próprio evita mexer em testes que já existem.
- **`GAIA_HOME`**: definido mesmo que `--version` não escreva nada, porque o `AGENTS.md` pede isso para todo teste que inicia o programa.
- **Implementation skills**: nenhuma.

## Build plan

1. Criar `tests/version.rs` com o comentário `//!` no topo dizendo para que serve.
2. Escrever o teste do AC-1 ao AC-3, usando `std::process::Command` e uma pasta de `std::env::temp_dir()` (ou o que os outros testes já usam) para `GAIA_HOME`.
3. Rodar as checagens do AC-5.

## Consequences

- Um teste a mais, rápido. Se alguém trocar o nome do binário ou tirar a flag de versão, ele falha.
- Nada muda no comportamento do Gaia.

## Follow-up

Nenhum.
