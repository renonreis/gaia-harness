# 0002. Um campo de título próprio para o card novo

**Date**: 2026-12-16
**Status**: In Progress

## Summary

O card novo passa a ter título e descrição separados, no painel e na linha de comando (`gaia task add --title`). Por dentro nada muda de forma: o Gaia junta os dois num só texto, com o título na primeira linha, uma linha vazia e a descrição. Assim o quadro, a branch, os commits e o store continuam lendo o título da primeira linha, como hoje, sem migração. O título é obrigatório e de uma linha, a descrição pode ficar vazia, nada é traduzido, e o texto inteiro passa pelo mesmo guard de hoje. Sem `--title`, a linha de comando se comporta como antes.

## Context

Hoje o card é um texto só. `Task::title` (`src/store.rs`) é a primeira linha de `text`; `workspace::slugify` (`src/workspace.rs`) faz a branch a partir da primeira linha; o quadro (`src/serve/board.rs`, função `card`) mostra a primeira linha como `title` e o resto, sem espaços nas pontas, como `description`. Você quer escrever o título em inglês e a descrição em português ou em inglês, e hoje isso obriga a lembrar que a primeira linha é especial.

O que já existe e é reaproveitado:

- `intake::add` (`src/intake.rs`) recebe um `intake::Card { text, labels, depth, accept_flagged, release }`, recusa texto vazio (`Refusal::Empty`), julga o texto com `intake::judge` (o guard `guard::input::inspect`), escolhe a profundidade com `routing::route` e grava com `Store::add(&NewTask { text, .. })`.
- `gaia task add <text>` (`src/queue.rs`, `Task::Add`) monta o `intake::Card` e imprime `#<id> <estado>, <depth> (<routed_by>)`.
- `POST /api/cards` (`src/serve/write.rs`, `NewCard`, `deny_unknown_fields`) faz o mesmo para o painel e responde 422 com `{ error, refusal }`, em que `refusal` é `empty`, `refused` ou `flagged`.
- `POST /api/route` (`Draft { text, labels }`) mostra, em Auto, o que as regras escolheriam.
- O painel (`web/src/NewCard.tsx`) tem um `textarea` com o texto "What to do, in plain words. The first line is its title.", sublinha o trecho que dá ordens (`Underlined`, `find`) e desabilita as saídas enquanto o texto está vazio. `web/src/api.ts` tem `NewCard { text, labels, depth?, release, accept_flagged }`.

## Requirements

**User stories**: você escreve o título em inglês, numa linha, e a descrição na língua que quiser, sem lembrar que a primeira linha é especial.

**Acceptance criteria**:

