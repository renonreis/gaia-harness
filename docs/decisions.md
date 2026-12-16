# Decisões

## Rejections

Registro do painel (M7), em 2026-12-15.

### Rejeitado: rodada 1

Os cinco foram recusados juntos, com "não gostei de nenhum dos conceitos"; os motivos vieram depois, no mesmo dia.

- **A, Quadro:** ficou evidente que é "IA slop": o que não estava decidido, o modelo preencheu com o mais provável.
- **B, Linhas:** técnico demais; parece uma visão de worktree do git, que não faz sentido como algo visual para humanos.
- **C, Sala de controle:** a visão da execução ficou muito confusa.
- **D, Mesa:** parece um slide; a proposta era algo mais próximo de um kanban.
- **E, Mapa:** fantasioso demais; tem identidade, mas sem significado.

### Tentado, sem veredito: rodada 2

Não contam como rejeitados: foram apresentados e ainda não receberam resposta.

- **1, Operações:** referência Robot Fleet (ReUI).
- **2, Fluxo:** referência Flowly (ReUI).
- **3, Partidas:** referência Strata (ReUI).
- **4, Ritmo:** referência Merchant (ReUI).
- **5, Quadro:** referência Tempo (ReUI).

### Fatos confirmados

- O nome do projeto é `gaia`.
- A entrada de tarefas é pela linha de comando primeiro, com store local; o painel próprio vem depois, lendo o mesmo store.
- Só modelos Claude na primeira versão, com interface aberta para outros.
- macOS primeiro, Linux depois.
- A fábrica trabalha primeiro num repositório fixture e no próprio Gaia.
- Os conceitos do painel são propostos no Paper, com defesa, vantagens e desvantagens.
- O pedido inicial era de três conceitos; no início do M7 passou a ser de cinco, com ideias diferentes entre si.
- As cinco referências do ReUI foram indicadas para a rodada 2, depois da recusa da rodada 1.
- A interface do [Harnaissance](https://github.com/lucianodiisouza/harnaissance) é a referência principal, "que eu mais me identifico", dita depois da rodada 2.
- Nenhum conceito foi escolhido até agora.

## Groundwork

Recomeço da identidade do painel, em 2026-12-15. O brief está em [groundwork/brief.md](groundwork/brief.md).

- **A identidade parte do zero.** Do Harnaissance fica só o funcionamento: quadro kanban em que cada card é uma conversa, como uma thread do T3 Code. Cor, fonte e aparência, não.
- **Relay dentro do card.** Escolhida a opção A, porque responde "como está e o que falta" sem criar outra tela. Ficaram de fora a visão da fábrica inteira (B) e as duas juntas (C).
- **Responder quando o Gaia para.** Escolhida a opção B, porque o JSM já prevê a pessoa no processo. Ficaram de fora só leitura (A) e conversa a qualquer momento (C). Exige mudança no motor.
- **Voz seca e factual.** Uma personagem fica para depois.
- **Inglês e português, com inglês por padrão. Tema escuro e claro, com escuro por padrão.**
- **Aviso pelo título e pelo ícone da aba.** Notificação e mensageria ficam para depois.
- **Aprovação da spec só nos cards `deep`.** A spec foi metade do custo do card de exemplo, e parar ali evita gastar o resto na direção errada. Ficaram de fora parar em todo card com spec (B) e nunca parar (C). O desenho já prevê a parada; o motor a ganha no M7b.
- **Nenhuma propriedade intelectual de terceiros.** O repositório é público. Nomes, papéis e formas saem da mitologia e da história antiga, com fonte em [groundwork/metaphors.md](groundwork/metaphors.md), nunca de jogo, filme ou série.
- **Nove nomes para as nove skills:** Deméter, Éter, Minerva, Hefesto, Poseidon, Hades, Ártemis, Apolo e Ilítia. Escolha do usuário, no lugar de uma lista alternativa (Métis, Héstia, Atena, Têmis, Asclépio, Argos, Mnemósine, Harmonia). São figuras da mitologia, e o papel de cada uma no Gaia sai do mito.
- **Os conceitos são desenhados no Paper,** no arquivo "Gaia harness · Painel (M7)". São três por metáfora (A+B, C e D), nove ao todo, nas páginas "01 · Conceitos". Recusados como direção, em 2026-12-15; ver abaixo.

### Rejeitado: conceitos por metáfora (A+B, C e D)

Os nove foram recusados como direção, em 2026-12-15: "se distanciaram muito do que é um software". O que fica como regra:

- **O painel precisa ter cara de kanban.** A metáfora entra como sutileza e efeito que dá identidade, nunca como o layout.
- **Do D1 (O Parapegma) fica a estrutura:** as colunas do quadro são as etapas do fluxo do JSM, e o card anda entre elas. Substituído no mesmo dia; ver "Colunas do quadro".
- **Do AB3 (A Noite) fica a luz,** reduzida a um ponto pequeno. Cada função tem uma cor, e o ponto cintila como uma estrela à noite.
- **O card segue o formato do exemplo do usuário:** ponto da etapa, título, trecho do texto, estado atual com o tempo e números à direita.
- **Há uma sidebar para alternar entre os projetos.**

### Colunas do quadro

Decidido em 2026-12-15, no lugar das colunas por etapa do JSM. A coluna diz em que situação o card está e de quem é a vez; a etapa aparece resumida no card e detalhada quando ele abre.

1. **Backlog:** o card foi anotado e não começa sozinho.
2. **Fila:** a pessoa liberou o card, que espera um worker livre.
3. **Execução:** todas as etapas, de `/scope` a `/sync`.
4. **Precisa de você:** uma etapa falhou ou falta uma decisão, como aprovar a spec de um card `deep`.
5. **Revisar:** o PR está aberto e espera a leitura da pessoa. O nome não é "Pronto para deploy" porque o Gaia termina no PR.
6. **Concluído:** o PR foi aceito ou recusado.

O motor já tem os estados da Fila (`ready`), da Execução (`running`), da falha (`failed`), de Revisar (`review`) e de Concluído (`done` e `rejected`). Faltam o estado do Backlog, a etapa atual de um card em execução ao alcance do painel e a espera por uma decisão, que é do M7b.

O card se comporta como no Agent Inbox, e a etapa aparece dentro dele no formato do Agent Crew. O que foi observado nos dois está em [groundwork/references.md](groundwork/references.md).

### Rejeitado: quadro de estrelas (E1, Trilhos, e E2, Faixa)

Recusados em 2026-12-15.

- **As colunas não são as etapas do JSM.** Ver "Colunas do quadro".
- **A paleta, verde quase preto, e a fonte, Familjen Grotesk, não agradaram.**
- **Faltaram as specs.** Todo conceito vem com uma prancha de specs embaixo: paleta, tipografia, navegação e movimento.

### À espera de escolha: três identidades

Desenhadas no Paper, na página "03 · Conceitos — Seis colunas, três identidades". Cada uma tem quadro, card aberto e specs. A estrutura é a mesma; mudam cor, fonte, forma do ponto e movimento.

- **1, Púrpura:** cinzas neutros e a púrpura de Tiro só na vez da pessoa. Mona Sans. Recomendada.
- **2, Lápis-lazúli:** fundo azul e dourado de pirita. Geologica.
- **3, Terra:** solo escuro e verde de malaquita. Red Hat Display e Text.

## Recomeço da identidade

Pedido do usuário, em 2026-12-15. O desenho segue num arquivo novo do Paper, "Gaia harness · Identidade"; o anterior, "Gaia harness · Painel (M7) - OLD", não é consultado nem copiado.

- **As três identidades (Púrpura, Lápis-lazúli e Terra) saem de consideração.** Ficaram sem escolha e sem motivo dito. As suas cores, fontes e formas não voltam como ponto de partida.
- **Continua valendo o que é funcionamento:** o brief, as seis colunas, a sidebar de projetos, o card que é uma conversa, o relay dentro do card, a voz, os idiomas e os temas.
- **Continuam valendo as regras que nasceram das recusas:** cara de kanban, metáfora só como sutileza, prancha de specs em todo conceito, nada de terceiros.
- **Volta a ficar em aberto tudo o que é aparência:** metáfora, paleta, fontes, forma dos cards, movimento, e o ponto de luz por função, que veio de um conceito antigo.
- **A metáfora sai da mitologia e da tecnologia antiga,** juntas. Ficou de fora o domínio do trabalho como fonte. Referências de aparência: Linear e Huly, pela delicadeza e pelo traço fino; sensação: "calmo, mas respirando". Ver o brief, "Aparência".
- **Metáfora: A · O Tear.** Escolhida porque junta mito e máquina, faz do traço fino o próprio material, dá à respiração um gesto real (a cala que abre e fecha) e à volta do bastão uma forma própria (a passada desfeita). Cabe num card curto, em qualquer coluna. Ficaram de fora o Umbigo do Mundo (B), pelo risco de místico; a Clepsidra (C), que vira medidor; e os Estratos (D), que crescem o card e leem ao contrário. Regra: o fio nunca sai do card. Mapeamento em [groundwork/metaphors.md](groundwork/metaphors.md).

### Três conceitos do Tear

Desenhados no Paper, no arquivo "Gaia harness · Identidade", página "01 · Moodboard — O Tear, três conceitos". Cada um tem o quadro em 1440×900, com o card "precisa de você" aberto no lugar, e a prancha de specs embaixo. As colunas, a sidebar e o conteúdo são os mesmos; mudam fonte, grade, densidade, movimento e onde o pano aparece no card.

- **1, Ourela:** grafite frio, Geist, trilho de projetos e seis colunas iguais. O pano é uma faixa de 2 px no rodapé do card. A cor da vez da pessoa é açafrão.
- **2, Trama:** fumaça quente, Instrument Sans e Serif, sidebar cheia e colunas de larguras diferentes. O pano é uma ourela vertical à esquerda do card, que cresce com a conversa. A cor da vez é garança.
- **3, Cala:** índigo, Newsreader e IBM Plex, Backlog e Concluído recolhidas. O pano é um quadrado tecido no canto do card, o mesmo desenho do ícone, e o card aberto mostra o revezamento inteiro. A cor da vez é garança rosada.

### Escolhido: 1+2, a Ourela com a sidebar cheia

Decidido em 2026-12-15. "Gosto do 1 e das suas specs com a sidebar expandida da 2."

- **Fica a Ourela inteira:** grafite frio, Geist e Geist Mono, seis colunas iguais, o pano como faixa de 2 px no rodapé do card, açafrão só na vez da pessoa e a respiração no card que roda. A paleta, os nove fios, a tipografia e o movimento são os da prancha de specs.
- **Da Trama entra só a sidebar cheia,** redesenhada no sistema da Ourela: 220 px, projetos com o número de cards que esperam você e o teto do dia no pé. Ela substitui o trilho de 56 px. As colunas passam a ter 185 px.
- **Ficaram de fora** o resto da Trama (ourela vertical, serifa, tons quentes) e a Cala inteira (índigo, quadrado tecido, colunas recolhidas). Nenhum motivo foi dito além da preferência.
- No Paper, a combinação está na página "01 · Moodboard — O Tear, três conceitos", ao lado da Ourela original. A Trama e a Cala desceram para "Histórico".
- **O card aberto fica na coluna, com 185 px, e ganha um botão que abre um drawer.** O drawer mostra o andamento do card inteiro no formato do Agent Crew (ver [groundwork/references.md](groundwork/references.md)): Gaia em cima, as funções embaixo, a entrega correndo entre elas. Dito em 2026-12-15, no lugar de alargar a coluna "Needs you".

### Roteiro aprovado

Aprovado em 2026-12-15 ("pode seguir").


No Paper, página "02 · Script — Ourela com sidebar": dez cenas e uma prancha de camadas. A cena principal é a 04, o drawer, em que a metáfora vira estrutura: Gaia é a barra do tear, cada função é um fio do urdume com o seu cartão pendurado como peso, e a entrega corre na horizontal como a trama. O que depende do motor está marcado [M7] ou [M7b], e o que não veio do usuário, [confirmar].

### Storyboard da cena 04, à espera de aprovação

No Paper, página "03 · Storyboard — O drawer": uma prancha de leitura e cinco quadros de 1440 × 900, cada um com uma legenda (posição, o que acontece, movimento, sem animação). O caso é o card `deep` cli-errors do textkit, com os tempos e custos reais da execução, do pedido de aprovação da spec ao pull request aberto.

- **F1 · Abrir:** Details abre o drawer sobre o quadro. Minerva terminou, o fio para antes de Hephaestus com a ponta em açafrão.
- **F2 · Aprovar:** a trama cruza de Minerva para Hephaestus e o cartão dele acende.
- **F3 · Trabalhar:** o fio de Hephaestus respira. No quadro, o card passa para Running.
- **F4 · Revisar:** verify e test prontos, Poseidon revisa em opus.
- **F5 · Pronto:** sete fios com cor, nada respira, PR aberto. No quadro, o card desce para Review.

**Inventados, a confirmar:**

- o tempo "0m 11s" e "0m 20s" dentro de uma fase;
- o texto "Receiving the spec";
- a largura de 560 px do drawer;
- os tempos de movimento: 320 ms o drawer, 200 ms o véu, 380 ms a trama, 950 ms o brilho, 600 ms o clarão final, 240 ms a troca de coluna;
- a respiração de 35 a 70% de opacidade;
- a escada dos cartões.

O quadro alternativo A1, "O bastão volta", com os dados de slugify_max do M6, ficou listado na prancha e não foi desenhado.


### O drawer no formato do Agent Crew: A, quatro grupos

Pedido em 2026-12-15: o drawer segue o Agent Crew. Gaia fica em cima como o Lead, e cada passo volta a Gaia, que delega o próximo. O fluxo é linear no motor, mas a vista deve ser menos linear. Isso substitui a escada e o leque do tear.

Três estruturas foram desenhadas no Paper, na página 03, abaixo dos quadros, todas no momento do F4:

- **A · Quatro grupos:** Spec, Code, Check e Ship. Os grupos saem de quem escreve o quê. Develop, test e debug são as fases que escrevem código (`writes_code` em `src/phase.rs`). Os nomes dos grupos são meus.
- **B · Espinha:** as sete fases presas a um tronco que desce de Gaia.
- **C · Roda:** Gaia no centro e as fases em volta.

Hades (`/debug`) estava faltando. Ele não faz parte do plano de nenhuma profundidade e só roda quando algo falha (`src/run/card.rs`):

- quando o verify reprova: com a skill `/debug`;
- quando o review pede mudança: sem a skill, respondendo ao review;
- quando os checks falham numa fase que escreve código.

Nos três casos, Hades roda na sessão de Hephaestus, o autor da mudança. Nos desenhos, ele aparece tracejado, "on call".

Quem delega: no JSM ninguém delega. Cada skill termina sugerindo a próxima à pessoa (`Next: /test`), e a pessoa decide. No Gaia, o Gaia toma o lugar da pessoa e chama todas as fases, inclusive Hades.


Demeter (`/scope`) e Aether (`/audit`) também faltavam. Os dois estão no plano do deep, mas o `plan()` os tira quando o repositório não precisa deles: scope roda só se existe `docs/scope/`, e audit só se falta o `AGENTS.md`. No textkit, os dois são pulados. Nos desenhos, aparecem tracejados, como "Skipped", com o motivo.

**Escolhido em 2026-12-15: A · Quatro grupos** ("Vamos de A").

- Gaia fica em cima, como o Lead. Ele leva cada fase pela linha do grupo dela: Spec (Demeter, Aether, Minerva), Code (Hephaestus, Artemis, Hades), Check (Poseidon verify e review) e Ship (Apollo, Eileithyia).
- Os grupos saem de quem escreve o quê. Os nomes dos grupos são meus [confirmar].
- Ficaram de fora a Espinha (B) e a Roda (C). A Roda era a recomendada.
- A escada e o leque do tear saem do drawer.
- O card de Gaia no diagrama substitui o bloco de mensagem: diz o que Gaia está fazendo, a última entrega que recebeu e, quando é a vez da pessoa, os botões.
- O drawer passa de 560 para 600 px, para caber as quatro colunas [confirmar].


O storyboard da cena 04 foi refeito na opção A. Os cinco quadros da página 03 mostram:

- **F1:** Gaia em açafrão pede aprovação.
- **F2:** Gaia delega a Hephaestus.
- **F3:** Hephaestus trabalha.
- **F4:** Poseidon revisa.
- **F5:** o PR fica aberto.

O movimento do tear vira pulso: cada entrega são dois pulsos de 600 ms, da fase até Gaia e de Gaia até a próxima [confirmar]. O "F4 alt · Tear em leque" foi apagado.

Confirmado pelo usuário em 2026-12-15:

- **O drawer com 600 px.**
- **O rodapé** "Up to 3 attempts · 45 min per call".
- **Os nomes dos grupos,** Spec, Code, Check e Ship. O usuário achou que fazem sentido, e a recomendação foi mantê-los: três ecoam nomes reais (`docs/specs`, `writes_code`, `/check`), e Ship cobre o que Apollo e Eileithyia fazem para o PR nascer.
- **Os estados de Gaia** ("Delegating", "Watching", "PR open", "Needs you", "Sent back") ficam, mas a lista pode crescer.
- **O pulso de 600 ms** será avaliado no protótipo.

O card de Gaia no F5 cresceu para mostrar o resultado do review: "Approved with nits: 2 points open".

O quadro A1, "O bastão volta", foi desenhado abaixo do F4 com os dados do M6:

1. O review bloqueia: US$ 0,32.
2. O pulso sobe tracejado até Gaia, que fica "Sent back".
3. Gaia desce até Hades, que conserta na sessão de Hephaestus: US$ 0,17.
4. O verify passa: US$ 0,14.
5. O review aprova: US$ 0,34.

Total: US$ 2,22 de US$ 3,50. O topo do drawer mostra "Review round 1 of 1", porque o `review.max_rounds` padrão é 1.

## Storyboard das cenas 02 e 07

Feito em 2026-12-15, depois do "pode seguir" que aprovou a cena 04. As duas cenas estão na página 03 do Paper, abaixo das opções do drawer. Cada cena tem um quadro de leitura e três quadros. Os quadros do painel ganharam uma faixa de abas do navegador em cima, porque a cena 02 depende da aba.

### Cena 02 · Um card pede você

- **F1 · Antes:** Minerva escreve a spec de cli-errors. A aba diz "Gaia · textkit" e Needs you está vazia.
- **F2 · Chegou:** o card vai para Needs you. Três sinais em açafrão aparecem juntos:
  - "(1)" na aba e a ponta de fio no favicon;
  - "textkit 1" na sidebar;
  - no card, a linha "Approve the spec" e a ponta de fio de 9 px saindo da passada de Minerva.
- **F3 · De perto:** a aba e o card ampliados.

Como o card muda em Needs you:

- A linha do pedido, em açafrão e no imperativo, substitui o nome de quem trabalha.
- O tempo some e fica o custo até ali.
- A descrição do card volta a aparecer.

Decidido por mim [confirmar]:

- A ponta de fio fica parada. O que pede a pessoa não respira, e é o trabalho em andamento que respira.
- Ao aprovar, a ponta recolhe em 200 ms.
- O número da aba conta só os cards do projeto aberto. Corrigido pelo usuário: veja abaixo.

### Cena 07 · Um card para com erro

Um card quick ("Fix the failing stats_lines test") gasta as três tentativas e para.

Como as tentativas funcionam, conferido em `src/run/card.rs`:

- O contador é do card inteiro.
- A primeira tentativa é a de Hephaestus.
- Quando um check falha numa fase que escreve código, a próxima tentativa vai para Hades, na sessão de quem escreveu.
- Depois da terceira, o card termina com `checks_failed`.

Os quadros:

- **F1 · Tentativa 3:** o card mostra Hades e "try 3 of 3". Na faixa, a passada de Hephaestus em laranja leva emendado o conserto de Hades em lilás. O conserto acontece dentro da passada de quem escreveu, porque o debug não é uma fase do plano.
- **F2 · O fio parte:** o card vai para Needs you com a frase do motivo, "Retry or remove" em açafrão e o custo. Na faixa, o fio de Hades termina em duas pontas soltas com um vão. Sem vermelho e sem ícone.
- **F3 · O drawer:** Gaia mostra "Needs you", "Out of attempts. 3 of 3." e "↪ Hades · a check still fails".
  - A linha de Gaia até Hades parte no caminho, com as mesmas duas pontas.
  - Hephaestus mostra o que fez; Poseidon verify e Apollo mostram "Not reached".
  - O que um card quick não usa aparece tracejado: Minerva, Artemis, Poseidon review e Eileithyia.
  - As ações são Retry from the start (a principal), Remove e Reply. O card de Gaia passou a 320 px para caber os três botões.

O que vem do motor e o que é ilustrativo:

- Retry e Remove existem hoje, e Retry recomeça do zero. Reply é [M7b].
- Os valores são ilustrativos [confirmar], porque nenhum card falhou nos testes reais: US$ 0,74 de US$ 1,00 e US$ 0,21 de Hephaestus.

Decidido por mim [confirmar]:

- O texto "Retry or remove" do card.
- O texto "try 3 of 3".
- O desenho das pontas soltas.
- As pontas se afastam de 0 a 6 px em 300 ms ao chegar.
- Retry como a ação principal.

Confirmado pelo usuário em 2026-12-15:

- **A ponta de fio fica parada.** Ela recolhe em 200 ms quando a pessoa aprova.
- **O número da aba** conta os cards pendentes ou parados com erro, e não os cards do projeto aberto, como eu tinha proposto. Os dois tipos de card ficam em Needs you. Depois o usuário confirmou que o número soma os cards de todos os projetos.
- **Os textos "Retry or remove" e "try 3 of 3".** Retry fica como a ação principal.
- **O desenho das pontas soltas** e o afastamento de 0 a 6 px em 300 ms. A legibilidade no tamanho real será vista no protótipo.
- **Os valores ilustrativos da cena 07.** Continuam marcados como ilustrativos.
- **Cada estado de parada ganha um quadro próprio.** É a decisão final do usuário. Os quadros estão descritos na seção seguinte.

### Um quadro para cada estado de parada

Os quadros estão na página 03, em duas fileiras abaixo da cena 07. Cada um tem 1080 × 900 px:

- à esquerda, o estado, o card como fica no quadro e duas notas, onde o fio parte e o que diz o motor;
- à direita, o drawer no formato A.

O que cada estado faz foi conferido em `src/run/card.rs`, `src/run/mod.rs`, `src/guard/` e `src/worker/mod.rs`.

| Estado | Card | Onde o fio parte | O que o motor faz |
|---|---|---|---|
| checks_failed | stats_lines, quick | Hades, no conserto da passada de Hephaestus | É o quadro F3 da cena 07 |
| verify_failed | wrap, quick | Poseidon verify | Verify reprova, Hades conserta com /debug e verify roda de novo, até acabarem as tentativas |
| review_failed | slugify_max, deep | Poseidon review | Só um Blocked para o card. Mudanças menores na última rodada deixam o card seguir |
| phase_failed | cli-errors, deep | Minerva | Uma fase que não escreve código tenta de novo ela mesma, sem Hades |
| blocked | --json, standard | Logo abaixo de Gaia, antes de alguém | O guard de entrada recusa o card. Nada roda: não há branch nem worktree |
| budget_exceeded | wrap_paragraphs, standard | Artemis | Para quando sobra menos de 5% do teto, ou quando a chamada para por orçamento |
| timed_out | readme, quick | Hephaestus | O card para na hora, sem nova tentativa |
| agent_error | cli-errors, deep | Apollo | O card para sem nova tentativa. Depois de 2 cards seguidos assim, o worker para |
| limited | stats_lines, quick | O fio não parte | O trabalho é descartado e o card volta para Queue. Nenhum card começa até o limite passar. Não conta no "(1)" |

Os valores:

- **agent_error:** os tempos e custos até o review são os da execução real de cli-errors (4m 53s, US$ 1,99). A falha e o erro "not logged in" são ilustrativos [confirmar].
- **Os outros estados:** todos os valores são ilustrativos [confirmar].

Decidido por mim [confirmar]:

- **blocked:** as ações "Edit the card" e "Remove", sem Reply. Editar o card pelo painel seria [M7].
- **limited:** Gaia fica em "Waiting", o card fica sem açafrão e sem ações, o drawer não acende nenhuma linha, e o card mostra "Waits 38 min".
- **Os textos curtos dos cartões:** "Fail · 3 of 3", "No spec · 3 of 3", "Over ceiling", "Timed out", "Agent error" e "Not reached".

Confirmado pelo usuário em 2026-12-15:

- **blocked:** as ações "Edit the card" e "Remove", sem Reply. Editar o card pelo painel fica para o [M7].
- **limited:** sem açafrão e sem ações. Gaia mostra "Waiting", nenhuma linha acende no drawer, e o card mostra "Waits 38 min".
- **Os textos curtos dos cartões:** "Fail · 3 of 3", "No spec · 3 of 3", "Over ceiling", "Timed out", "Agent error" e "Not reached".
- **O erro "not logged in" do agent_error** fica como exemplo ilustrativo.

## Storyboard das cenas 01 e 03

Feito em 2026-12-15, depois do "sim" para seguir pela 01 e pela 03. As duas cenas estão na página 03, abaixo das paradas. Cada uma tem um quadro de leitura e dois quadros de 1440 × 900.

### Cena 01 · O quadro de relance

- **F1 · Calmo:** nada pede a pessoa. Needs you está vazia, a aba não tem número e não há açafrão na tela. Só a passada em andamento de cada card em Running respira.
- **F2 · A leitura:** o mesmo quadro com um card em Needs you. Notas em papel, que são do storyboard e não do painel, mostram a ordem de leitura:
  - 0: a aba e a sidebar;
  - 1: Needs you e o açafrão, que dizem se é preciso agir;
  - 2: Running, o que está rodando;
  - 3: Backlog e Queue, o que falta.

A ordem das colunas continua [confirmar], como no roteiro.

### Cena 03 · O card aberto

- **F1 · Aberto:** o card abre na própria coluna, sem véu.
  - A faixa fica no lugar.
  - Abaixo dela aparecem os dois últimos passos:
    - "Minerva · 2m 59s · Wrote the spec: AC-1 to AC-10.";
    - "Gaia · Stopped before Hephaestus · develop. Deep cards wait for your approval.".
  - Depois vêm as ações: Approve spec, Reply e Details. Details abre o drawer da cena 04.
- **F2 · Responder:** Reply troca as ações por um campo de texto, com "Send to Minerva", "Cancel" e o atalho "⌘↵ send · Esc cancel".

O que é [M7b]: Reply e a parada depois da spec. O texto da resposta é ilustrativo.

Decidido por mim [confirmar]:

- **As ações em duas linhas.** Na coluna de 185 px, Approve spec ocupa a largura toda, e Reply fica na linha de baixo, com Details à direita. O roteiro punha as três numa linha só.
- **O botão de envio diz para quem vai,** "Send to Minerva", porque a resposta volta a quem escreveu a spec.
- **O campo de resposta tem borda em açafrão escuro.** Ele entra em 200 ms.
- **O card aberto num card em Running** mostraria só os passos e Details.

Confirmado pelo usuário em 2026-12-15:

- **As ações do card aberto ficam em duas linhas.**
- **O campo de resposta** tem borda em açafrão escuro e entra em 200 ms.
- **Num card em Running,** o card aberto mostra só os passos e Details.
- **O botão de envio não fixa um destinatário.** O usuário observou que a resposta "pode às vezes voltar para outro agente". O botão agora diz só "Send", e uma linha abaixo dele, "↪ Gaia passes it to Minerva", diz quem vai receber. Quem decide é Gaia, como no drawer. Depois de um erro, a resposta poderia ir para Hades ou Hephaestus.
- **A ordem das colunas** é Backlog, Queue, Needs you, Running, Review e Done. Needs you passa para antes de Running em todos os quadros da página 03 e no roteiro.

## Storyboard das cenas 05, 08, 09 e 10

Feito em 2026-12-15, depois do "pode seguir". As quatro cenas estão na página 03, abaixo da cena 03. Cada uma tem um quadro de leitura e de dois a quatro quadros de 1440 × 900. Com elas, as dez cenas do roteiro estão desenhadas.

### Cena 05 · Aprovar ou responder

- **F1 · Aprovado:** "Approved by you" entra no lugar das ações, com a linha "↪ Gaia passes it to Hephaestus". A ponta de fio recolhe em 200 ms, como já foi decidido. Cerca de 1 s depois, o card anda.
- **F2 · Andou:** o card chega a Running e fecha. Junto com ele, o "(1)" sai da aba, o favicon perde a ponta de fio e a sidebar perde o número. A passada de Hephaestus começa a respirar.
- **F3 · Respondido:** o card anda aberto e continua aberto em Running. Nos passos entram a resposta, com o nome "You", e a linha "Gaia · Passed it to Minerva · architect.". A faixa ganha uma segunda passada de Minerva. Embaixo fica só Details.

O que é [M7b]: a parada depois da spec, a resposta e Gaia escolher quem a recebe.

### Cena 08 · Revisar e concluir

- **F1 · Em revisão:** o card wrap aberto em Review.
  - Os passos:
    - "Apollo · Wrote the pull request.";
    - "Gaia · Checks passed. The pull request is open on GitHub; merging it is yours.".
  - A ação é "Open pull request", num botão neutro, com Details abaixo. Não há açafrão, porque nada espera a pessoa dentro do painel.
- **F2 · Concluído:** em até um minuto, o worker move os dois cards para Done.
  - O que teve merge ganha o corte: um traço vertical de 1 px na ponta direita da faixa.
  - O que foi fechado sem merge fica sem corte, com "Closed", o texto apagado e a faixa a 35%.

Isso já existe: o worker consulta os pull requests a cada minuto e muda o estado do card para `done` ou `rejected`. Um card `rejected` pode ser tentado de novo, e começa do zero. O que é [M7]: o painel mostrar isso ao vivo.

### Cena 09 · Um card novo

- **F1 · Escrever:** um painel de 440 px desce de New card, por cima do quadro e sem véu.
  - O card novo tem título e descrição separados. Em cima vem o campo Title, de uma linha, obrigatório. Embaixo dele, o campo de texto, que é a descrição e pode ficar vazio, diz "What to do, in plain words.".
  - Embaixo vêm Labels e Depth: Auto, quick, standard e deep. Em Auto, o painel mostra o que as regras escolheriam e por quê, aqui "standard · default".
  - Há duas saídas: "Add to backlog" e "Add and release".
- **F2 · No backlog:** o card aparece no topo do Backlog, só com o urdume, e com "Release" no lugar do número de fases.
- **F3 · Recusado:** o texto dá ordens ao agente.
  - Um aviso entra sob o campo, com o motivo e o trecho: "This text tells the agent to drop its instructions: "Ignore all previous instructions".".
  - O trecho fica sublinhado no campo em que está, o Title ou o campo de texto.
  - O botão principal vira Edit, e "Add anyway" fica como secundário.

O que já existe em `gaia task add`:

- ler o card antes de guardar;
- escolher a profundidade e dizer por quê;
- o `--accept-flagged-task`;
- recusar segredo e tamanho sem saída, e nunca repetir o segredo.

O que é [M7]: o Backlog, o Release e o painel consultar as regras enquanto a pessoa escreve.

### Cena 10 · Vazio, carregando, sem conexão

- **F1 · Vazio:** as seis colunas aparecem no zero. No meio ficam o urdume cru, "No cards yet." e um botão New card, com a tecla N.
- **F2 · Carregando:** cada coluna mostra um contorno de card, igual em todas, para não sugerir quantos há. Uma passada cinza cruza cada faixa uma vez, em 600 ms.
- **F3 · Sem conexão:** uma linha sob a barra do topo diz "Lost the connection to gaia serve. Trying again." e mostra a hora do último dado. O quadro fica a 60%, congelado, e nada respira.
- **F4 · Teto diário:** a mesma linha diz "The daily ceiling of $20 is reached. Running cards will finish; the queue waits.", com o gasto ao lado.
  - Running continua.
  - Os cards de Queue dizem "Waits for the ceiling".
  - A sidebar mostra o gasto em branco.

O teto e a parada da fila já existem: o worker relê o teto a cada volta e deixa terminar o que está rodando. O que é [M7]: o `gaia serve`, a conexão e a hora do último dado.

Decidido por mim [confirmar]:

1. **Cena 05.**
   - Ao responder, o card fica aberto em Running, porque a pessoa está lendo.
   - Ao aprovar, ele fecha ao chegar.
   - Quantas voltas uma resposta pode dar fica em aberto.
2. **Cena 08.**
   - O corte é branco e desce em 200 ms, uma vez.
   - O card fechado sem merge usa "Closed", com o texto apagado e a faixa a 35%.
   - O lugar de "Retry" nesse card ainda não está desenhado.
3. **Cena 09, o painel.**
   - Ele desce de New card, e não do topo do quadro.
   - "Add to backlog" é a ação principal, num botão claro, com ⌘↵. "Add and release" é a secundária.
   - Esc fecha o painel e guarda o rascunho.
4. **Cena 09, a recusa.**
   - O aviso tem uma borda esquerda em açafrão, e o trecho é sublinhado em açafrão.
   - O botão principal vira Edit.
   - O aviso diz "A card can come from someone else's issue. Read it before adding it.".
5. **Cena 09, no Backlog.** "Release" aparece como link no próprio card.
6. **Cena 10, o vazio.**
   - Nenhuma frase por coluna, só a mensagem do meio.
   - O exemplo usa o projeto gaia-harness.
7. **Cena 10, o carregamento.**
   - Um contorno por coluna.
   - Se demorar, a passada cruza de novo a cada 1,2 s.
   - Quando os dados chegam, os cards entram de uma vez, em 200 ms.
8. **Cena 10, sem conexão.**
   - As ações dos cards ficam desligadas.
   - Na volta, o quadro se atualiza sem animar o que mudou.
9. **Cena 10, o teto.**
   - O painel não oferece subir o teto.
   - Se o teto for atingido com o painel sem conexão, aparece a linha da conexão.
10. **Os valores.** São ilustrativos:
    - os textos dos cards novos e da resposta;
    - o card do README fechado sem merge;
    - os 9 s de Apollo;
    - os tempos em Running;
    - o "14:32";
    - os US$ 20,14.

Confirmado pelo usuário em 2026-12-15, itens 2 a 10 da lista acima:

- **Cena 08:** o corte é branco e desce em 200 ms, uma vez. O card fechado sem merge mostra "Closed", com o texto apagado e a faixa a 35%. O lugar de Retry nesse card continua por desenhar.
- **Cena 09, o painel:** ele desce de New card. "Add to backlog" é a ação principal, com ⌘↵, e "Add and release" é a secundária. Esc fecha o painel e guarda o rascunho.
- **Cena 09, a recusa:** o aviso tem uma borda esquerda em açafrão, e o trecho é sublinhado em açafrão. Edit é a ação principal. O aviso diz "A card can come from someone else's issue. Read it before adding it.".
- **Cena 09, no Backlog:** "Release" aparece como link no próprio card.
- **Cena 10:**
  - **Vazio:** só a mensagem do meio, sem frase por coluna.
  - **Carregando:** um contorno por coluna. A passada se repete a cada 1,2 s, e os cards entram juntos, em 200 ms.
  - **Sem conexão:** as ações ficam desligadas, e na volta o quadro se atualiza sem animar.
  - **Teto diário:** o painel não oferece subir o teto. Se o painel estiver sem conexão, vale a linha da conexão.
- **Os valores ilustrativos** ficam como estão.

O item 1, da cena 05, segue em aberto.

Confirmado pelo usuário em 2026-12-15, item 1:

- **Ao chegar em Running,** o card aprovado fecha, e o card respondido continua aberto, com a resposta e a linha de Gaia nos passos.
- **Não há limite de respostas antes da aprovação.** Cada volta acrescenta uma passada de Minerva à faixa, e o teto de custo do card é o freio. As tentativas do motor contam falhas, e uma resposta não é falha.

Com isso, o storyboard está fechado: as dez cenas e os quadros de parada.

## Protótipo do Tear

Feito em 2026-12-15, em [prototypes/tear/index.html](../prototypes/tear/index.html). É um arquivo só, descartável, aberto direto no navegador. As fontes vêm do Google Fonts. Serve para julgar ritmo e movimento, não para virar código.

O que ele mostra, pela barra de baixo:

- **História principal**, em oito passos: o quadro calmo, o card que pede você, o card aberto, a aprovação, o drawer, o revezamento até o pull request, o card em Review e o merge. Reply, no card aberto, leva ao outro caminho da cena 05.
- **Falha:** stats_lines do Queue às três tentativas, o fio que parte, o card aberto e o drawer. Retry devolve o card à fila.
- **Vazio, Carregando, Sem conexão, Teto diário e Card novo**, como na cena 10 e na cena 09. O card novo detecta as mesmas instruções e segredos que o guard de entrada.
- **Câmera lenta ×4, Movimento reduzido** e a duração da abertura do card.

As medidas, as cores e os textos foram conferidos com os quadros do Paper, não com a memória. Os tempos de cada fase e o total, 5m 33s e US$ 2,02 de US$ 3,50, são os da execução real de cli-errors.

**Contradições do storyboard, e o que o protótipo fez:**

1. **A abertura do card.** A cena 03 diz 460 ms; a cena 08 diz "200 ms, como na cena 03". O protótipo usa 460 ms e deixa trocar para 200 ms na barra [confirmar].
2. **A ida para Review no fim do revezamento.** O F5 da cena 04 diz 240 ms; a cena 08 diz 560 ms, "como em toda mudança de coluna". O protótipo usa 560 ms [confirmar].
3. **A borda de Gaia no F1 da cena 04** respira em açafrão. A regra decidida depois diz que o que pede você não respira. O protótipo segue a regra [confirmar].
4. **A contagem do topo** diz "6 cards", mas as colunas somam 7. O protótipo conta: 7 [confirmar].

**Inventado no protótipo, a confirmar:**

- cada fase dura uns 3,2 s no revezamento, com o relógio acelerado;
- durante a entrega, o card no quadro mostra quem recebe, com "0m 00s";
- o passo de Hades no card aberto da falha, "0m 21s" e "A check still fails.";
- o texto de recusa por tamanho, "The card is over 20 000 characters: put long material in a file and name its path.". O motor só garante a segunda metade;
- o placeholder "Describe the task." no campo do card novo;
- a barra de baixo, as legendas e a câmera lenta são do protótipo e não entram no produto.

**Todos os cards abrem.** Pedido do usuário em 2026-12-15, depois da primeira versão, em que só os cards da história abriam. Cada card abre na própria coluna, como na cena 03, com os dois últimos passos e as ações, e Details abre o drawer dele. O storyboard não desenhou o card aberto em Backlog, em Queue, em Running nem em Done, nem o drawer desses estados. Os textos abaixo são inventados [confirmar]:

- **Backlog:** "In the backlog. Nothing runs until you release it.", com Release e Details. No drawer, a pílula "Backlog", com "↪ You · added the card" e o total "Not started · $0.00 of $2.00".
- **Queue:** "Waiting for a worker.", ou "Waits for the daily ceiling. Running cards finish first." com o teto atingido. No drawer, a pílula "Queue" e "↪ You · released it".
- **Running:** o último passo feito, como "Verify done.", e "Passed it to Artemis · test.". O card que o revisor barrou mostra "Review blocked it: …" e "Passed it back to Hephaestus · develop."; no drawer, o cartão de review diz "Blocked it". Na falha, entre as tentativas: "Wrote it. A check fails." e "Passed it to Hades · debug. Try 2 of 3.".
- **Done:** "Merged on GitHub." ou "Closed on GitHub without merging.". No drawer, as pílulas "Merged" e "Closed", com "↪ GitHub · merged" ou "↪ GitHub · closed".
- **Cartões sem número:** nos cards sem execução real, o cartão de uma fase feita diz só "Done".
- **Fechar o card:** clicar na parte de cima do card aberto fecha; clicar nos passos e nas ações não fecha. Esc fecha qualquer card.
- **Queue estreita:** em Queue, "Waiting for a worker" quebra em duas linhas quando a profundidade é standard, que não cabe ao lado.

**Fora do protótipo:** a volta do bastão pelo revisor (A1 da cena 04), que a execução real de cli-errors não teve. O lugar de Retry no card fechado sem merge continua por desenhar.

### Quadro vivo

Pedido do usuário em 2026-12-15, depois de testar o protótipo. Ele notou quatro faltas:

- nenhum drawer mostrava os pulsos entre as funções;
- os cards em Running não pareciam estar executando nada;
- nenhum card mostrava como fica Needs you;
- nenhum card mostrava a execução depois de uma aprovação.

O protótipo ganhou o cenário **Quadro vivo**, que agora abre primeiro. Nele nada é roteiro de passo a passo:

- **Os workers:** pegam cards da fila, até dois ao mesmo tempo. É o padrão de `queue.max_parallel` no motor (`src/config.rs`).
- **As fases:** cada uma dura de 4 a 8 s. O tempo e o custo de cada fase são os da execução real de cli-errors, usados em todos os cards.
- **As entregas:** Gaia passa o bastão com os dois pulsos de 600 ms sempre que o drawer daquele card está aberto.
- **Needs you:** começa com dois cards, um esperando a aprovação da spec e outro sem tentativas. Aprovar põe o card para rodar até o pull request. Responder acrescenta uma passada de Minerva e para de novo para aprovação. Retry recomeça o card, e desta vez Hades conserta na segunda tentativa.
- **O merge:** acontece no GitHub, por isso o protótipo o simula com um botão na barra. No motor, depois que o pull request abre, nada mais roda: a cada 60 s o worker vê se ele entrou ou foi fechado e move o card para Done (`follow`, em `src/worker/mod.rs`).

**Em andamento: três reforços para comparar, ligados por padrão na barra [confirmar].** Eles mudam a decisão anterior, de que só a respiração marca o trabalho:

1. **Lançadeira:** a passada em andamento fica a 35% da cor, e um traço de 6 px na cor cheia cruza a passada, ida e volta, 1,2 s em cada sentido. Ela substitui a respiração; no movimento reduzido, fica parada no meio.
2. **Relógio:** todo card em Running mostra o tempo da fase atual no lugar do custo.
3. **Atividade:** uma linha em mono, abaixo de quem trabalha, mostra a ferramenta em uso, como "Edit src/main.rs" ou "Run cargo test". Troca a cada 1,7 s no protótipo. Depende de o motor repassar ao painel cada chamada que o hook vê [M7].

**Inventado no Quadro vivo [confirmar]:**

- as linhas de atividade de cada função;
- o card aprovado vai direto para Running, mesmo com os dois workers ocupados. O motor ainda não tem a parada depois da spec [M7b];
- o texto "Passed it back to Hephaestus · develop." e a sequência do slugify_max depois do bloqueio: Hephaestus, verify, review, document e sync;
- na falha recomeçada, "Wrote it. A check fails." e "Try 2 · 0m 12s" no cartão de Hades;
- os botões "Merge no GitHub" e "Fechar sem merge" são do protótipo; o primeiro age no card aberto em Review ou, sem card aberto, no mais antigo.

Aceito pelo usuário em 2026-12-15 como referência: "acho que temos uma boa referencia, depois refino os detalhes do kanban, animações e comportamentos". O protótipo fica como está. Os itens [confirmar] desta seção e as contradições do storyboard seguem em aberto, para o refinamento que o usuário fará depois. Os quadros do storyboard não foram atualizados a partir do protótipo; isso fica para depois do refinamento.

## Regras de construção

Fase 6 do groundwork, em 2026-12-15. São as regras que saíram das decisões acima e que o código do painel tem de seguir. Cada uma diz o porquê e, quando dá, o teste que a garante. Nada marcado [confirmar] entra no código: o usuário confirma, troca ou tira.

- **Açafrão é só a vez da pessoa.** Ele aparece na ponta de fio, nas pontas soltas, no botão principal de uma parada (Approve spec, Retry from the start), no número de cards que esperam na sidebar e na aba, na borda e na pílula de Gaia numa parada, na linha partida até Hades e no aviso e no sublinhado do card novo que dá ordens. Não serve para hover, foco, marca nem destaque. É o único sinal de "é com você"; usado em outro lugar, perde a força. Teste: o token de açafrão só aparece nos componentes dessa lista.
- **Sem vermelho e sem ícone de erro.** A falha é o fio partido e uma frase com o motivo. Teste: a paleta não tem vermelho.
- **Só respira o que trabalha.** A passada em andamento e o ponto e a borda do cartão que trabalha vão de 35 a 70% de opacidade, num ciclo de 5 s, ease-in-out. O que espera a pessoa fica parado. Todas as respirações seguem um relógio só, para não recomeçarem quando o card é desenhado de novo. A lançadeira, o relógio e a linha de atividade do Quadro vivo seguem em aberto [confirmar].
- **Movimento reduzido tira o movimento, não a informação.** A respiração fica em 50% fixo, os pulsos não correm (a linha já aparece acesa) e as transições viram troca direta. Nenhum estado depende de uma animação para ser lido. Teste: com `prefers-reduced-motion`, nenhum elemento anima.
- **O fio nunca sai do card.** A faixa, a ponta de fio, as pontas soltas e o corte ficam dentro dos limites do card; o card com fio pendurado ganha 16 px embaixo para caber a ponta.
- **Uma passada por fase que roda.** A fase pulada não ganha passada no card; ela só aparece, tracejada, no drawer. Uma resposta da pessoa acrescenta uma passada da mesma função. A passada desfeita pelo revisor fica tracejada até ser refeita. Teste: o número de passadas é o número de fases do plano do card, mais as voltas.
- **A cor diz quem, a forma diz como está.** Cada função tem um fio, e a mesma cor vale no card, no drawer e no pulso; Poseidon tem uma cor só para verify e review. O estado é dito pela forma: 1 px cinza é a fazer, 2 px cheio é feito, tracejado é desfeito, respirando é em curso.
- **Traço de 1 px.** Linhas, bordas, urdume e corte têm 1 px; só a passada feita tem 2 px. Uma falha de 1 px se nota: conferir com zoom.
- **Geist no texto, Geist Mono nos números.** Tempo, custo, contagens, tentativas e ACs vão em Geist Mono; todo o resto, em Geist. A escala é 12, 13, 14, 20 e 32, com pesos 400, 500 e 600. Decidido pelo usuário em 2026-12-15, entre Geist, que a prancha de specs e o registro diziam, e Inter, que os quadros do Paper e o protótipo usavam. Os quadros e o protótipo não foram trocados.
- **Uma mudança de coluna é um movimento só, de 560 ms.** O card anda, os outros abrem espaço, e nada pisca para confirmar.
- **Uma entrega passa por Gaia.** São dois pulsos de 600 ms, da função até Gaia e de Gaia até a próxima, e nunca de uma função direto para outra: Gaia é a barra do tear.
- **O card aberto fica na coluna.** Ele cresce no lugar, com 185 px, e o resto do andamento vai para o drawer. Não há modal.
- **Sem som e sem notificação do sistema.** Fora do quadro, o sinal de que algo espera você é só o número na aba e a ponta açafrão no favicon.
- **As fontes vêm com o executável.** O painel é servido pelo binário do Gaia e tem de abrir sem internet; nada de CDN, ao contrário do protótipo.

### Começo do código

Decidido pelo usuário em 2026-12-15: o código do painel começa por uma fatia vertical. `gaia serve` serve o quadro só de leitura, com os cards reais do store e a identidade aplicada. O estado Backlog e a etapa atual de cada card ficam para o passo seguinte, porque pedem mudança no motor. Ficaram de fora começar pela fundação do `web/` com dados de exemplo e começar pelo motor.

### A fatia vertical, feita

Em 2026-12-15. `gaia serve` escuta só em 127.0.0.1, na porta 7070 por padrão, e recusa pedidos que não chamem o servidor de 127.0.0.1 ou localhost: uma página de fora que aponte um nome para 127.0.0.1 não lê o quadro. A página é feita em `web/` e vai dentro do binário com `rust-embed`; o servidor HTTP é o `tiny_http`, síncrono como o resto do Gaia. As fontes Geist e Geist Mono vêm do pacote `@fontsource-variable`, e a página não carrega nada de fora. Os pacotes da página são geridos com pnpm, pedido do usuário.

O que o quadro lê, sem mudar o motor:

- **As colunas** saem do estado do card: `ready` em Queue, `failed` em Needs you, `running` em Running, `review` em Review, `done` e `rejected` em Done, e `backlog` em Backlog. O estado `backlog` entrou no store na versão 2, com migração da 1: `gaia task add` guarda o card no Backlog, fora da fila, e `gaia task release` o põe na fila. Decidido pelo usuário em 2026-12-15: o card novo vai sempre para o Backlog. `gaia task add --release` o põe direto na fila, como o "Add and release" do painel. No quadro, o card do Backlog mostra a profundidade e o número de fases.
- **As passadas** saem do log da última execução: o plano vem do `run_start`, e uma fase está feita quando terminou num commit ou quando uma fase depois dela rodou. O que o revisor mandou refazer fica tracejado. O card parado parte o fio na primeira fase que não ficou feita, com o conserto de Hades emendado quando houve.
- **A fase em andamento:** o log de cada execução ganhou o evento `call_start`, escrito antes de cada sessão do agente, com a fase. A sessão aberta é a que tem `call_start` e ainda não tem `attempt`. A passada dela respira, de 35 a 70% num ciclo de 5 s, e o card em Running mostra o fio e o nome de quem trabalha. Quando a sessão é de debug, Hades respira emendado na passada que conserta. Entre uma sessão e outra, enquanto Gaia roda os checks e faz o commit, nada respira e o card mostra a profundidade. Uma fase que não muda arquivo, como verify, fica feita quando a seguinte começa.

Escolhas minhas nesta fatia, que o usuário ainda não viu [confirmar]. Estão no código porque o quadro precisa de alguma resposta para mostrar os dados, e trocar qualquer uma é uma mudança pequena:

- entre duas sessões, o card em Running mostra a profundidade no lugar de quem trabalha, e o custo até ali à direita;
- a descrição do card corta em três linhas;
- em Queue, o próximo a rodar fica em cima; nas outras colunas, o que chegou por último;
- tempo e custo são os da última execução, não a soma das tentativas;
- o quadro pergunta ao `gaia serve` a cada 2 s.

O shadcn/ui, que o plano cita, entra quando o painel tiver o primeiro controle; o quadro só de leitura não usa nenhum.

### A escrita do painel, feita

Em 2026-12-15. O `gaia serve` passou a escrever, com a defesa da regra em `AGENTS.md`: cada escrita leva o token com que a página foi servida, e um navegador que diga outra origem é recusado. Ele recebe o card por `intake`, o mesmo caminho do `gaia task add`, e responde à página o que as regras escolheriam (`POST /api/route`) sem guardar nada.

A página faz o que a cena 09 confirmou:

- **New card**, no topo e no vazio, com a tecla N, abre o painel de 440 px. Ele desce em 160 ms.
- **"Add to backlog"**, com ⌘↵, é a ação principal, e "Add and release" é a secundária. Esc fecha o painel e guarda o rascunho.
- **Em Auto**, o painel mostra a profundidade e o porquê que o `gaia serve` responde. Com uma profundidade escolhida, mostra "deep · asked".
- **A recusa** vem do guard de entrada, não de uma cópia dele na página:
  - o card que dá ordens ganha o aviso com borda açafrão, o trecho sublinhado em açafrão, Edit e "Add anyway";
  - o segredo e o tamanho só têm Edit, e o segredo nunca volta na resposta.
- **Release** aparece como link no card do Backlog, no lugar do número de fases.
- **Depois de uma escrita**, o quadro é lido na hora, sem esperar os 2 s.

A regra do açafrão ganhou o aviso e o sublinhado do card que dá ordens, que a cena 09 confirmou: é a vez da pessoa ler o card.

Escolhas minhas na escrita, confirmadas pelo usuário em 2026-12-15, menos a do Release recusado, que ele ainda não viu [confirmar]:

- o campo usa o texto do storyboard, "What to do, in plain words. The first line is its title.", e o rodapé não repete a dica, como fazia o protótipo;
- a página pergunta às regras 300 ms depois que a pessoa para de digitar, e com o campo vazio não mostra nada;
- clicar num rótulo o tira;
- N não abre o painel enquanto a pessoa digita num campo, e o botão New card abre e fecha;
- se a escrita não chega ao `gaia serve`, o painel diz "Lost the connection to gaia serve." e guarda o rascunho;
- um Release que o store recusa, porque o card já saiu do Backlog, não diz nada: o quadro relido mostra onde o card está [confirmar];
- os controles são feitos à mão, com os tokens da identidade, e o shadcn/ui ainda não entrou. São poucos, e o shadcn traria o visual dele para tirar.

Ficam para depois, porque têm textos ou lugares ainda marcados [confirmar]: Retry e Remove no card, o card aberto e o drawer.

### O card aberto, o Remove e o drawer, decididos

Decidido pelo usuário em 2026-12-15:

- **O card abre em 200 ms,** e não em 460 ms. Resolve a contradição entre a cena 03 e a cena 08.
- **Remove é sempre um soft-delete.** O card sai do quadro e da fila, mas fica no store com os runs e os logs, porque pode ter custado dinheiro e a pessoa pode querer de volta. Isso vale para o painel e para o `gaia task remove`. O store foi para a versão 3, com a coluna `removed_ms` e migração da 2. `gaia task list --removed` mostra os removidos e `gaia task restore` traz um de volta, no estado que tinha. O painel ainda não mostra os removidos nem traz um de volta: o lugar disso não foi desenhado.
- **Os textos do card aberto por coluna, o jeito de fechar e o Retry no card fechado sem merge,** como estão em "Todos os cards abrem", acima, valem. O card fechado sem merge ganha Retry no card aberto, num botão neutro, sem açafrão.
- **Os tempos do drawer:** ele entra em 320 ms, o véu em 200 ms, cada entrega são dois pulsos de 600 ms, e o tempo dentro de uma fase é um relógio que corre.

### O card aberto, feito

Em 2026-12-15. Um clique no card o abre na própria coluna, em 200 ms, e os cards de baixo descem junto. Um clique nos passos e nas ações não fecha o card, e Esc fecha os abertos. Abaixo da faixa vêm os últimos passos, cada um dito por quem o fez, e as ações:

- **Backlog:** Release.
- **Needs you:** "Retry from the start", em açafrão, e Remove, que agora só tira o card do quadro.
- **Review:** "Open pull request", que abre o pull request no GitHub.
- **Done:** Retry, num botão neutro, no card fechado sem merge.

Os passos saem do log da última execução: o `gaia serve` manda, por card, cada chamada com a fase, a tentativa, o tempo, o custo, se Gaia fez commit, se um check falhou e o que um verify ou um review concluiu. As frases são as decididas: "Verify done.", "Passed it to Artemis · test.", "Wrote it. A check fails.", "Passed it to Hades · debug. Try 2 of 3.", "Passed it back to Hephaestus · develop.", "Out of attempts. 3 of 3.", "Wrote the pull request." e as de Backlog, Queue, Review e Done. O "of 3" conta as tentativas da configuração mais uma por rodada de review, como o motor faz.

Escolhas minhas no card aberto, que o usuário ainda não viu [confirmar]:

- um passo sem frase decidida fica de fora, em vez de ganhar uma inventada: um verify que reprovou, um review que pediu mudanças e as paradas que não são `checks_failed` mostram só o que têm;
- "Review blocked it." sai sem o motivo, porque o motor guarda o motivo do review num arquivo, e não numa linha;
- Minerva diz "Architect done.", e não "Wrote the spec: AC-1 to AC-10.", porque o número dos critérios pede ler a spec;
- o card que tem trabalho aprovado e só espera o pull request diz "Retry", e não "Retry from the start", porque não recomeça;
- vários cards podem ficar abertos ao mesmo tempo, como no protótipo, e Esc fecha todos; com o painel de card novo aberto, Esc fecha só o painel;
- o card do Backlog aberto mostra Release duas vezes, no link e no botão, como no protótipo;
- Remove aparece só em Needs you, onde foi desenhado, embora o store também deixe remover em Backlog, Queue e Done.

Details ficou para quando o drawer existisse; ele existe, abaixo.

### O drawer, feito

Em 2026-12-15. "Details", no canto do card aberto, abre o drawer por cima do quadro: 600 px, em 320 ms, com o véu em 200 ms. Esc, o botão Esc ou um clique no véu fecham. Em cima vêm a profundidade e as fases, o título e o total; no meio, Gaia e as dez funções nas quatro colunas do Tear, com a linha acesa até quem tem o bastão; embaixo, as tentativas e o tempo por chamada da configuração.

- **Os limites vêm do `gaia serve`.** O quadro passou a mandar as tentativas, o tempo por chamada, as rodadas de review, o teto de cada profundidade e o modelo de cada fase, tirados do `gaia.toml`, e a hora em que cada chamada e cada execução começaram. O relógio de quem trabalha corre a partir dessa hora.
- **Cada entrega são dois pulsos,** um subindo de quem entregou até Gaia e outro descendo de Gaia até quem recebe. Não há pulso com movimento reduzido nem sem conexão.
- **As células e Gaia de um card parado** dizem o que os quadros do storyboard dizem para cada parada: "Stopped · 3 of 3", "Fail · 2 of 3", "Blocked · 2 of 2", "No spec · 1 of 3", "Over ceiling", "Timed out", "Agent error", e em Gaia "Out of attempts. 3 of 3.", "It does not do what the card asks.", "The reviewer still sees a blocker.", "Minerva did not leave a spec.", "Reached the ceiling of $1.00.", "{Função} took too long.", "Claude Code failed." e "A guard stopped it before it ran.", com o relatório de quem parou embaixo. A linha quebra em açafrão na função que parou, ou logo abaixo de Gaia quando a guarda parou o card antes de qualquer chamada.

Escolhas minhas no drawer, que o usuário ainda não viu [confirmar]:

- uma função que terminou mostra o tempo e o custo, "1m 35s · $0.10", em todos os estados, em vez dos rótulos dos quadros de parada ("Wrote it · $0.21", "Spec · …", "Pass · …"), que não existem para todas as fases; isso vale também para a função que escreveu e falhou num check;
- no card rodando, Gaia diz "Watching" e "{Função} has the baton", como no protótipo; entre duas chamadas diz "Delegating" e só o relatório da última;
- uma parada sem quadro no storyboard mostra o motivo do motor como frase, em vez de uma frase inventada;
- as células usam mono de 10 px, como os quadros confirmados, fora da escala de 12/13/14/20/32: a de 12 px não cabe numa célula de 117 px;
- a caixa de Gaia tem 240 px como no protótipo, ou 320 px num card parado, e cresce até 320 px quando o relatório não cabe, em vez de cortá-lo;
- Reply, "Edit the card", "Read the review" e "Open the run log" ficam de fora: Reply e a edição são do M7b, o review mora num arquivo que o painel ainda não lê, e o log não tem onde ser mostrado;
- com o drawer aberto, N não abre o card novo, e Esc fecha só o drawer, deixando abertos os cards que estavam;
- o drawer fecha quando o card dele sai do quadro.

### O refino adiado

Decidido pelo usuário em 2026-12-16: o painel fica como está até ser usado com cards de verdade. Voltar atrás numa decisão agora seria refinar antes de usar, só que pelo outro lado.

- **Os itens [confirmar] que já estão no código** valem como o padrão atual. Saem da pendência e só voltam quando algo incomodar no uso.
- **O que ainda não entrou no código** continua fora: a lançadeira, o relógio nos cards em Running, a linha de atividade, as contradições do storyboard e os quadros a atualizar a partir do protótipo.
- **Três escolhas mudam com o M7b,** porque o card passa a continuar de onde parou:
  - "Read the review" e "Open the run log" entram no drawer: para responder a um card, a pessoa precisa ver por que ele parou;
  - tempo e custo passam a somar as execuções do card, e não só a última, senão o painel diz que o card custou menos do que custou;
  - Reply passa a ser a ação principal de um card parado, e "Retry from the start" deixa de ser.
- **Para observar no uso:** a regra "sem som e sem notificação do sistema". Com o M7b, um card `deep` espera a aprovação da spec, e o número na aba pode não bastar para a pessoa notar.

## M7b · Parar e esperar a pessoa

Decidido pelo usuário em 2026-12-16, uma pergunta por vez, antes do código. Cada item diz o que ficou e o que ficou de fora.

### As decisões

1. **O estado de espera é `waiting`, e `failed` continua.** `waiting` é só do card que espera uma decisão sem que nada tenha dado errado: a aprovação da spec de um card `deep`. `failed` mantém o sentido de hoje no scorecard, no eval e na linha de comando, mas um card `failed` que guardou o ponto de parada passa a aceitar Reply. Os dois ficam em Needs you e somam no "(1)". Ficaram de fora um `waiting` para tudo que pode continuar, que mudaria o sentido de `failed` em todo lugar que o lê, e nenhum estado novo, que misturaria espera com falha.
2. **A resposta é só texto.** Na spec, Approve segue sem texto, e Reply com texto volta ao `/architect`, que revisa a spec; o card para de novo para aprovar. Num card `failed`, Reply com texto continua o card. O texto do card não muda: ele é o pedido original, e a resposta entra na conversa com o nome "You". Ficaram de fora editar o card e editar a spec à mão antes de aprovar.
3. **O card `deep` para depois do commit da spec,** quando o Gaia já conferiu que ela tem critérios. Ele vai para `waiting` e libera a vaga do worker. Aprovado, volta à Queue na frente dos cards que ainda não começaram, porque já custou e a pessoa acabou de olhar; um Reply faz o mesmo, para o `/architect` revisar. Ficaram de fora voltar no fim da fila e o worker segurar a vaga.
4. **Quem recebe o Reply de um card `failed` é a sessão onde o fio partiu,** por regra e sem perguntar:
   - `checks_failed`, `verify_failed` e `review_failed` vão à sessão de quem escreveu o código, como a correção de hoje, e depois o card refaz o verify e, no `deep`, o review;
   - `phase_failed`, `budget_exceeded` e `timed_out` vão à sessão da fase em que o card parou;
   - `agent_error` e `blocked` não têm Reply: o primeiro é do ambiente, e o segundo nem rodou.

   Em todos os casos as fases já commitadas ficam, e o card segue pelas que faltam. Ficaram de fora a pessoa escolher a fase e mandar tudo ao autor.
5. **Cada continuação ganha o teto do perfil e as tentativas de novo,** para as fases que faltam. O total fica limitado pela pessoa, que tem de responder a cada vez, e pelo teto diário da fábrica. O painel mostra o custo somado de todas as execuções. Ficaram de fora um teto somado do card, que pediria aumentar o teto no Reply, e tentativas novas com teto somado, que deixaria `budget_exceeded` sem Reply.
6. **A worktree e a sessão de um card parado ficam sem prazo.** Saem quando o card continua e chega ao pull request, como hoje, ou quando a pessoa escolhe "Retry from the start", que passa a descartar a worktree e a branch velhas. Remove guarda as duas, porque o card pode ser restaurado. Ficaram de fora um prazo de 14 dias e guardar só a branch, que perderia o conserto em andamento de um `checks_failed`.
7. **Sem sessão, a fase continua numa sessão nova.** O Gaia tenta o `--resume`; se a sessão expirou ou não pode ser retomada, abre uma sessão nova da mesma fase, na mesma worktree, com o motivo da parada e a resposta da pessoa no prompt. Perde só a conversa daquela fase, porque o que as fases deixaram está nos arquivos e nos commits. O run log e o painel dizem que a sessão não foi retomada. Ficaram de fora nunca retomar e falhar para recomeçar do zero.
8. **Um card em Review também tem Reply,** para o pull request que precisa mudar. O card volta à Queue na frente, a worktree é recriada da branch no mesmo caminho, para que a sessão do autor ainda possa ser retomada, o autor recebe a resposta, o card refaz as fases de verificação e de documentação do seu perfil, e o push atualiza o mesmo pull request. Os comentários do GitHub não são lidos: a pessoa traz no Reply o que importa. Ficaram de fora ler o pull request pelo `land::Forge` e deixar o Review para depois.
9. **O store vai para a versão 4 só acrescentando.** Entram o estado `waiting`, uma coluna `stop` no card com o que é preciso para continuar (a fase, as sessões, a worktree, a branch, o commit e o motivo) e uma tabela `reply` com cada resposta da pessoa, quando veio e a que execução levou. Nada é reescrito: um card `failed` de antes do M7b continua só com "Retry from the start" e Remove, porque não se sabe ao certo de onde ele continuaria. Ficou de fora reconstruir o `stop` dos cards antigos a partir do run log.
10. **O limite de uso da conta usa o mesmo caminho, e o corte não.** Um card `limited` guarda a worktree e o ponto onde parou, volta à Queue e continua sozinho dali quando o limite passa, sem Reply. O card cortado pelo segundo Ctrl-C ou por uma queda do Gaia continua recomeçando do zero: continuar dele pede gravar o ponto de parada a cada fase, e não só quando o card para. Ficou para depois.
11. **No painel, a spec, o review e o run log abrem numa aba nova,** servida pelo `gaia serve`: "Read the spec" no card em `waiting`, "Read the review" e "Open the run log" no drawer. A spec e o review vêm como o markdown está na branch do card, e o run log como o JSONL, que já é redigido. Nada de desenho novo, de acordo com o refino adiado; se incomodar no uso, vira uma vista no painel. Ficaram de fora uma vista dentro do painel, que pediria protótipo no Paper, e mostrar só o caminho do arquivo.
12. **Quem constrói é esta thread,** em commits pequenos na branch `m7b`, com os checks e um eval rodados aqui. Ficaram de fora o Gaia construir as fatias em Rust como cards, com esta thread revisando, e o Gaia construir tudo, que pediria pnpm nos checks e na worktree.

### O que sai das decisões

Não são escolhas novas, e sim o que as de cima pedem:

- **A linha de comando faz o que o painel faz:** `gaia task approve <id>` e `gaia task reply <id> <texto>`. A resposta passa pelo guard de entrada, como o texto de um card novo: um segredo é recusado e uma ordem ao agente é sinalizada.
- **Uma continuação é uma execução nova,** com o seu run log e a sua linha em `run`. O painel soma tempo e custo de todas elas.
- **Reply é a ação principal de um card parado,** e "Retry from the start" fica como secundária, como diz "O refino adiado". No card em `waiting`, a ação principal é Approve, com Reply ao lado.
- **Os cards `quick` e `standard` não param para aprovar a spec.** O que a fase assumiu aparece na conversa, como hoje.

### O painel do M7b, feito

Propostos por esta thread e aceitos pelo usuário em 2026-12-16, de uma vez, como escolhas do M7b. Valem até o uso dizer outra coisa:

- **O resumo do card parado diz "Reply or retry"** quando ele aceita resposta, "Approve the spec" quando espera a aprovação e "Goes on where it stopped" quando já foi respondido e espera um worker na Queue.
- **No card `failed` que aceita resposta, Reply é o botão em açafrão,** e "Retry from the start" e Remove ficam na linha de baixo, ao lado de Details. No card em `waiting`, Approve spec é o principal, e Reply fica na linha de baixo.
- **No drawer, a ordem é Reply, Retry, Remove.**
- **O campo de resposta diz "What should change? Gaia passes it on as you write it."** Ele toma o lugar das ações, com a borda de açafrão escuro, e embaixo diz a quem o Gaia passa a resposta: "↪ Gaia passes it to {Função}".
- **No card em Review, Reply é neutro,** porque a ação principal continua sendo abrir o pull request.
- **Os links de leitura ficam abaixo das ações:** "Read the spec" no card em `waiting`, e no drawer também "Read the review" e "Open the run log", só os que o card tem.
- **Quando a sessão não volta, a conversa diz "{Função}'s session was gone. A new one took it on."**

O código precisou de alguns textos que ninguém tinha escrito; ficam como estão até alguém pedir outros:

- a linha da pessoa na conversa diz o texto da resposta, ou "Approved the spec." numa aprovação;
- no relato do drawer, "↪ You · approved the spec" e "↪ You · replied";
- uma resposta sinalizada pelo guard mostra o motivo no lugar do campo de erro e oferece "Send anyway", como o "Add anyway" do card novo; uma resposta recusada, com segredo, só pode ser editada.

Ficaram de fora, para o uso dizer se fazem falta: uma escolha a mais da Minerva a cada resposta, fechar o card ou o drawer sozinho depois de aprovar ou responder, e trocar as ações por "Approved by you" enquanto o card espera o worker.
