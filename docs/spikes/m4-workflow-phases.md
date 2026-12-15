# Spike M4 — As skills do JSM como fases

Data: 2026-12-15 · Claude Code 2.1.346 · macOS 27.2.1

## Pergunta

1. Uma skill do JSM roda sem ninguém respondendo, chamada por nome, com os arquivos dela fora do repositório?
2. Os subagentes `scout` e `researcher`, que as skills chamam sem prefixo, resolvem quando vêm num plugin?
3. O que cada fase deixa é suficiente para a próxima, sem histórico de conversa?
4. Quanto custa cada perfil?

## Método

Primeiro chamadas soltas com um plugin montado à mão. Depois o `gaia run` pronto: cards `quick` e `standard` do fixture, um card `deep` num repositório sem `AGENTS.md` e com escopo, para passar pelas nove fases, e um card que pede de propósito um arquivo de outra fase. Por fim a suíte inteira, três vezes, para os tetos.

## Skills como plugin

| Pergunta | Resultado |
|---|---|
| `--plugin-dir` com `/jsm:develop <texto>` em `-p` | Funciona, com texto de várias linhas |
| Chamar uma skill ao retomar uma sessão (`--resume` + `/jsm:debug`) | Funciona: é assim que a correção entra na sessão de quem escreveu |
| Subagente `scout`, sem prefixo | **Não resolve** ("Agent type 'scout' not found"). `jsm:scout` resolve |
| Skill lendo os próprios guias | **Recusado** enquanto a pasta dela não estiver em `permissions.additionalDirectories`, porque o Gaia fecha a leitura fora da worktree |

O terceiro item é resolvido por uma linha no preâmbulo. O quarto passava despercebido: sem o modelo de spec, o `/architect` escreveu uma spec razoável assim mesmo e o card passou. Só a leitura das tool calls mostrou a recusa. Com os guias abertos, a spec segue o modelo e a fase custa mais.

## O que os runs reais mostraram

| Observado | O que mudou no Gaia |
|---|---|
| O texto do PR terminava com a assinatura do Claude Code | `attribution` vazio nas configurações da chamada, e o pedido diz para não assinar |
| Testes em Rust se chamam `ac_1_...`, não `AC-1`, e todos os critérios apareciam como não testados | A busca aceita `ac_1`, `ac-1` e `AC1` |
| `/document`, `/scope`, `/architect` e `/check review` rodavam build, lint e testes do código que não mudaram | Só as fases que escrevem código recebem os checks como definição de pronto |
| Um programa que lê a entrada padrão ficou 2 minutos esperando, até o limite do comando | O preâmbulo diz para passar a entrada ou `</dev/null` |
| Um card pedia um arquivo novo em `docs/specs/`. O dono do arquivo barrava, a verificação reprovava pela falta dele, e as três tentativas foram gastas nisso (US$ 0,67) | O que a pessoa cita no card pode ser criado pelas fases de código, mesmo que ainda não exista |
| `git remote`, que só lista, era recusado junto com `git remote add` | As formas de leitura passam |

## Donos dos arquivos

Com o agente real, o `/develop` tentou escrever em `docs/specs/`. O hook recusou, ele relatou a recusa e não tentou outro caminho; na correção, idem. A segunda barreira, que desfaz no diff o que escapou do hook, está coberta por teste automático.

## O perfil `deep`, fase a fase

Card: erros de argumento do `textkit`. Passou na primeira tentativa, em 7 min 37 s, por US$ 2,62.

| Fase | US$ | O que deixou |
|---|---|---|
| `scope` | 0,21 | A funcionalidade no escopo, com critério de pronto |
| `audit` | 0,15 | `AGENTS.md` e `CLAUDE.md`; anotou dois bugs do fixture como divergência, sem corrigi-los |
| `architect` | 1,29 | Spec com 10 critérios. Outro modelo a conferiu e apontou que um critério era impossível de cumprir em Rust; ela foi corrigida antes de existir código |
| `develop` | 0,14 | O código |
| `check_verify` | 0,16 | Exercitou os 10 critérios rodando o programa |
| `test` | 0,17 | 11 testes; todo critério tem um |
| `check_review` | 0,48 | `docs/reviews/`: "approve with nits", com um achado real (um teste que promete mais do que confere) |
| `document` | 0,01 | `CHANGELOG.md` e o texto do PR |
| `sync` | 0,02 | Corrigiu no `AGENTS.md` as três linhas que a mudança tornou falsas |

Metade do custo é o `/architect`.

## Custo por perfil

`gaia eval fixtures/textkit-tasks --max-cost-usd 5 --repeat 3`: 21 runs, 21 resolvidos, 20 na primeira tentativa, US$ 16,22.

| Perfil | Runs | Mediana | Máximo | Onde vai o dinheiro |
|---|---|---|---|---|
| `quick` | 9 | US$ 0,19 | US$ 0,22 | Metade `develop`, metade `check_verify` |
| `standard` | 9 | US$ 0,98 | US$ 1,46 | 56% no `architect` |
| `deep` | 3 | US$ 1,82 | US$ 2,02 | 50% no `architect`, 23% no `check_review` |

A única correção foi um alarme falso: o `/check verify` reprovou um card porque a spec pedia testes, que são da fase seguinte. Ele agora é avisado disso. Foi também o exercício real do ciclo verificar → `/debug` na sessão do autor → verificar de novo, que funcionou e custou US$ 0,33.

### Tetos

Máximo medido, mais as duas correções que `max_attempts = 3` permite (US$ 0,33 cada), arredondado para cima de 0,50 em 0,50:

| Perfil | Conta | Teto |
|---|---|---|
| `quick` | 0,22 + 0,66 = 0,88 | US$ 1,00 |
| `standard` | 1,46, que já inclui uma correção, + 0,33 = 1,79 | US$ 2,00 |
| `deep` | 2,62, o run de nove fases, + 0,66 = 3,28 | US$ 3,50 |

Nenhuma chamada passou de 12 turnos do modelo: o limite de 20 fica.

## Limites desta medição

- O `deep` tem uma tarefa só. Três repetições dela não dizem o que custa uma mudança de arquitetura de verdade.
- O fixture tem quatro arquivos. Num repositório real, ler custa mais; os tetos devem ser revistos com os primeiros cards do M5.
- A suíte já era 100% resolvida sem fases, por um décimo do preço. Ela prova que o processo não atrapalha, **não que ele melhora o resultado**. O ganho que se vê é outro: spec, testes por critério, review e texto do PR, que antes não existiam. Medir qualidade exige tarefas mais difíceis.
- `/scope`, `/audit` e a escrita do `CHANGELOG.md` rodaram uma vez, fora da suíte.
- Com `web_search = true` só se testou que a busca é liberada, não o efeito dela numa spec.