- **AC-1**: No painel, o New card tem um campo Title, de uma linha (um `input`, não um `textarea`), acima do campo de texto. Ao abrir o painel, o foco vai para o Title. Decidido aqui: o Title é o primeiro que você preenche.
- **AC-2**: O campo de texto passa a mostrar só "What to do, in plain words." quando vazio. Decidido aqui: o Title mostra "Title" quando vazio.
- **AC-3**: Com o Title vazio ou só com espaços, "Add to backlog", "Add and release" e o ⌘↵ não fazem nada (os botões ficam desabilitados), mesmo com a descrição preenchida. Com o Title preenchido e a descrição vazia, os dois botões funcionam e o card é criado.
- **AC-4**: Um card criado com título `T` e descrição `D` é gravado com o texto `T` + `\n\n` + `D`, depois de tirar os espaços das pontas de cada um. Com a descrição vazia, o texto é só `T`. No quadro, o card mostra `T` como título e `D` como descrição; a branch e os commits usam `T` como hoje usam a primeira linha. Decidido aqui: juntar no texto, e não criar uma coluna nova, porque tudo que lê o título já lê a primeira linha (ver Rationale).
- **AC-5**: O título fica como você escreveu: nenhuma tradução, nenhuma troca de maiúsculas, nenhum caractere trocado. Só os espaços das pontas saem. Um título em português continua em português.
- **AC-6**: `gaia task add --title "<título>" "<descrição>"` cria o card como no AC-4 e imprime a mesma linha de hoje (`#<id> <estado>, <depth> (<routed_by>)`). Com `--title`, a descrição pode faltar (`gaia task add --title "<título>"`) ou ser vazia. Decidido aqui: o argumento de texto passa a ser opcional quando há `--title`.
- **AC-7**: Sem `--title`, `gaia task add "<texto>"` se comporta exatamente como hoje: a primeira linha é o título. Sem `--title` e sem texto, ou com texto só de espaços, a saída é `gaia: the card is empty` e o código é 1, como hoje.
- **AC-8**: Um título vazio ou só de espaços é recusado, pela linha de comando (`--title ""`) e por `POST /api/cards` (`"title": ""`), com a mensagem `the card has no title`: na linha de comando como `gaia: the card has no title` e código 1; na API como 422 com `refusal: "untitled"`. Nada é gravado.
- **AC-9**: Um título com quebra de linha (`\n` ou `\r`) é recusado com a mensagem `the title must be one line`, da mesma forma que no AC-8 (`refusal: "untitled"` na API). Nada é gravado. Decidido aqui: recusar em vez de juntar as linhas, porque o título fica como você escreveu (AC-5).
- **AC-10**: O título e a descrição passam pelo mesmo guard de hoje, julgados juntos, no texto do AC-4. Um segredo no título ou na descrição é recusado como hoje (`refused`, sem repetir o segredo). Um título ou uma descrição que dá ordens ao agente é `flagged` como hoje, e passa com `--accept-flagged-task` ou "Add anyway".
- **AC-11**: No painel, quando o card é `flagged`, o trecho que dá ordens fica sublinhado no campo em que está: no Title se estiver no título, na descrição se estiver na descrição. Se o trecho for achado nos dois, ele é sublinhado nos dois. Se não for achado em nenhum dos dois sozinho (por exemplo, quando atravessa a linha vazia entre eles), nada é sublinhado e o aviso aparece como hoje.
- **AC-12**: Em Auto, o painel mostra a profundidade que as regras escolheriam para o texto do AC-4 (título e descrição juntos), e só pede essa prévia quando o Title não está vazio.
- **AC-13**: `POST /api/cards` aceita o campo `title` (texto, opcional). Com `title`, o campo `text` é a descrição e pode faltar ou ser vazio. Sem `title`, a API se comporta como hoje (o `text` inteiro é o card, a primeira linha é o título). `POST /api/route` aceita o mesmo `title` opcional, com o mesmo sentido. Um campo desconhecido continua sendo recusado.
- **AC-14**: No painel, um card `flagged` ou `refused` deixa os dois campos só para leitura, como hoje fica o campo de texto. Edit devolve a edição aos dois e põe o foco no campo em que o trecho foi sublinhado, ou no Title quando nenhum foi. Uma recusa `untitled` não para o painel: aparece como a falha comum, sob os campos, como hoje aparece a `empty`. Depois de um card criado, os dois campos voltam vazios.
- **AC-15**: A resposta a um card (`gaia task reply`, `POST` de reply no painel) não muda: não tem título e não pode dar `untitled`.
- **AC-16**: Em `docs/decisions.md`, a cena 09 diz que o card novo tem título e descrição separados: o F1 descreve o campo Title, de uma linha, acima do campo de texto, e o texto "What to do, in plain words." no lugar de "What to do, in plain words. The first line is its title.". O F3 diz que o trecho fica sublinhado no campo em que está. As notas "Cena 09, o painel" e "Cena 09, a recusa" da lista do que é [confirmar] não mudam. Em português, como o resto do documento.

## Options considered

### Option 1: Juntar título e descrição no texto, com o título na primeira linha

O `intake` monta `título\n\ndescrição` e grava em `text`, como hoje.

**Pros**: nenhuma mudança no store, logo nenhuma migração; `Task::title`, `slugify`, o quadro, o worker e os commits continuam certos sem mudança; o agente lê o card inteiro como hoje; um só lugar decide a forma.

