# 0001. `gaia eval --list`: os casos de uma suíte, sem rodar nenhum

**Date**: 2026-12-16
**Status**: In Progress

## Summary

Com `--list`, `gaia eval <suite>` carrega a suíte e imprime uma linha por caso (id, kind, difficulty, depth), na ordem do `tasks.toml`, e só os casos dados com `--case` quando houver algum. Não chama o runtime, não gasta nada e não escreve relatório. Uma suíte que não carrega continua sendo um erro, como hoje. É uma mudança pequena em `src/main.rs` e `src/eval/suite.rs`.

## Context

Hoje, para saber que casos uma suíte tem, você abre o `tasks.toml`. O único jeito de a linha de comando mostrar um caso é rodá-lo, o que custa dinheiro (cerca de US$ 0,20 um caso `quick`). `--list` dá essa resposta de graça, e também serve para conferir os ids antes de um `--case`.

O que já existe e é reaproveitado:

- `Suite::load` (`src/eval/suite.rs`) lê e valida o `tasks.toml`: casos com `id`, `kind`, `difficulty`, `depth`, e a pasta `acceptance/` de cada um. Um `tasks.toml` que falta dá `could not read <caminho>`; um que não se lê ou não passa na validação dá `invalid <caminho>/tasks.toml: ...`.
- `Suite::case(id)` acha um caso ou falha com `no case called "<id>" in <pasta>`.
- `Depth::name` (`src/config.rs`) já dá `quick`, `standard`, `deep`. `Kind` e `Difficulty` ainda não têm um nome em texto.
- `main` (`src/main.rs`) imprime todo erro como `gaia: {error:#}` no erro padrão e sai com 1.
- `run_eval` (`src/main.rs`) começa por `git::repo_root`, carrega a suíte, lê o `baseline.json`, carrega o `gaia.toml` e só então chama `eval::run`, que cria `.gaia/evals/<ms>/`.

## Requirements

**User stories**: você quer ver os casos de uma suíte, ou conferir alguns ids, sem pagar por uma execução.

**Acceptance criteria**:

- **AC-1**: `gaia eval <suite> --list` imprime na saída padrão uma linha por caso, na ordem do `tasks.toml`, e sai com 0.
- **AC-2**: Cada linha tem, nesta ordem, o id, o kind, a difficulty e o depth do caso, escritos como no `tasks.toml` (em minúsculas, por exemplo `wrap-counts-bytes  bug  trivial  quick`). Os campos são separados por espaços e ficam alinhados em colunas (cada campo, menos o último, é completado com espaços até a largura do maior valor da sua coluna entre os casos impressos, mais dois espaços). Não há cabeçalho nem linha extra. Decidido aqui: a tarefa não fixava o formato; colunas alinhadas são fáceis de ler, e quebrar a linha por espaços dá os quatro campos.
- **AC-3**: Com `--list` e um ou mais `--case <id>`, só esses casos são impressos, ainda na ordem do `tasks.toml` (não na ordem dos `--case`), cada um uma vez, mesmo que o mesmo id seja dado duas vezes.
- **AC-4**: Com `--list` e um `--case` que não existe na suíte, nada é impresso na saída padrão, o erro `no case called "<id>" in <pasta>` sai no erro padrão e o código de saída é 1. Decidido aqui: é o mesmo erro que uma execução daria, e um id errado não deve passar em silêncio.
- **AC-5**: `--list` não chama o runtime: com um `claude` falso no `PATH` que deixa um rastro quando é chamado, nenhum rastro aparece.
- **AC-6**: `--list` não escreve nada: a pasta `.gaia/evals/` não é criada, o `baseline.json` da suíte não muda e nenhuma linha entra no ledger em `GAIA_HOME`. Também não lê o `baseline.json` nem o `gaia.toml`, então um `baseline.json` quebrado ao lado da suíte não impede a lista.
- **AC-7**: Uma suíte que não carrega (sem `tasks.toml`, `tasks.toml` inválido, caso sem `acceptance/`) faz `--list` sair com 1 e mostra no erro padrão o mesmo erro de `Suite::load` que `gaia eval` mostra hoje (`could not read ...` quando falta o `tasks.toml`, `invalid ...` nos outros casos), sem nada na saída padrão.
- **AC-8**: `--list` junto com `--save-baseline`, `--repeat`, `--max-cost-usd` ou `--max-total-usd` é recusado pelo clap antes de qualquer coisa (código de saída 2, mensagem de argumentos em conflito). Decidido aqui: essas opções só valem para uma execução, e aceitá-las em silêncio faria você achar que algo rodou com elas.
- **AC-9**: `--list` funciona fora de um repositório git (por exemplo, dentro de uma pasta temporária sem `.git` que contém a suíte). Decidido aqui: listar só lê a pasta da suíte, então não precisa de repositório.
- **AC-10**: Sem `--list`, `gaia eval` faz exatamente o que faz hoje; os testes atuais de `tests/eval.rs` continuam passando sem mudança.
- **AC-11**: `gaia eval --help` mostra `--list` com uma linha que diz que ele imprime os casos sem rodar nenhum.

## Decision

**Chosen option**: um ramo cedo em `src/main.rs`. Quando `list` é verdadeiro, o comando carrega a suíte, escolhe os casos e imprime, e retorna antes de `run_eval`. A escolha dos casos e o texto das linhas ficam em `src/eval/suite.rs`, onde dá para testar sem processo.

Outra opção era um subcomando `gaia eval list <suite>`. Foi deixada de lado: a tarefa pede uma flag, e um subcomando mudaria a forma de `gaia eval <suite>` que já está em uso.

