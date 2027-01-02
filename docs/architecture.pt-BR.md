# Arquitetura

[English](architecture.md) · **Português (Brasil)**

Uma descrição curta, no formato [arc42](https://arc42.org), do que existe hoje. O que ainda não existe está marcado como
**planejado**. Os motivos das escolhas principais estão nos [registros de decisão](adr/README.md) (em inglês); a operação
do dia a dia está no [runbook](runbook.pt-BR.md).

## Objetivo
Levar uma tarefa até um pull request com um agente de código, deixando três coisas fora das mãos do agente: os limites, os
checks e a publicação.

| Qualidade | O que quer dizer aqui |
|---|---|
| Isolamento | O agente não lê os arquivos do computador nem alcança a rede além de uma lista curta |
| Resultado verificável | Os checks rodam longe do agente, num sandbox limpo |
| Fácil de desfazer | Uma versão ruim volta com um comando |
| Sem dados pessoais | Tudo funciona sem configuração pessoal |

## Limites
- O sandbox precisa do Docker 28 ou mais novo. Ele roda contêineres Linux; as ferramentas em volta rodam no macOS e no
  Linux.
- O agente é o Claude Code, em versão fixa. As tarefas são de projetos Rust ou web: há uma imagem pra cada
  tipo, e os arquivos do projeto escolhem qual. Veja o
  [ADR 16](adr/0016-one-sandbox-image-per-kind-of-project.md) (em inglês).
- Até duas tarefas por vez, cada uma em seu terminal ([registro 26](adr/0026-two-tasks-at-a-time-with-a-lock-each.md)). Uma delas pode ser a [fila](adr/0029-a-queue-starts-approved-issues.md).
  As issues e os pull requests ficam no GitHub, pelo comando `gh`.

## Contexto
C4 nível 1: com quem e com o que o projeto conversa.

```mermaid
flowchart TB
  person(["<b>Pessoa</b><br/>Aprova, responde e faz o merge"])
  gaia["<b>gaia-harness</b><br/>Leva uma issue até um pull request,<br/>com um agente isolado"]
  github["<b>GitHub</b><br/>Issues, código, pull requests e CI"]
  model["<b>API do modelo</b><br/>api.anthropic.com"]
  crates["<b>crates.io ou npm</b><br/>Pacotes"]
  person -->|"roda uma tarefa, responde perguntas"| gaia
  person -->|"marca issues como prontas, faz o merge"| github
  gaia -->|"lê a issue, abre o pull request"| github
  gaia -->|"pedidos do agente"| model
  gaia -->|"baixa, só leitura"| crates
```

## Partes
C4 nível 2: o que roda, e onde.

```mermaid
flowchart TB
  person(["<b>Pessoa</b>"])
  subgraph host["Computador"]
    cli["<b>gaia</b><br/>Rust"]
    record[("<b>Registro e logs</b><br/>~/.local/state/gaia")]
    worktree["<b>Worktree</b><br/>uma por tarefa"]
    layer["<b>Camada do sandbox</b><br/>Bash, dentro do binário"]
  end
  subgraph docker["Docker"]
    agent["<b>Sandbox do agente</b><br/>Claude Code, com o token"]
    diff["<b>Sandbox do diff</b><br/>git, sem rede"]
    checks["<b>Sandbox dos checks</b><br/>sem token"]
    review["<b>Sandbox da revisão</b><br/>Claude Code, com o token"]
  end
  github["<b>GitHub</b>"]
  outside["<b>API do modelo e pacotes</b>"]
  person --> cli
  cli --- record
  cli --> layer
  layer -->|"cópia do projeto"| agent
  agent -->|"arquivos alterados"| diff
  diff -->|"mudança, como texto"| worktree
  layer -->|"original e mudança"| checks
  layer -->|"original e mudança"| review
  worktree -->|"push"| github
  agent -->|"proxy"| outside
  checks -->|"proxy, só pacotes"| outside
  review -->|"proxy"| outside
```

| Parte | Onde | Papel |
|---|---|---|
| Tarefa | `src/task.rs` | Pega a issue, passa pelas etapas e registra como cada uma terminou |
| Fila | `src/queue.rs` | Continua uma tarefa começada, ou escolhe a próxima issue aprovada dos projetos listados se menos de 3 coisas esperam a pessoa. Não dá mais tempo e não pergunta. Veja o [ADR 29](adr/0029-a-queue-starts-approved-issues.md) e o [ADR 30](adr/0030-the-queue-goes-on-with-started-tasks.md). Sem a API, mantém a tarefa e para: [ADR 37](adr/0037-without-the-api-the-queue-keeps-the-task.md). Não começa nada antes da volta de um limite de uso, mesmo depois de parada: [ADR 31](adr/0031-the-queue-remembers-the-usage-limit.md) |
| Etapas | `src/plan.rs`, `src/write.rs`, `src/publish.rs` | Contrato; código e checks; pull request e CI |
| Ajuste | `src/adjust.rs` | Começa uma tarefa a partir de um pull request já aberto e põe mais um commit nele |
| Revisão | `src/review.rs` | O revisor às cegas: o sandbox, as duas respostas e o que pode parar uma mudança. O [`gaia review`](runbook.pt-BR.md#testar-só-o-revisor) roda só ele. Veja o [ADR 18](adr/0018-a-blind-reviewer-whose-proof-the-code-weighs.md) e o [ADR 32](adr/0032-the-review-only-reads.md) |
| Revisão no pull request | `src/public.rs` | O que de uma revisão fica público, e como os textos dela deixam de ter efeito |
| Instruções | `stages/` | O que o agente lê em cada etapa |
| Conferência do contrato | `src/stage.rs` | Compara o que foi prometido com o que foi escrito |
| Guardas | `src/guard.rs` | Textos, segredos, caminhos protegidos e risco. Grava os logs de uma execução, [sem as chaves que conhece](#o-que-fica-fora-dos-logs) |
| Registro | `src/record.rs` | Um arquivo SQLite pra todos os projetos: tarefas, com os limites que a pessoa diminuiu e quantas vezes cada uma foi cortada, tentativas, o [tipo de cada parada](#o-tipo-de-uma-parada), custo e o que pagou por ele, o limite de uso que cada tentativa atingiu e quando ele volta, o que os sandboxes dela usaram deste computador, [cada check e cada espera pelo CI](#como-os-checks-e-o-ci-são-registrados), [cada espera pela pessoa](#como-as-esperas-pela-pessoa-são-registradas), perguntas, correções, o merge de cada pull request e o que cada revisão achou (veja [o que foi entregue](#o-que-foi-entregue)). Também faz e confere uma [cópia de si mesmo](#cópias-do-registro) |
| Uso | `src/usage.rs` | Tempo, turnos, tokens, custo e ferramentas de cada etapa, pelo que o Claude Code informa. Pra uma que foi cortada, veja [abaixo](#o-que-uma-etapa-cortada-usou). Cobrança e estimativa nunca são somadas. Dos eventos já registrados, também quanto o contexto cresceu depois de cada turno, que é exato, e uma estimativa do que cada comando trouxe pra ele. Nela, uma imagem pesa pelos pixels, e sem eles fica `unknown` |
| Relatório | `src/report.rs` | Custo, tempo, esperas pela pessoa, paradas e pull requests de cada projeto num período, só pelo registro. Cada parada tem o seu [tipo](#o-tipo-de-uma-parada), e uma de antes dos tipos mantém o nome do resultado. Ele não interpreta os textos dos motivos, e não consulta o GitHub sobre um merge. Veja [como ler](runbook.pt-BR.md#ver-o-que-cada-projeto-usou-num-período) |
| Testes que falharam | `src/checks.rs` | Lê os nomes dos testes que falharam do que um check imprimiu |
| Medidas | `src/measure.rs` | CPU, memória e disco de cada sandbox e proxy, de cada check e de cada comando longo do agente. Veja [como é medido](#o-que-uma-etapa-usa-deste-computador) |
| Retenção | `src/keep.rs` | Cópias do projeto e do registro, worktrees e as travas do que está em andamento. Comprime logs antigos, e só os apaga quando a pessoa pede. Veja [por quanto tempo os logs ficam](#por-quanto-tempo-os-logs-ficam) |
| Permissões | `src/private.rs` | Mantém a pasta de estado só pro dono. Veja [Segurança](#segurança) |
| Login no GitHub | `src/login.rs` | Entrega o token restrito ao `gh` e aos comandos do Git que falam com o GitHub, e a mais ninguém. Veja o [ADR 45](adr/0045-a-github-token-only-for-gaia.md) |
| Motor do sandbox | `src/layer.rs`, `src/agent.rs` | Chama a camada, limita o tempo e acompanha o agente |
| Progresso | `src/progress.rs` | Mostra cada ferramenta que o agente usa, e o alvo dela, enquanto ele trabalha. Nos checks, preparos e esperas, diz a cada 30 segundos há quanto tempo duram, de uma thread que nunca os segura. Enquanto há trabalho, toda mensagem sai por uma thread de cada saída, então uma que ninguém lê não segura a tarefa. No fim, 5 segundos sem ela receber nada descartam o resto |
| Camada do sandbox | `sandbox/lib.sh` | Dez operações: `create`, `limits`, `copy_in`, `run_in`, `get_diff`, `disk`, `host_disk`, `measure`, `fits`, `destroy`. O único arquivo que conhece o Docker. Veja o [ADR 44](adr/0044-the-operations-of-the-sandbox-layer.md) |
| Testes de fuga | `sandbox/test.sh`, `sandbox/agent-escape.sh` | Provam o isolamento, por script e com um agente de verdade |
| Versões | `scripts/version.sh` | Instala, guarda e volta. Acrescenta quanto tempo cada instalação levou a `~/.local/state/gaia/installs.log`, um arquivo de texto separado do registro, que nunca muda como a instalação termina. Veja [como ler](runbook.pt-BR.md#comparar-o-tempo-das-instalações) |
| Regras de commit e PR | `scripts/rules.sh` | Usadas pelo `gaia`, pelo hook do Git e pelo CI |
| CI | `.github/workflows/` | `ci.yml` testa o código e avisa quando um documento muda sem o par; `rules.yml` confere títulos, textos e commits, e a aprovação dos [arquivos protegidos](#arquivos-protegidos-no-merge) |
| CodeRabbit | `.coderabbit.yaml` | **Planejado:** um serviço externo que só comenta nos pull requests, depois que o mantenedor instalar o aplicativo dele. Veja o [ADR 35](adr/0035-coderabbit-only-comments.md) |

## Fluxo de uma tarefa
1. **Issue.** Precisa estar marcada como pronta pela pessoa e não pode ter sido editada depois. O texto aprovado vai pro
   registro. Com um segredo no título ou no texto, a tarefa não começa nem continua, e a mensagem não o repete.
2. **Planejar.** O agente lê uma cópia do projeto e escreve o contrato. O que ele altera é jogado fora. Uma decisão
   vira pergunta, e a tarefa espera a resposta, quando contradiz a issue, muda a aparência ou o comportamento de outra
   coisa, ou é cara de desfazer. As outras ficam escritas no contrato. Os documentos que têm de mudar aparecem pelo
   nome. O agente conhece o limite de linhas alteradas. Quando estima que a tarefa não cabe, o contrato avisa e sugere
   como dividir; é só um aviso, e a tarefa continua. Separada desse limite, uma estimativa acima de `split_above` faz a
   tarefa perguntar, uma vez e antes de qualquer outra pergunta, se deve ser dividida ou seguir inteira. Inteira, ela segue
   com o mesmo contrato. Dividida, ela termina com as partes sugeridas, que a pessoa abre como issues. Veja o
   [ADR 50](adr/0050-a-task-that-looks-too-large-asks-first.md) (em inglês). Um contrato que sai errado volta pro agente uma vez. As tentativas
   são contadas pelo registro, então rodar de novo não dá outras, e a resposta a uma pergunta do contrato reinicia a
   contagem.
3. **Escrever.** Num sandbox novo, já com os pacotes instalados se o projeto usa pnpm, o agente escreve
   o código, os testes e os documentos. Ele roda só os checks ligados à mudança, um comando pesado por vez, e não
   precisa mostrar que um teste novo pode falhar. Veja o [ADR 33](adr/0033-no-proof-that-a-new-test-fails.md). Os
   arquivos alterados vão pra um segundo sandbox, sem rede, que devolve a mudança como texto.
4. **Conferir.** A mudança é comparada com o contrato. Se não bate, volta pro agente na hora, e a tentativa conta. Se
   bate, um terceiro sandbox, sem o token e sem o modelo, instala os pacotes de novo e roda todos os checks do
   projeto. Só essa rodada vale; o pull request só traz o nome do teste de cada critério, como o agente
   informou. Um segredo na mudança, ou no título ou texto do pull request, também é um erro. O que está
   errado volta pro agente, até o limite de tentativas.
5. **Revisar.** Outro agente, em um sandbox novo, procura o que os checks não veem. Ele só lê e busca:
   não tem terminal, e os pacotes não são instalados. Veja o [ADR 32](adr/0032-the-review-only-reads.md). Ele vê a
   mudança antes de ver o que o autor diz. A diferença que ele recebe tem no máximo 110.000 bytes, sem o conteúdo dos
   arquivos de lock e dos binários. Uma maior nunca é cortada: o revisor não é chamado, e a tarefa espera, com o código
   checado guardado, pra ser dividida. Um achado grave e provado volta pro autor uma vez por tarefa,
   e o que mudar é comparado, checado e revisado de novo, por um revisor que não sabe disso. Se ainda houver um, a tarefa
   espera a pessoa, antes de qualquer envio. Um de segurança espera na hora: o autor escreve os textos que ficam públicos.
   Se a correção não passar ou não tiver tempo, o código checado fica guardado. A revisão de uma tarefa
   não começa com menos de 6 minutos, contados antes de preparar o sandbox dela: a tarefa espera, como quando o tempo acaba
   durante a revisão. O revisor recebe quantos minutos tem quando o sandbox fica pronto. O resto aparece no terminal e no `gaia status`, e não para a tarefa. A revisão só vale pro conteúdo
   exato que ela viu: qualquer outro é revisado de novo antes do push. O
   que parou um conteúdo continua parando na tarefa toda, mesmo que o autor devolva o mesmo com outro texto.
   Uma revisão que funcionou e achou algo que barra a mudança termina como `findings`, e uma que quebrou, como `error`.
   Se a mudança passa e decide algo que era da pessoa, a tarefa pergunta antes de qualquer envio. Veja o
   [ADR 22](adr/0022-the-person-is-asked-once-about-what-was-theirs.md). Se a rodada do autor pro que a pessoa quer no lugar
   falha, ou devolve o mesmo conteúdo, um sim pra cada decisão recusada envia o código checado, sem agente. Veja o
   [ADR 47](adr/0047-a-yes-after-a-failed-round-sends-the-checked-code.md).
6. **Publicar.** O código calcula o risco e recusa segredos e atribuição a IA, no título, que também é a mensagem do
   commit, e no texto. Se houver arquivos protegidos, espera a pessoa, ou marca o pull request, se o projeto escolheu a
   pergunta [no merge](#arquivos-protegidos-no-merge). Depois faz o commit, o push e
   abre o pull request, com os hooks desligados.
   O que o agente decidiu sozinho fica no topo do texto, depois do resumo e da linha que fecha a issue e antes do risco,
   pra pessoa ler primeiro. Antes disso, na mesma seção, vêm as decisões da pessoa que só a revisão achou e que ninguém
   perguntou. Sem nenhuma das duas, essa seção não aparece. Num ajuste, tudo isso fica na seção dele. Veja o
   [ADR 48](adr/0048-decisions-for-the-person-come-first.md).
   O texto termina com o resto do que a revisão daquele conteúdo achou. Se uma parte é de segurança, nenhum dos dois
   lugares mostra nada da revisão, e o terminal avisa. Veja o
   [ADR 23](adr/0023-the-pull-request-shows-the-review-as-data.md).
   Os dois lugares mostram no máximo 20 itens somados, e o fim conta o resto.
   O GitHub aceita 65.536 caracteres no texto. Perto disso, a revisão nova
   mostra menos itens, e o que o pull request já tinha fica inteiro. Se o texto ainda não couber, a tarefa espera antes de
   enviar qualquer commit.
7. **CI.** Se o pull request tem conflito com a base, o CI não começa: em vez de esperar por ele, a tarefa espera a
   pessoa e diz quais arquivos conflitam, quando o Git daqui também os acha. O `gaia` não resolve o conflito. Uma falha pode voltar pro agente uma vez, e o que mudar passa pelos checks e pela revisão de novo. Se só um check visual falhar, vai pra pessoa: não cabe ao agente
   dizer se uma imagem deve mudar. A mensagem traz as imagens que mudaram e as novas. O agente
   não recebe o log desse check quando outra coisa falha junto, e nenhuma correção depois do CI pode mudar uma imagem, a não
   ser que a pessoa tenha respondido com `--images`. Pelo fim do nome, em maiúsculas ou minúsculas, contam como imagem:
   `.png`, `.apng`, `.jpg`, `.jpeg`, `.webp`, `.gif`, `.svg`, `.avif`, `.bmp`, `.ico`, `.tif`, `.tiff`, `.heic`, `.heif` e
   `.jxl`. Veja o [ADR 36](adr/0036-images-change-after-ci-only-when-asked.md) (em inglês). Um check
   visual pulado também espera a pessoa, e a mensagem também diz o nome dele quando outro falhou. Antes de chamar o agente por uma falha, também quando a correção foi interrompida
   e continua, na escrita ou na revisão dela, o `gaia` confere se o último commit da branch no GitHub é o que ele enviou.
   Se não é, a correção não poderia ser enviada: o CI é olhado de novo e, se não passou, a tarefa espera e a mensagem diz
   como pedir a correção por cima desses commits, com um ajuste. Se o CI passa com eles, nada muda. Se esses commits
   saem da branch e o CI continua falhando, uma correção que tinha passado nos checks continua da revisão dela. Uma que
   não passou nos checks nunca é enviada: cada `gaia run` só olha o CI de novo, sem o agente, e termina a tarefa se ele
   passou.
   Um pull request sem nenhum check não passa por esperar: a tarefa espera a pessoa, a não ser que `allow_no_ci_checks` no
   `gaia.toml` diga que o projeto não tem CI. Se o `gh pr checks` falha, ou a resposta dele não pode ser lida, a tarefa
   falha, e o próximo `gaia run` consulta de novo. Se só falta a aprovação dos
   [arquivos protegidos](#arquivos-protegidos-no-merge), a tarefa termina e avisa, sem o agente. Depois, a pessoa revisa e faz o merge. O próximo `gaia run`, dessa issue ou de outra, vê o merge e termina a tarefa, e a fila também.
   O dessa issue vê o merge antes de olhar a issue. Um merge durante a espera pelo CI termina a tarefa na hora, sem o agente.
8. **Mais trabalho na mesma issue.** Com o pull request mesclado ou fechado, o `gaia run` compara o título e o texto da
   issue, se ela está aberta, com os do registro. Se mudaram e a pessoa aprovou de novo, uma tarefa nova começa da base
   atual, em outro branch, e a anterior fica no registro como concluída. Sem a aprovação, ele pede. Com o mesmo texto,
   nada começa.

**O que o sandbox tem do Git.** Os arquivos do commit base e, pros checks que comparam com a última versão publicada, os
da última release de cada família de tags, como `v` ou `@me/pkg@`. O sandbox faz um repositório novo com eles: um commit
por release, com a tag, e um pra base. O resto do histórico, as mensagens, os remotos, os hooks, a configuração e as
credenciais ficam de fora. A diferença é feita em outro sandbox, só com os arquivos, então o que o agente fizer nesse
repositório não muda nada fora dele. As tags vêm do servidor pra `refs/gaia/tags` e não mexem nas suas.

**Trabalho interrompido.** Enquanto o agente escreve, a diferença é copiada pra este computador uma vez por minuto. Se o
limite de uso é atingido, o `gaia` morre ou algo como o Docker ou a rede falha, e também se acaba o tempo ou o disco, a próxima tentativa parte da última cópia. Ela é só um
ponto de partida: o resultado passa pelo contrato, pelos checks e pela revisão como sempre. Uma cópia com o token do
modelo não é guardada, e uma que não aplica mais é posta de lado. O que o agente entrega passa pela mesma busca antes de
chegar inteiro na pasta da execução. Os motivos estão no [ADR
24](adr/0024-what-an-attempt-was-writing-is-a-place-to-start-from.md).

**Parada.** O `gaia stop` (`src/stop.rs`) segura uma trava enquanto trabalha. Cada `gaia` em andamento olha pra ela, faz uma última
cópia se o agente estiver escrevendo, destrói os seus sandboxes e termina como `interrupted`; a tentativa não conta, mas o tempo sim. O que
está sendo enviado termina antes. Um que não termina em 1 minuto é forçado, e fica com a cópia que tinha. Nada novo começa enquanto isso, e depois de 2 minutos o `gaia stop` falha e diz o que continua em andamento.
O arquivo de cada vaga diz até onde o seu `gaia` chegou, pro que o registro não sabe: um começo, um ajuste ainda não registrado ou uma revisão.
Ele também diz quando a tarefa acabou e só falta a limpeza: esse `gaia` ainda é forçado a encerrar, mas a mensagem diz como a tarefa terminou.
Ele também tem as CPUs e a memória com que esse `gaia` começou: elas não mudam até ele terminar, e um segundo conta com elas.

**Ajuste.** Com `gaia correct --apply`, o que a pessoa pede vira uma tarefa nova na mesma branch, a partir do último
commit do pull request, e passa pelas etapas 2 a 7. O contrato e a diferença são só do ajuste, e os limites abaixo
contam do zero em cada um. Um que parece grande demais também pergunta, e dividir encerra só o ajuste: ele fica `done`, e o pull
request continua aberto e aceita outro. Publicar põe mais um commit e uma seção no texto do pull request, e para se a branch mudou
nesse meio-tempo. Nessa seção, as decisões do ajuste vêm depois do resumo e antes do risco dele.
Os contratos dos ajustes anteriores só vão junto se os commits deles estão na branch, também depois de um rebase.
O commit que está sendo enviado fica em `refs/gaia/sending/`, no seu clone, até se saber que chegou ou foi recusado:
depois de um push que só pareceu falhar, a mensagem diz que o trabalho pode estar lá. As regras do projeto vêm
do último commit que o pull request tem em comum com a base. Os motivos estão
no [ADR 17](adr/0017-an-adjustment-is-a-new-task-on-the-same-branch.md).

| Limite | Padrão | O que acontece ao chegar nele |
|---|---|---|
| Tempo do agente, dos checks e da revisão | 45 minutos | Os sandboxes são destruídos e a tarefa espera, com a última cópia do trabalho. Antes do pull request, cada `gaia run` da pessoa dá até 15 minutos a mais, ou até 10 só pra revisão se é ela que faltou. Uma revisão precisa de 6 minutos pra começar, também no tempo extra. Nada dá tempo sozinho. Veja o [ADR 19](adr/0019-a-review-may-go-over-the-limit-of-time.md) e o [ADR 25](adr/0025-without-time-or-disk-the-task-waits.md) |
| Tentativas | 3 | A tarefa para e mostra o que continuava errado |
| Contratos errados | 2, contados pelo registro, desde a última resposta a uma pergunta do contrato | A tarefa espera, e rodar de novo não chama o agente. `--restart`, ou a issue alterada e aprovada de novo, dá novas tentativas. Com um pull request aberto, é outro ajuste que dá |
| Linhas alteradas | 750, sem os arquivos de lock | A tarefa para |
| Linhas que o plano estima | 400, ou o que o `split_above` diz no `config.toml` | A tarefa espera antes de escrever qualquer código, e só a resposta `whole` a deixa seguir. Uma estimativa que falta, ou alta demais sem pelo menos duas partes, é um contrato errado |
| Disco | 5 GB por sandbox, ou o que `GAIA_DISK` diz, em MB, que é o que o agente lê, e 10 GB livres neste computador, ou 20 para começar uma segunda tarefa | Um sandbox acima do limite para a tarefa, menos o de uma cópia, em que só a cópia se perde. Com menos que isso livre neste computador, a tarefa espera, com a última cópia do trabalho, e não chama o agente antes de haver espaço. Sem resposta sobre um sandbox por 30 segundos, ela para, e rodar de novo continua da mesma etapa |
| CPUs e memória | 4 CPUs e 6 GB por sandbox, em projetos Rust e web, ou o que o `config.toml` diz | Um comando acima da memória é encerrado. Zero, um valor inválido ou mais CPUs ou memória do que o Docker tem é recusado antes de criar o sandbox, e a mensagem diz o que mudar: o `config.toml` no `gaia`, e as variáveis `GAIA_*` nos scripts de `sandbox/`. Uma segunda tarefa só começa se couber junto com a primeira, contada com a memória com que a primeira começou |
| Memória da diferença | 256 MB, ao lado do sandbox do agente | A tarefa falha com o motivo, e o próximo `gaia run` parte da última cópia. Se era uma cópia, só ela se perde |
| Tamanho da mudança | 20 MB | A tarefa para, antes de a mudança chegar neste computador |
| Diferença que o revisor recebe | 110.000 bytes, sem o conteúdo dos arquivos de lock e dos binários | A tarefa espera, com o código checado guardado, e diz pra dividir. Rodar de novo mede outra vez, sem o agente. O `gaia review` tem o mesmo máximo |
| O que o agente imprime | 100 MB | A tarefa para, menos na revisão |
| Correção depois do CI | 1 | A tarefa espera a pessoa |
| Correção depois da revisão | 1, e nenhuma pra segurança | A tarefa espera a pessoa, com o código checado guardado. Um corte por tempo, ou por algo em volta do agente, como uma troca de modelo, não gasta a rodada. Veja o [ADR 21](adr/0021-what-uses-up-the-round-of-the-author.md) |
| O que a pessoa responde sobre uma decisão | 1 | O mesmo, e o que havia antes só é enviado depois de um sim pra cada decisão recusada |
| Uso da assinatura ou da chave de API | - | A tarefa pausa e continua quando o limite é renovado, do que já estava escrito. Depois do `gaia stop`, a fila ainda espera o limite da assinatura. Veja o [ADR 43](adr/0043-at-the-usage-limit-the-task-pauses.md) |

Com um pull request já aberto, chegar a um limite faz a tarefa esperar em vez de parar: o que está no GitHub é da pessoa
pra continuar. Um limite atingido na revisão, como o disco do sandbox dela ou o que o agente imprime, também faz a tarefa esperar,
com o código checado guardado: o próximo `gaia run` repete só a revisão. Uma worktree em que a pessoa mexeu nunca é trocada nem apagada sem `--force`. Um arquivo que
o Git ignora também conta, mas não uma pasta ignorada inteira, como `target/`, ou pelo conteúdo, como `build/*`. No
segundo caso, o Git só pode guardar ali um `.gitkeep`: com qualquer outra coisa, os arquivos contam.

| Estado | Significado |
|---|---|
| `running` ou `interrupted` | Em andamento, ou parada pelo `gaia stop`, com uma última cópia feita na hora, ou o `gaia` morreu no meio, com uma cópia de até cerca de um minuto antes. `gaia run` continua, e a fila também, a não ser que o `gaia` tenha morrido duas vezes nela |
| `waiting` | Uma pergunta, também sobre o tamanho, uma permissão ou algo que só a pessoa resolve, como falta de tempo ou de disco, dois contratos errados, uma diferença grande demais pra revisar, um limite atingido na revisão ou um pull request fechado sem merge |
| `paused` | O limite de uso da assinatura ou da chave de API foi atingido |
| `failed` | Algo em volta do agente falhou, como a rede. `gaia run` tenta a etapa de novo. Na fila, uma falha do Docker, do GitHub ou do servidor do projeto, ou um agente que não alcançou a API, deixa a tarefa `interrupted` e para a fila. Se ela falhou porque as configurações na mudança dela citam a variável do token ou da chave de API, tentar de novo falha do mesmo jeito: com um pull request aberto, o `gaia correct --apply` a aceita |
| `stopped` | Chegou a um limite. `gaia run` recomeça |
| `done` ou `cancelled` | Pull request aberto com o CI passando, ou só sem a aprovação dos arquivos protegidos, ou sem checks em um projeto que permite isso, já mesclado, ou fechado sem merge e seguido de uma nova tarefa; ou desistência, ou encerrada pra ser dividida |

**Planejado:** a publicação depois do merge. Também vai dar pra usar mais de um
agente na mesma tarefa, mas só quando a pessoa pedir ou aceitar uma sugestão. O padrão continua sendo um.

### Arquivos protegidos no merge
Com `ask_protected = "merge"` no `gaia.toml`, os arquivos que o projeto lista em `protected` não param a tarefa antes do envio. Veja o
[ADR 49](adr/0049-protected-files-may-wait-at-the-merge.md) (em inglês), e o [runbook](runbook.pt-BR.md#arquivos-protegidos-no-merge) pra
saber como ligar.

- **A lista fixa de `src/guard.rs` continua esperando antes do envio,** e sem a opção tudo espera.
- **A marca** é um comentário que ninguém vê e a lista dos arquivos, no topo do texto do pull request. Um ajuste põe os arquivos dele na
  lista. Num pull request já aberto, a marca vai antes do commit.
- **O check** é o job `protected` do `rules.yml`, com `scripts/rules.sh protected`. Ele vem da branch base, só lê, e não roda nada do pull
  request. Num marcado, só passa na execução iniciada por pôr a etiqueta `protected-approved`. Qualquer outro evento, como um commit novo, uma
  edição ou outra etiqueta, roda o check de novo e ele falha, mesmo com a etiqueta ainda lá.
- **Ele não conta como CI pro `gaia`.** Se nenhum outro check aparece, o pull request é um sem checks, aprovado ou não. Se ele é o
  único que o GitHub exige, os outros também contam.
- **O `gaia` nunca põe a etiqueta e nunca faz merge.**

### O tipo de uma parada
Junto do texto, cada parada tem um tipo, na tarefa e na tentativa que ela encerrou, pra que dê pra contar. Ele não decide nada:
como uma tarefa continua ainda vem do estado dela e do resultado das tentativas. Veja o [ADR
38](adr/0038-each-stop-says-its-kind.md).

| Tipo | O que parou |
|---|---|
| `time` | O limite de tempo |
| `disk` | O disco de um sandbox ou deste computador |
| `limit` | Outro limite: linhas alteradas, tamanho da mudança, o que o agente imprime, diferença que o revisor recebe |
| `usage` | O limite de uso da assinatura ou da chave de API |
| `gate` | O contrato, os checks do projeto ou uma regra do `gaia` não passaram, também quando as tentativas acabaram |
| `ci` | O CI não passou, não terminou ou não começou. Um conflito é `other` |
| `finding` | O que a revisão achou |
| `question` | Uma pergunta ou permissão sem resposta, ou com uma que não deixa a mudança seguir |
| `refusal` | O modelo recusou, ou o token dele estava na mudança |
| `interrupted` | `gaia stop`, ou o `gaia` morreu |
| `error` | O agente, ou algo em volta dele, falhou |
| `other` | O resto, como commits de outra pessoa, um pull request fechado ou uma tarefa cancelada |

Uma tentativa que não passou tem um tipo mesmo que a tarefa tenha continuado depois. Uma parada entre duas tentativas, como no CI,
só fica na tarefa. A tarefa guarda só o tipo da última parada, e o perde quando continua, então o tipo de uma parada anterior
entre duas tentativas não é mais conhecido. O que uma versão anterior registrou não tem tipo.

## O que uma etapa cortada usou
O Claude Code dá os seus números no último evento. Um agente cortado nunca chega lá, então o `src/agent.rs` guarda o que se sabe no
caminho, e o registro recebe isso a cada resposta do modelo e pelo menos uma vez por segundo:

- **Tempo:** medido pelo `gaia`, desde o começo do agente. Se o `gaia` morre, faltam os últimos segundos.
- **Turnos e tokens lidos:** somados das respostas. Uma vem em vários eventos, e conta uma vez.
- **Tokens escritos e custo:** `unknown`. Os eventos podem ter menos que o total dos primeiros, e nada do segundo.
- **O que não foi informado é `unknown`, nunca zero,** e um total em que falta algo avisa.

Os números finais, quando chegam, tomam o lugar de todos esses. Numa revisão, que usa o agente duas vezes, a etapa é a soma das
duas, menos o custo se elas foram pagas de formas diferentes: ele fica `unknown`. O que a fila usa pra decidir, como a leitura do limite de uso, continua só sendo registrado quando o agente termina.

## O que foi entregue
O registro diz quais tarefas receberam merge e o que as revisões delas acharam, pra que os dois possam ser contados entre
tarefas. O `gaia report` mostra o merge de cada pull request. Nenhum comando conta os achados ainda.

- **O merge** fica nas colunas `merge_commit` e `merged_at` da tarefa, em UTC. Só uma resposta do GitHub que diz `MERGED`
  escreve nelas. Um ajuste tem o mesmo pull request da tarefa anterior, então as duas recebem o mesmo merge: conte pull
  requests, não tarefas.
- **Quando ele é visto:** cada `gaia run` pergunta ao GitHub sobre todo pull request registrado sem merge conhecido, um de cada
  vez. A fila também faz isso quando começa e, enquanto trabalha ou espera, no máximo uma vez a cada 10 minutos. O `gaia cancel`
  pergunta sobre o dele. Se o `gaia` morreu depois de abrir o pull request e antes de salvar o endereço, eles o procuram pela
  branch. Ele só conta se recebeu merge e se o último commit dele é o que o `gaia` enviou. O que não pode ser lido é avisado, e não atrapalha. O `gaia status` nunca pergunta.
- **O que ele muda:** a tarefa termina como `done`. Uma que já estava `cancelled` ou `stopped` continua assim, e só guarda o
  merge. Uma em que outro `gaia` está trabalhando fica pra ele.
- **Um pull request fechado sem merge** faz uma tarefa `done` esperar, cada vez que ele é fechado, mesmo sem a worktree. Se
  ele recebe merge depois disso, a tarefa termina como `done`.
- **O que uma revisão achou** fica na tabela `findings`, uma linha por achado: número, arquivo, linha, gravidade, prova, a marca
  de segurança e o que foi feito com ele. A tarefa e a execução vêm da etapa. A coluna `findings` da etapa diz quantos são,
  também quando não há nenhum. O texto de um achado só está no `review.json`.
- **O que foi feito com ele** é a última coisa: voltou pro autor (`sent back`), parou a tarefa (`stopped`) ou só foi relatado
  (`reported`), como um que o revisor retirou. Um que voltou, cuja correção não passa e que então para a tarefa, é `stopped`.
- **O que não se sabe** continua assim. Uma tarefa de uma versão anterior tem `merge_watched` igual a 0, e o `gaia status` mostra
  o merge dela como `unknown` até o GitHub confirmar um. Uma revisão sem valor na coluna `findings` também não é conhecida.
- **O número do formato** não mudou: uma versão anterior abre o registro depois de uma volta, e ignora tudo isso. O `gaia
  review`, que não tem tarefa, não escreve nada disso.

## Como os checks e o CI são registrados
- **Um check** tem comando, resultado, início, duração e código de saída. Se não passou, os nomes dos testes que falharam são lidos da saída
  dele. Só o código de saída decide o resultado: a leitura dos nomes vem depois, e não consegue mudá-lo.
- **Um check cujo sandbox terminou antes** é registrado como cortado, com início e duração, e sem código de saída nem nomes: não tem
  resultado.
- **A saída é do projeto, então não é confiável.** Os nomes só valem se batem com o número que o executor de testes informa, num relatório
  com começo e fim. Uma saída de 1 MB ou mais pode ter perdido o começo. Em qualquer outro caso, os nomes são `unknown`.
- **Uma espera pelo CI** é registrada quando começa e recebe a duração quando termina, seja qual for o resultado. Uma que foi cortada fica
  sem duração, que é `unknown`.
- **Ficam em tabelas próprias,** `check_details` e `ci_waits`. Uma versão anterior escreve na tabela `checks` sem os nomes das colunas, então
  essa não pode ganhar outra. O número do formato não mudou: uma versão anterior ainda lê e grava no registro, e ignora as tabelas
  novas.
- **Fica aqui.** Só o `gaia status <issue>` mostra.

## Como as esperas pela pessoa são registradas
- **O que é uma espera:** uma tarefa que fica `waiting`, `failed` ou `stopped`, ou uma pergunta no terminal, que não para a tarefa. O `gaia stop`,
  uma queda, o limite de uso, o CI rodando e a fila não são esperas pela pessoa. O CI que não passou é.
- **O que é guardado:** o motivo, que é o [tipo da parada](#o-tipo-de-uma-parada) com os tipos das perguntas dela, como em
  `question (protected)`, o início e o fim.
- **Quando ela termina:** com a última resposta que faltava, com a próxima execução que avançou, ou quando a tarefa é cancelada, recomeçada, ajustada
  ou vista com merge. Uma execução avança quando uma tentativa ou uma espera pelo CI começa. Uma que para antes disso, pelo mesmo motivo, deixa
  a mesma espera em andamento. Um não sobre segurança continua esperando, porque a tarefa não segue sem um sim.
- **É gravada junto com o estado,** em `save`, `answer` e `save_merge` do `src/record.rs`, então uma queda nunca deixa um sem o
  outro. Ela não decide nada.
- **Fica numa tabela própria,** `person_waits`, e em duas colunas da tarefa. O número do formato não mudou: uma versão anterior
  ainda abre o registro, e ignora tudo isso.
- **O que não se sabe** continua assim. `waits_seen` diz como esta versão deixou a tarefa. Se uma versão anterior mexeu nela depois disso, ou a
  começou, as esperas dela são `unknown` até esta versão continuar a tarefa, e uma que estava em andamento fica com o fim `unknown`. Assim,
  nenhuma que terminou parece em andamento.
- **Fica aqui.** Só o `gaia report` e o `gaia status <issue>` mostram.

## O que uma etapa usa deste computador
Enquanto uma etapa trabalha, a operação `measure` pergunta ao Docker, pelo socket dele neste computador, o que cada sandbox daquela
execução e o proxy dele usam, uma vez por segundo e também logo antes e depois de cada check. Nada roda dentro de um sandbox pra isso, então
nada conta nos limites dele. O disco de um sandbox é o número que a conferência do limite já obtém.

- **CPU** é tempo: 4 CPUs em uso por um segundo são 4 segundos. **Memória** é a maior leitura, sem os arquivos que o Linux só
  mantém nela enquanto ninguém precisa do espaço. A da etapa inteira é o máximo que os sandboxes dela tiveram ao mesmo tempo.
- **Um check** tem o sandbox só pra ele, então a CPU e a memória medidas enquanto roda são dele. O disco não: é o
  da pasta de trabalho inteira do sandbox, com o que já estava lá antes do check.
- **Um comando do agente** recebe o pico do sandbox inteiro, só se levou 10 segundos ou mais e nenhum outro comando do agente rodou ao mesmo tempo.
  O resto é `not measured`: não há ligação confiável. De um que roda em segundo plano se sabe o começo e não o fim, então ele conta até o
  agente terminar: nunca é um curto, e os seguintes não rodaram sozinhos. O que uma linha deixa rodando com `&` não é visto, e só conta
  no pico dos seguintes.
- **Ela nunca decide nada.** As leituras vêm de um processo e de uma thread que ninguém espera. Quando uma é pedida num
  certo momento, a espera é de até 1 segundo, e não se repete até o Docker responder. O que não foi lido é `unknown`. Depois de 5
  segundos sem leitura, ou com um sandbox que nunca foi lido, os números dizem `at least`. A CPU dos sandboxes da diferença e das cópias,
  e o total que as inclui, também: a própria camada os destrói, sem uma última leitura.
- **Fica guardado** a cada 5 segundos e no fim, como JSON na coluna `measures` da etapa, então uma queda perde pouco. O número do formato do registro não
  mudou: uma versão anterior ignora a coluna. O `gaia review`, que não tem tarefa, escreve `measures.json` junto aos registros dele.
- **Fica aqui.** Só o `gaia status` mostra. Não está no que um agente recebe, num commit nem no que vai pro GitHub.

## Que sites foram tentados
Tudo o que sai de um sandbox passa pelo proxy dele, e o log do proxy se perde com ele. Logo antes de remover o proxy, o `sandbox/lib.sh`
acrescenta ao `sites.log`, na pasta da execução, uma linha pra cada site: sandbox, `allowed` ou `refused`, quantas vezes, e o nome com a porta.

- **Como quer que a etapa termine:** também por um limite, pelo `gaia stop` ou se o `gaia` morre, porque faz parte de destruir o sandbox.
- **Não atrasa nenhum limite.** O sandbox sai primeiro, e só então o log do proxy dele é lido, por até 5 segundos. Sem ele, uma linha avisa.
- **Só o nome.** Um endereço inteiro pode ter qualquer coisa. Os pacotes do gateway e o teste que a camada faz não aparecem.
- **Quem escolhe os nomes é o agente,** então pode haver uma chave num deles. Sai o que tem 8 caracteres seguidos do token ou da chave de API
  da execução, também em minúsculas ou separado por pontos, e qualquer parte de 20 caracteres ou mais. Depois vem a
  [busca de todos os logs](#o-que-fica-fora-dos-logs). Uma chave escrita de outro jeito, em pedaços curtos, não é reconhecida.
- **No máximo 1.000 sites** por sandbox. A última linha diz quantos mais houve.
- **Fica aqui,** e é um log: comprimido e apagado como os outros.

## Por quanto tempo os logs ficam
Um log é o que um agente, um check ou uma instalação imprimiu: `events.jsonl`, `*.log`, `agent-errors.txt` e `measure-errors.txt`, na
pasta de uma execução. O `sites.log` é um deles. Veja o [ADR 39](adr/0039-how-long-logs-are-kept.md).

- **Comprimidos:** no fim de cada `gaia run`, os de todas as execuções de todos os projetos, menos as 20 mais recentes, com o `gzip` do
  sistema. O original só sai depois que o comprimido foi descomprimido e comparado com ele. Se isso falha, o original fica, uma linha
  diz por quê, e a tarefa não é afetada.
- **Lidos:** o `src/keep.rs` entrega um log ao `gaia status` nas duas formas.
- **Apagados:** só pelo `gaia clean --yes`, mais de 3 anos depois do fim da execução, se a tarefa dela está concluída ou cancelada, e
  também qualquer ajuste que a continue. O `gaia clean` sozinho só lista.
- **Em andamento:** os dois precisam da trava da tarefa, então pulam aquilo em que outro `gaia` está trabalhando.
- **Nunca tocados:** o registro, as mudanças e as revisões. As tarefas ainda os leem.

## O que fica fora dos logs
Antes de um log ser gravado, o `rules.sh redact` troca cada chave de formato conhecido por um marcador, como `[removed: AWS key]`. Os
formatos são os que o `rules.sh secrets` recusa num pull request. Veja o [ADR 46](adr/0046-keys-stay-out-of-the-logs.md).

- **Nunca no disco:** o texto vai da memória pra busca, e só a busca grava no log.
- **Os eventos continuam JSON válido.** Cada texto deles passa pela busca em separado, e uma linha sem chave não muda.
- **Uma chave privada sai inteira,** com todas as linhas, também quando cada linha é um texto da mesma lista num evento. A lista
  fica com um só marcador no lugar de todas elas. Ali, uma chave sem a última linha também sai inteira com algo antes de cada linha:
  um espaço, um sinal, um número de linha ou alguns deles, como em `12: `, `3 | ` ou `> `.
- **Se a busca falha,** o log recebe uma linha que diz isso no lugar do resto, e a tarefa continua. Quando faltam eventos, o
  `gaia status` mostra as ferramentas e o contexto como `unknown`.
- **Fora disso:** o registro, os pedidos, as mudanças e as revisões, o `installs.log`, o que os scripts de `sandbox/` gravam, menos o `sites.log`, e os
  logs anteriores a isso. Ali uma chave ainda pode aparecer.

## Cópias do registro
Quando uma etapa começa, e a cada volta de uma fila que espera, o `gaia` copia o registro pra `backups/`, ao lado dele, se a última
cópia tem 24 horas ou mais. Sem o `gaia` em uso não há cópia. O [runbook](runbook.pt-BR.md#voltar-pra-uma-cópia-do-registro) diz como voltar pra uma.
A decisão está no [ADR 42](adr/0042-a-daily-copy-of-the-record.md).

- **Ela é inteira, mesmo com outra tarefa gravando.** O SQLite escreve, com `VACUUM INTO`, o que o registro tinha num instante, por
  uma conexão que só lê. Ninguém espera por ela pra gravar.
- **Só vale quando está boa.** Ela é feita como `gaia-unfinished.db`, conferida, e só então ganha o nome, com a data em UTC.
- **Ficam as 7 mais recentes.** As mais antigas só são apagadas depois de uma cópia boa, e só arquivos com o nome exato que o `gaia` dá.
- **Uma por vez.** Uma trava em `backups/` faz dois `gaia` em andamento fazerem uma cópia só: o segundo não espera.
- **Uma falha é só um aviso.** A tarefa continua, e a próxima etapa tenta de novo.

## Segurança
As camadas de proteção, e o que elas não cobrem, estão na [documentação do sandbox](../sandbox/README.pt-BR.md).

- **O agente não é confiável.** O que sai do sandbox dele é dado: nunca é executado no computador.
  As linhas sobre o que ele faz perdem os caracteres de controle, de escape, invisíveis e os que mudam a direção do
  texto. De um comando só aparece a primeira linha, e de uma ferramenta que o `gaia` não conhece, só o nome.
- **Configurações e hooks do projeto ficam fora de todo sandbox.** `.claude/settings*.json` e `.claude/hooks/`, em qualquer
  pasta, não entram na cópia do projeto nem na das últimas versões publicadas. A mudança é comparada com essa mesma cópia,
  então eles nunca parecem apagados. Os que uma mudança adiciona são conservados, mostrados ao revisor e só enviados com
  permissão. A revisão dela não carrega as configurações que estão entre eles: elas ficam na diferença, e o `src/review.rs` as
  tira daquele sandbox. O agente que escreve ainda as carrega, com os hooks, comandos e variáveis delas anulados. Uma
  mudança que escreve por cima de um que o projeto já tem faz a tarefa esperar: o agente não o viu. Veja o [ADR 34](adr/0034-settings-and-hooks-stay-out-of-the-sandbox.md).
- **A mudança também não é confiável.** Ela é aplicada pelo Git com os hooks desligados, e os checks do projeto nunca
  rodam no computador. Os atributos do Git também são ignorados: eles poderiam rodar um filtro da configuração da pessoa
  ou esconder um arquivo da comparação. As regras do projeto são lidas da branch base, não da mudança.
- **O pull request não é confiável.** O workflow que confere os commits vem da `main`, não do pull request.
  O que procura a aprovação dos arquivos protegidos está no mesmo arquivo, e não pode escrever.
- **A `main` é protegida:** só pull requests com squash, atualizados com a `main`, com os checks obrigatórios passando e
  sem exceção pra administradores.
- **Segredos** ficam no Keychain do macOS ou num arquivo fora do repositório. Uma chave de API só é usada
  a partir do item do Keychain que a pessoa indica naquela execução. Veja o [ADR 27](adr/0027-api-key-only-when-asked.md).
  A camada escreve qual tipo entregou, nunca o segredo, onde o agente não alcança. O registro guarda isso em cada etapa. Veja
  o [ADR 28](adr/0028-each-step-says-what-paid-for-it.md).
- **A pasta de estado é só do dono.** O registro, os logs, as worktrees e tudo o mais em `~/.local/state/gaia` são criados
  sem acesso pros outros usuários deste computador. Todo comando que usa a pasta, inclusive o `gaia status`, primeiro tira
  esse acesso do que uma versão anterior deixou. Só as permissões mudam: o conteúdo fica, os programas continuam
  executáveis e os links não são seguidos. O que não dá pra corrigir é avisado pelo nome, e o comando continua.
  Os arquivos que o Git cria numa worktree são corrigidos logo depois, e até lá a pasta acima deles já barra os outros.
  Veja o [ADR 41](adr/0041-the-state-folder-is-only-for-its-owner.md).
- **As imagens abrem as próprias configurações.** Os arquivos de que elas são feitas também ficam fechados, e o proxy e o
  agente rodam como outros usuários. Então cada `Dockerfile` deixa a cópia legível dentro da imagem. Nada mais muda no
  isolamento.

## Riscos aceitos

| Risco | Por que é aceito |
|---|---|
| O agente consegue ler o token ou a chave de API do modelo | O Claude Code precisa dele. Ele só entra durante a tarefa, e a rede é restrita. Na dúvida, revogue |
| Os contêineres dividem o kernel com o computador do Docker | Uma máquina virtual por sandbox isolaria mais. Veja o [ADR 1](adr/0001-docker-behind-a-replaceable-layer.md) |
| O proxy filtra por nome, e o domínio do modelo fica em servidores compartilhados | Risco baixo: nos testes, só outro site do mesmo provedor foi alcançado |
| Uma recusa do modelo termina a execução | O Claude Code trocaria de modelo sozinho. Isso está desligado, então o modelo do registro é o que respondeu |
| O limite de disco é uma conferência a cada segundo, não uma parede | Serve pra acidentes. Um arquivo escondido de propósito pode encher o disco por um tempo, e um sandbox sem resposta também, por até 30 segundos. O espaço livre deste computador é conferido à parte, o tempo todo. O Docker precisa de mais privilégios pra dar tamanho fixo a um volume |
| Sem um token do GitHub, o `gaia` usa o login da pessoa | Ele avisa toda vez. O [runbook](runbook.pt-BR.md#o-token-do-github) explica como restringir |
| Uma mudança perigosa num arquivo comum sai como risco médio | Caminhos não explicam a intenção. Uma pessoa lê todo pull request |
| Com `ask_protected = "merge"`, o código fica no GitHub e roda no CI antes de a pessoa olhar | Só num projeto que escolhe isso, e nunca pra lista fixa. O CI pode dar os segredos dele a um script que a mudança altera. Veja o [ADR 49](adr/0049-protected-files-may-wait-at-the-merge.md) |
| Quem pode pôr etiquetas pode aprovar arquivos protegidos, e quem pode editar o texto do pull request pode tirar a marca | Essas pessoas já têm acesso ao repositório. O agente não tem nenhum, e o `gaia` não faz nem um nem outro |
| Um arquivo da pessoa dentro de uma pasta que o Git ignora inteira, como `target/`, ou pelo conteúdo, como `build/*`, se perde com a worktree | Compilações enchem essas pastas, e perguntar por cada uma pararia toda tarefa. Um arquivo ignorado solto faz a tarefa esperar |
| Um defeito que só existe no macOS pode chegar à `main` | Por enquanto, o CI não testa no macOS; instalar uma versão nele testa. Veja o [ADR 40](adr/0040-ci-tests-only-on-linux.md) |
| Depois de instalado, o CodeRabbit ainda pode escrever num pull request ou enviar um commit pra branch dele quando uma pessoa digita um comando | Nenhuma opção conhecida desliga esses comandos. O que ele faz sozinho está desligado, ele não é um check obrigatório, e uma pessoa lê todo pull request. Veja o [ADR 35](adr/0035-coderabbit-only-comments.md) |
| As cópias do registro ficam no mesmo disco que ele | Elas servem pra um registro estragado ou apagado. Perder o disco perde o histórico; o código está no GitHub |

**Sem prova:** projetos Rust grandes nos 6 GB de memória padrão, ou com uma diferença que precise de mais que os 256 MB do
sandbox dela, e as imagens em Intel ou AMD.