**Cons**: o título continua sendo "a primeira linha" por dentro, por isso precisa ser de uma linha (AC-9).

### Option 2: Uma coluna `title` na tabela de tarefas

**Pros**: o título fica guardado à parte.

**Cons**: muda a tabela, o que exige versão nova e migração (regra do `AGENTS.md`); todo lugar que lê `title()` ou a primeira linha precisa escolher entre os dois; o agente precisaria receber o título por outro caminho. Muito custo para o mesmo resultado visível.

## Decision

**Chosen option**: Option 1: juntar no texto, com o título na primeira linha.

**Implementation skills**: nenhuma além das convenções do `AGENTS.md`.

## Rationale

Tudo que usa o título já o tira da primeira linha. Escrever o título ali, e garantir que ele é uma linha só, dá o campo próprio que você pediu sem tocar no store nem no motor. A linha vazia entre os dois mantém a descrição do quadro igual à de hoje (o resto, sem espaços nas pontas).

## Feature design

**Data model sketch**: sem mudança. `tasks.text` = `título` ou `título\n\ndescrição`.

**API surface**:

- `intake::Card` ganha `title: Option<&str>`; `text` continua `&str`. `text` é o texto inteiro quando `title` é `None`, e a descrição (talvez vazia) quando é `Some`.
- `intake::Refusal` ganha `Untitled(&'static str)`, cujo `Display` é a própria frase: `the card has no title` ou `the title must be one line`. Os `match` sobre `Refusal` que precisam do novo braço: `src/serve/write.rs` em `add` (mapeia para `"untitled"`) e em `answer`, e `src/queue.rs` no caminho de reply. Nos dois caminhos de reply ele não acontece; mapeie para o mesmo `kind` `"untitled"` (e, na linha de comando, para `bail!("{refusal}")`), sem `unreachable!`, porque o código não usa `unwrap` nem pânico fora dos testes.
- Uma função pública em `src/intake.rs`, `intake::compose(title: &str, description: &str) -> Result<String, Refusal>`, que tira os espaços das pontas dos dois, recusa título vazio (`Untitled("the card has no title")`) ou com `\n` ou `\r` (`Untitled("the title must be one line")`) e devolve `título` ou `título\n\ndescrição`.
- Ordem em `intake::add`: com `title` = `Some`, primeiro `compose` (logo um título vazio dá `untitled` mesmo com a descrição vazia, e a descrição vazia nunca dá `empty`), depois `judge` no texto montado, depois a rota e a gravação. Com `title` = `None`, tudo como hoje (`Empty`, depois `judge`).
- `gaia task add`: `--title <TITLE>`, opcional; `text` vira `Option<String>` e o `Card.text` recebe `text.as_deref().unwrap_or_default()`. Sem `--title` e sem texto, o texto vazio cai no `Empty` de hoje.
- `POST /api/cards`: `NewCard` ganha `title: Option<String>` (`#[serde(default)]`) e `text` ganha `#[serde(default)]`. `POST /api/route`: `Draft` ganha o mesmo `title` opcional e passa a `routing::route` o texto montado por `compose`. Se `compose` recusar, a prévia usa `título` e `descrição` juntos com `\n\n`, sem recusar, já que ela não grava nada e o painel só a pede com o Title preenchido.
- `web/src/api.ts`: `NewCard` ganha `title: string`; `Refusal` ganha `'untitled'`; `route(title, text, labels)` manda `{ title, text, labels }`.
- `web/src/NewCard.tsx`: um estado `title` ao lado de `text`; `empty` passa a ser `title.trim() === ''` e vale para os botões, para o ⌘↵ (o atalho já escuta a janela inteira, logo funciona nos dois campos) e para a prévia da rota (que inclui `title` nas dependências). A condição que hoje para o painel com qualquer recusa que não é `empty` passa a tratar `untitled` também como falha comum. Com uma parada, os dois campos viram a vista `Underlined`, cada um com o seu trecho achado por `find`.

**Value sourcing**:

