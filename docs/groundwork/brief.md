# Brief · Painel do Gaia

Status: aprovado em 2026-12-15

O que foi deduzido, e não dito pelo usuário, está marcado com `[inferido]`.

## A história em uma frase

Um card entra, passa de mão em mão entre as funções do Gaia e sai como um Pull Request verificado; você só é chamado quando a decisão é sua.

## Fatos e dados reais

**O nome.** Gaia é a divindade primordial grega, a Terra e mãe ancestral de toda a vida. Aqui ela é a inteligência que coordena, e abaixo dela trabalham as nove skills do workflow JSM. Cada skill leva o nome de uma figura da mitologia (ver [metaphors.md](metaphors.md)).

**O que o painel precisa fazer** (`docs/plan.md`, M7): criar, enfileirar, acompanhar ao vivo e abrir o PR de um card.

**Estados de um card** (`src/store.rs`): `ready`, `running`, `review` (PR aberto), `done` (mesclado), `rejected` (PR fechado sem merge), `failed`.

**Motivos de falha** (`src/run/mod.rs`): `checks_failed`, `verify_failed`, `review_failed`, `phase_failed`, `blocked`, `budget_exceeded`, `timed_out`, `agent_error`. O limite de uso da conta (`limited`) não é falha: o card volta à fila.

**Fases por profundidade** (`src/phase.rs`): três no `quick`, cinco no `standard`, até nove no `deep`. O `/debug` entra só quando algo reprova.

**Como uma fase passa à outra.** Cada uma roda numa sessão nova e recebe arquivos, não a conversa anterior. O bastão volta em dois casos: uma verificação reprovada e um pedido do revisor.

**Conteúdo para as telas, sem inventar:**

- Card `deep` real, do eval `1797332813795`, caso `cli-errors` #3: "Give the textkit command clean errors for bad arguments". 5 min 33 s, US$ 2,02, uma tentativa, spec com AC-1 a AC-10, review "Approve with nits", dois pontos em aberto.

  | Fase | Tempo | Custo |
  |---|---|---|
  | architect | 2 min 59 s | US$ 1,03 |
  | develop | 19 s | US$ 0,14 |
  | check verify | 23 s | US$ 0,15 |
  | test | 26 s | US$ 0,18 |
  | check review | 46 s | US$ 0,49 |
  | document | 24 s | US$ 0,01 |
  | sync | 13 s | US$ 0,01 |

- Três cards em paralelo (`docs/spikes/m5-queue-and-pull-requests.md`): `wrap` contar caracteres (`quick`, US$ 0,24, 46 s), documentar os comandos no README (`quick`, US$ 0,19, 41 s), `slugify_max` (`standard`, US$ 1,09, 117 s).
- Um card devolvido pelo revisor (`docs/spikes/m6-review-loop.md`): primeira leitura `Blocked`, correção pelo autor, nova verificação `pass`, segunda leitura `Approve`. US$ 2,22 no total.
- Tetos: US$ 1,00, 2,00 e 3,50 por card, conforme a profundidade; US$ 20 em 24 horas, na máquina inteira.

## O que não pode ser inventado nem publicado

- Clientes, times, número de usuários, depoimentos: não existem.
- Taxas de sucesso fora das medidas. As medidas vêm de um fixture pequeno, e a tela não deve sugerir outra coisa.
- Capacidades que o motor não tem hoje. O que depende de trabalho novo aparece marcado no storyboard.
- Propriedade intelectual de terceiros: nada de jogos, filmes, séries ou livros, seja nome, texto, papel de personagem, arte, interface ou logo. Mitologia e história antiga são as fontes.

## Quem usa, onde e quando

- **Público:** quem roda o Gaia na própria máquina. Hoje, uma pessoa. `[inferido]`
- **Tela principal:** aba de navegador no desktop, 1440×900. `[inferido]` Um app nativo para Mac é possibilidade futura.
- **Momento:** fica aberto enquanto a pessoa faz outras coisas. Ela olha de relance e volta ao trabalho.
- **O que quer saber ao olhar:** se precisa atuar ou decidir, como está o andamento e o que falta.