**Implementation skills**: nenhuma de fora; só as convenções do `AGENTS.md`.

## Feature design

**API surface**:

- `src/main.rs`, `Command::Eval`: um campo novo `list: bool`, com `#[arg(long, conflicts_with_all = ["save_baseline", "repeat", "max_cost_usd", "max_total_usd"])]` e o doc comment `/// Print the cases of the suite, one per line, and run none`. O clap não conta um valor padrão como presente, então `--repeat` e `--max-total-usd` com seus padrões não entram em conflito; só quando são escritos. O doc comment do comando (`Calls the real runtime, so it costs money`) ganha uma frase: `With --list it only prints the cases.`
- Em `run`, o `process::yield_to_others()` pode continuar para `Eval`; não muda nada para uma lista.
- `src/eval/suite.rs`:
  - `Kind::name(self) -> &'static str` e `Difficulty::name(self) -> &'static str`, como `Depth::name`, com os mesmos nomes em minúsculas que o serde lê.
  - `Suite::select(&self, ids: &[String]) -> Result<Vec<&Case>>`: com `ids` vazio, todos os casos; senão, primeiro confere cada id com `self.case(id)?` (o primeiro desconhecido é o erro) e depois devolve os casos de `self.cases` cujo id está em `ids`, na ordem do manifesto, sem repetir.
  - `pub fn listing(cases: &[&Case]) -> String`: as linhas de AC-2, cada uma terminada por `\n`.
- O ramo em `main.rs`: carrega com `Suite::load(&suite)?`, escolhe com `select(&cases)?` e escreve `listing(...)` com `std::io::stdout().lock().write_all(...)?`, depois `Ok(ExitCode::SUCCESS)`. Não use `print!`: ele entra em pânico com um pipe fechado (`gaia eval s --list | head -1`), e `write_all` com `?` vira um erro comum. Ele não chama `git::repo_root`, `load_config`, `Report::load` nem `eval::run`.

**Value sourcing**:

- id, kind, difficulty, depth: do `Case` carregado por `Suite::load` (`id` como está; os outros por `name()`).
- A ordem: a de `Suite::cases`, que é a do `tasks.toml`.
- A largura de cada coluna: o maior valor daquela coluna entre os casos que serão impressos.
- A mensagem de erro de um id desconhecido: `Suite::case`.

**Key invariants**: uma lista não cria arquivo, não chama o runtime nem o git e não lê nada fora da pasta da suíte. O `renice` de `process::yield_to_others`, que todo `gaia eval` já faz, pode continuar. `eval::run` não muda; a ordem e as repetições de `--case` numa execução continuam como hoje.

**Security model**: nada novo. Só lê a pasta que você passou, como `Suite::load` já faz.

**Critical test scenarios**:

- Unitário em `src/eval/suite.rs`: os testes de `select` e `listing` precisam de dois ou mais casos, e o helper `suite()` só cria `acceptance/` para o caso `one`; acrescente ao helper as pastas que faltam ou monte uma pasta temporária própria. `select` com ids vazios devolve todos na ordem; com ids fora de ordem e repetidos devolve os escolhidos na ordem do manifesto, uma vez cada; com um id desconhecido falha com `no case called` (AC-3, AC-4).
- Unitário: `listing` de dois casos com ids de tamanhos diferentes dá colunas alinhadas e quatro campos por linha (AC-2).
- Integração em `tests/eval.rs`, com o `Bench` que já existe, um segundo caso (com sua pasta `acceptance/`) no `tasks.toml` dele e um `bin/claude` trocado por `touch "$MARKER"; exit 1`, com `MARKER` passado pelo ambiente: `--list` sai com 0, imprime os dois casos na ordem, o arquivo do `MARKER` não existe (AC-5), e nem `repo/.gaia/evals/` nem a pasta `GAIA_HOME` do teste existem depois (AC-1, AC-6).
- Integração: `--list --case <segundo> --case <primeiro>` imprime os dois na ordem do manifesto (AC-3); `--list --case nope` sai com 1 e não imprime nada na saída padrão (AC-4).
- Integração: um `baseline.json` com lixo ao lado da suíte não impede `--list` (AC-6); um `tasks.toml` sem casos faz `--list` sair com 1 com `invalid` no erro (AC-7).
- Integração: `--list --repeat 3`, `--list --max-cost-usd 1` e `--list --save-baseline` saem com 2 (AC-8).
- Integração: copie a pasta da suíte do `Bench` para uma pasta temporária nova, fora do repositório, e rode o `gaia` de lá (o `Bench::eval` de hoje fixa `eval suite` e o diretório `repo`, então este teste precisa de um helper que aceite o diretório e o caminho da suíte). Confira que nenhuma pasta acima dela tem `.git`. `--list` sai com 0 (AC-9).
- Os testes atuais de `tests/eval.rs` sem mudança (AC-10).

## Build plan

1. `Kind::name`, `Difficulty::name`, `Suite::select` e `listing` em `src/eval/suite.rs`, com os testes unitários.
2. A flag e o ramo em `src/main.rs`, com o doc comment.
3. Os testes de integração em `tests/eval.rs`.
4. Uma linha no `README.md`, onde ele mostra `gaia eval`, se houver uma seção para isso.

## Consequences

**Positive**: ver uma suíte deixa de custar dinheiro; os ids podem ser conferidos antes de um `--case`.

**Negative / tradeoffs**: mais uma flag que precisa ficar coerente com as outras (os conflitos de AC-8).

**Neutral**: o formato da linha não é uma API estável; se um script precisar dele, uma saída em JSON pode vir depois.

## Follow-up

- Nenhum.