| Valor | De onde vem |
|---|---|
| Título gravado | O Title do painel ou o `--title`, sem espaços nas pontas (AC-4, AC-5) |
| Descrição gravada | O campo de texto ou o argumento posicional, sem espaços nas pontas |
| `text` no store | `intake::compose`, ou o texto como hoje quando não há título |
| Título no quadro, branch, commits | A primeira linha de `text`, como hoje (`Task::title`, `slugify`) |
| Descrição no quadro | O resto de `text`, como hoje (`board::card`) |
| Mensagens de recusa | `Refusal::Untitled` (AC-8, AC-9); as outras como hoje |
| Trecho sublinhado | `quote` do aviso `flagged`, achado com `find` no título ou na descrição (AC-11) |

**Key invariants**: com título, a primeira linha de `text` é exatamente o título gravado; o texto julgado pelo guard é exatamente o texto gravado; sem título, nada muda em relação a hoje.

**Security model**: o mesmo de hoje. As escritas continuam atrás do token e da checagem de origem (`src/serve/write.rs`), e o guard julga o texto inteiro antes de gravar.

**Critical test scenarios**:

- Rust, `src/intake.rs`: título e descrição viram `T\n\nD`; descrição vazia vira só `T`; título vazio e título com `\n` são recusados com `Untitled`; segredo só no título é `Refused`; ordens só na descrição são `Flagged` (AC-4, AC-8, AC-9, AC-10).
- Rust, `src/serve/write.rs`: `POST /api/cards` com `title` e sem `text` cria o card; com `"title": ""` responde 422 `untitled`; sem `title` se comporta como hoje (AC-8, AC-13).
- Integração, `tests/queue.rs`: `gaia task add --title "Fix the wrap" "Conserte o wrap"` cria um card cujo `gaia task show` começa por `Fix the wrap`, seguido de uma linha vazia e `Conserte o wrap`; `--title ""` sai com 1 e `the card has no title`; sem `--title`, o comportamento de hoje (AC-5, AC-6, AC-7, AC-8). O teste define `GAIA_HOME`.
- Web, `web/src/write.test.tsx`: o Title vem antes do campo de texto e recebe o foco; com o Title vazio os botões ficam desabilitados; o `POST` leva `title` e `text` separados; o trecho de um card `flagged` aparece sublinhado no campo certo; Edit devolve o foco a esse campo; depois de criado, os dois campos ficam vazios (AC-1, AC-2, AC-3, AC-11, AC-14).
- A reply continua igual: os testes de reply que já existem passam sem mudança (AC-15). Os testes que hoje escrevem só no `textarea` precisam preencher também o Title.

## Build plan

1. `src/intake.rs`: `Card.title`, `Refusal::Untitled`, `compose`, e `add` usando `compose` quando há título. Testes de unidade. (AC-4, AC-5, AC-8, AC-9, AC-10)
2. `src/queue.rs`: `--title`, `text` opcional, a ajuda do argumento, o braço novo no caminho de reply. Teste em `tests/queue.rs`. (AC-6, AC-7, AC-8, AC-15)
3. `src/serve/write.rs`: `title` em `NewCard` e `Draft`, `untitled` no 422 de `add` e de `answer`. Testes. (AC-8, AC-9, AC-12, AC-13, AC-15)
4. `web/src/api.ts` e `web/src/NewCard.tsx`: o campo Title, foco, botões, prévia de rota, sublinhado no campo certo, Edit, só leitura, limpeza, os textos. Testes em `web/src/write.test.tsx`. (AC-1, AC-2, AC-3, AC-11, AC-12, AC-14)
5. `docs/decisions.md`, cena 09, em português. (AC-16)

## Consequences

**Positive**: título e descrição separados, sem migração e sem mudar o motor.

**Negative / tradeoffs**: um título não pode ter quebra de linha; um card antigo continua sem a separação explícita (a primeira linha segue sendo o título dele).

**Neutral**: o agente lê o título e a descrição no mesmo texto, como hoje.

## Follow-up

- Nenhum. A ajuda de `gaia task add` ("The first line is its title") precisa dizer que isso vale sem `--title`; isso faz parte do passo 2.