## Como funciona

- **Quadro kanban.** A referência de organização é o [Agent Inbox](https://www.affectui.com/components/agent-inbox) do affectUI: "precisa de você" em primeiro, cards curtos.
- **Cada card é uma conversa,** como uma thread do T3 Code.
- **O relay fica dentro do card.** Aberto, mostra cada passagem de bastão: quem entregou, para quem, o quê e o que se perdeu. Fechado, mostra só quem está com o bastão e quanto falta. Referência: [Agent Handoff](https://www.affectui.com/components/agent-handoff). A volta do bastão precisa ficar clara, e o exemplo não resolve isso.
- **Você responde quando o Gaia para:** em falha ou revisão, escreve o que mudar e ele continua dali. Depende de trabalho novo no motor (M7b do plano), porque hoje `retry` recomeça do zero.
- **Aviso:** o título e o ícone da aba mudam. Notificação do sistema e mensageria ficam para depois.

## Repertório

- **Do usuário:** a tecnologia antiga e a estética das máquinas; a mitologia grega, pela genealogia de Gaia.
- **Do domínio:** o relay e o bastão, a linha de produção, a bancada de teste, a spec com critérios numerados, o diff, o parecer do revisor.

## Aparência

Dito no recomeço da identidade, em 2026-12-15. O resto da aparência continua em aberto.

- **Referências de aparência:** [Linear](https://linear.app/) e [Huly](https://huly.io/), pela delicadeza dos componentes, os traços finos e a paleta escura com tons agradáveis. Vêm daí essas qualidades, não o layout, a marca ou os efeitos de um dos dois.
- **Sensação em repouso:** calmo, mas respirando. Parado não é morto: o que está vivo se mexe devagar, no ritmo de quem respira.
- **De onde vem a metáfora:** da mitologia, com a própria Gaia, e da tecnologia antiga, com a estética das máquinas. O domínio do trabalho (bastão, bancada, carimbo) fica de fora como fonte.

## Anti-referências

- **Quadro genérico de IA:** o que não estava decidido foi preenchido com o mais provável. O visual do affectUI entra aqui: vale a organização, não a aparência. `[inferido]`
- **Worktree de git:** linhas e ramos técnicos, que não dizem nada a quem olha.
- **Sala de controle:** a execução ficou confusa.
- **Slide:** bonito parado, sem servir ao trabalho.
- **Fantasia sem significado:** identidade que não explica o produto. É o maior risco da metáfora escolhida.

## Princípios

`[inferido]`, apresentados na entrevista e sem objeção.

1. O que precisa de você antes do que está rodando.
2. Prova antes da palavra do agente.
3. Calma antes de alarme.
4. Significado antes de enfeite.

## Voz

Seca e factual. Diz o que aconteceu e o que falta, sem adjetivo e sem primeira pessoa: "3 checks passed", "AC-4 has no test". Pode virar personagem no futuro.

O nome do deus vem sempre com a função ao lado, como em "Hefesto · develop", para ninguém precisar decorar nove nomes. `[inferido]`

## Restrições

- **Idiomas:** inglês (padrão) e português.
- **Tema:** escuro (padrão) e claro.
- **Acessibilidade:** WCAG AA, teclado completo, versão sem movimento, estado nunca só pela cor. `[inferido]`
- **Stack:** SPA em React, Tailwind e shadcn/ui, embutida no binário. Só loopback, e fontes empacotadas, porque precisa funcionar sem rede. `[inferido, quanto às fontes]`
- **Prazo:** nenhum informado.
- **Marca existente:** nenhuma. O ícone em `assets/icon.svg` é ignorado.

## Decidido, mas construído depois

- **Nos cards `deep`, a spec espera a sua aprovação.** Nos `standard`, o card segue direto e a conversa mostra o que foi assumido. Hoje o motor nunca para: a fase segue a opção recomendada e registra em `Assumptions`. A identidade já prevê esse momento; a construção fica no M7b do plano, junto com a resposta na conversa.
