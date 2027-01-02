# Runbook

[English](runbook.md) · **Português (Brasil)**

Rode tudo na pasta do repositório. Os comandos foram rodados no macOS antes de entrar aqui; o que não deu pra provar está
marcado como **não testado**.

## Instalar uma versão
Precisa do `rustup` e de uma pasta sem mudanças fora de commit.

```bash
scripts/version.sh install
scripts/version.sh list      # a ativa tem um asterisco
gaia --version               # precisa de ~/.local/bin no PATH
```

Se os testes falharem ou o binário não abrir, nada muda e a versão atual continua em uso.

### Comparar o tempo das instalações
Cada `scripts/version.sh install` acrescenta uma linha a `~/.local/state/gaia/installs.log`, ou ao `installs.log` da pasta
de `GAIA_STATE`, se você a definir. É texto simples, e abre sem o `gaia`:

```
2026-12-30T18:02:11-0300 a1b2c3d4e5 tests=95 build=48 total=144 ok
2026-12-31T09:40:37-0300 b2c3d4e5f6 tests=102 build=- total=103 failed
```

- **Na ordem:** quando terminou, o commit, o tempo dos testes, da compilação de release e de tudo, em segundos, e `ok` ou
  `failed` (falhou).
- **`-`** é uma etapa que não rodou, nunca zero. O tempo de uma etapa que falhou vai até a falha.
- **Uma recusa antes dos testes,** como mudanças fora de commit, também é uma instalação que falhou.
- **Compare com cuidado:** o `cargo` reaproveita o que já compilou, e isso encurta os tempos. Instalar de novo o mesmo
  commit diz pouco sobre quanto aquela versão demora.
- **"could not add this installation to":** só a linha se perdeu. A instalação termina como terminaria sem o registro.

## Voltar pra versão anterior
```bash
scripts/version.sh rollback
```

Funciona mesmo que a versão nova não abra. A versão ruim continua guardada, pra investigação. Rodar de novo volta mais uma
versão.

Antes de voltar, termine ou cancele todas as tarefas que o `gaia status` não mostra como `done` ou `cancelled`. Uma versão
antiga não conhece todas as etapas, respostas e resultados de uma mais nova, e poderia enviar o que você não aceitou. Os tipos das
paradas continuam no registro e não aparecem.

As esperas por você também ficam no registro, e a versão antiga as ignora. Numa tarefa em que ela mexer, elas ficam `unknown` quando você
voltar pra mais nova.

Os merges e os achados das revisões ficam no registro, e a versão antiga os ignora. Uma tarefa que ela começar fica com o
merge `unknown` quando você voltar pra mais nova, até o GitHub confirmar.

Uma versão anterior aos [marcadores nos logs](#uma-tarefa-parou) volta a gravar chaves nos logs novos. O que já foi trocado não volta.

Tire as opções que a versão antiga não conhece, porque ela recusa o arquivo inteiro:

- **No seu [`config.toml`](configuration.pt-BR.md):** `cpus`, `memory`, `projects` e `split_above`.
- **No `gaia.toml` de cada projeto:** `allow_no_ci_checks` e `ask_protected`. O arquivo é lido da branch base, então a mudança tem de estar nela.

Uma versão anterior aos [logs comprimidos](#logs-antigos) não os lê, e o `gaia status <issue>` mostra as ferramentas e o contexto deles
como `unknown`. Nada se perde. Pra ter os logs de volta como eram:

```bash
find ~/.local/state/gaia/runs -name '*.gz' -exec gunzip {} +
```


Uma versão anterior à pasta de estado só do dono precisa voltar a ler os arquivos das imagens dela. Senão, o proxy dela não
inicia, e a tarefa falha com `network or proxy did not start` ou `proxy did not refuse a site outside the list`. Depois de
voltar, rode isto (**não testado** com Docker):

```bash
chmod -R go+rX ~/.local/state/gaia/layer
chmod -R go+rX ~/.local/state/gaia/reviews/layer   # só existe se você usou o `gaia review`
```

Os outros usuários continuam sem alcançá-los, porque a pasta acima segue fechada. O próximo comando de uma versão mais nova
os fecha de novo.

Uma versão anterior ao [`sites.log`](#ver-que-sites-o-agente-tentou) não escreve mais nenhum, e mantém os que já existem.

As cópias do registro em `backups/` ficam depois da volta. Uma versão anterior a elas não faz novas nem apaga nenhuma.

## Está trabalhando ou travou?
Enquanto o agente trabalha, o terminal mostra uma linha pra cada coisa que ele faz, no `gaia run`, no
`gaia correct --apply` e no `gaia review`:

```
1 min 12 s  Read src/main.rs
1 min 30 s  Bash cargo test --locked
```

Um check, o preparo do sandbox e as esperas pelo CI e pelo limite de uso têm uma linha a cada 30 segundos, também num arquivo
que recebe a saída:

```
30 s  Preparing the sandbox
run  cargo test --locked
30 s  Running cargo test --locked
ok   cargo test --locked (48 s)
1 min 0 s  Waiting for CI: 2 passed, 0 failed, 1 pending
30 s  Waiting for the usage limit to reset, 11 min 30 s left
```

- **O tempo** do que o agente faz conta do começo da etapa, e recomeça na próxima. Nas outras linhas, conta do começo
  daquele check, preparo ou espera.
- **Nenhuma linha nova por alguns minutos:** o agente pode estar pensando ou esperando um comando demorado, que é a última
  linha. O limite de tempo encerra se ele não continuar. Pra encerrar antes disso, use `gaia stop`.
- **Ninguém lê a saída,** como com Ctrl+S ou um programa que parou de ler: o trabalho continua, e as linhas esperam quem lê.
  No fim, o `gaia` desiste delas depois de 5 segundos em que a saída não recebe nada. Comandos que só respondem, como o
  `gaia status`, continuam esperando.
- **A espera por outro `gaia`** não tem uma linha a cada 30 segundos. O `gaia` avisa uma vez, como em "waiting for another gaia that
  is using the same clone", que dura até 5 minutos. O `gaia queue` também só diz uma vez por que espera, e o `gaia stop` não diz
  nada enquanto espera os outros, por até cerca de 2 minutos.
- **A linha do CI** conta os checks que o `gaia` espera, como estavam na última vez que ele olhou o GitHub. Um cancelado
  conta como falha, e os pulados aparecem à parte, se houver.
- **Um check cujo tempo não para de crescer** pode ter travado. O limite de tempo encerra, e o `gaia stop` também.
- **Uma linha que termina em `…` foi cortada** pra caber em 80 colunas. Uma janela menor quebra a linha em duas. O evento
  inteiro está no `events.jsonl`, nos [registros da tentativa](#uma-tarefa-parou) ou, num `gaia review`, em
  `~/.local/state/gaia/reviews/runs/<run>`.

## Uma tarefa parou
```bash
gaia status <issue>      # por que parou, o que foi perguntado e a execução de cada tentativa
gaia run <issue>         # continua, com mais tempo se ele tinha acabado; recomeça se tinha chegado a um limite que a encerra
```

Os registros de cada tentativa estão em `~/.local/state/gaia/runs/<run>`: `events.jsonl` tem o que o agente fez,
`change.diff` o que ele escreveu, `check-*.log` os checks, `review.json` o que o revisor achou, `sites.log` [os sites tentados](#ver-que-sites-o-agente-tentou), e `measure-errors.txt` por que algo não pôde ser medido.
O nome de um [log antigo](#logs-antigos) termina em `.gz`.

- **`[removed: ...]` num log:** havia ali uma chave de formato conhecido, e o marcador diz o tipo dela. Ela nunca foi gravada no log
  e não volta. Se a chave é de verdade, revogue: quem a imprimiu conseguia ler. Ela ainda pode estar
  [no que não é log](architecture.pt-BR.md#o-que-fica-fora-dos-logs).
- **"the search for keys failed, so the rest was not written here":** essa parte do log se perdeu, e a tarefa não foi afetada. O
  `gaia status <issue>` mostra as ferramentas e o contexto dessa tentativa como `unknown`. A busca precisa do `bash` e do `perl`:
  veja se `echo test | scripts/rules.sh redact`, neste repositório, imprime `test`.

O `gaia status` mostra o tipo de cada parada, como `time`, `gate` ou `finding`: depois do estado na lista, e como `Kind` nos
detalhes, pra tarefa e pra cada tentativa que não passou. A [tabela](architecture.pt-BR.md#o-tipo-de-uma-parada) diz o que cada
um significa. O que foi registrado antes dos tipos não tem nenhum.

- **`findings` ou `failed`:** uma revisão que funcionou e achou algo que barra a mudança termina como `findings`. Uma tentativa que
  não bateu com o contrato ou não passou nos checks termina como `failed`. No registro de uma versão anterior, as duas são `failed`.
- **`interrupted`:** você parou com `gaia stop`, ou o `gaia` morreu no meio. `gaia run <issue>` limpa o que sobrou e
  continua. Se o agente estava escrevendo, ele parte da última cópia: o `gaia stop` faz uma na hora, e depois de uma
  queda, ou de um fim forçado, ela é de até cerca de um minuto antes.
- **"Not included" ou "Not all the tokens are included", depois do total:** alguma etapa não informou o custo ou todos os tokens, como uma
  que foi cortada ou uma revisão com as duas respostas pagas de formas diferentes, então a tarefa gastou mais do que o total mostra. O `gaia status <issue>` diz qual: o que falta é `unknown`. O
  Console tem o custo inteiro de uma chave de API.
- **"does not apply, so this attempt starts without it":** a cópia de uma tentativa interrompida não pôde ser usada, e o
  trabalho recomeça. A cópia fica na pasta que a mensagem mostra, e você não precisa fazer nada.
- **Você fez o merge do pull request com a tarefa esperando:** o próximo `gaia run`, de qualquer issue, ou a fila vê o merge
  e termina a tarefa como concluída, mesmo com a issue fechada ou com commits de outra pessoa. Se você fechou sem merge, o
  `gaia run <issue>` explica como cancelar ou recomeçar. Isso também vale se o `gaia` morreu logo depois de abrir o pull
  request, a não ser que alguém tenha enviado outro commit pra ele antes do merge.
- **Uma tarefa concluída volta a ficar `waiting`:** o pull request dela foi fechado sem merge. Se você o reabrir, o
  `gaia run <issue>` continua. Se fizer o merge, a tarefa termina como concluída.
- **"the text of the pull request would have ... characters":** o GitHub aceita 65.536, então nem o texto nem nenhum commit
  novo foi enviado. Em um ajuste, encurte o texto do pull request no GitHub e rode `gaia run <issue>`: ele continua sem
  chamar o agente. Nos outros casos, faça o que a mensagem diz.
- **Você cancela uma tarefa cujo pull request recebeu merge:** o `gaia cancel <issue>` registra a tarefa como concluída, e
  avisa. Com "could not check if ... was merged", o GitHub não respondeu e a tarefa foi cancelada: se houve um merge, o
  próximo `gaia run` o registra, mas a tarefa continua cancelada. Com "the pull request of the branch ...", o endereço dele
  não foi salvo, e o próximo `gaia run` não o procura.
- **`Merge:` no `gaia status <issue>`** tem o commit e a data, em UTC, como na última vez que o `gaia` perguntou ao GitHub: o
  status funciona sem internet e não pergunta. Sem a linha, nenhum merge foi visto. `unknown` é só pra uma tarefa de uma
  versão anterior, até o GitHub confirmar um merge.
- **"What was done with each finding"** diz quais achados voltaram pro autor, pararam a tarefa ou só foram relatados. Fica
  `unknown` em uma revisão de uma versão anterior.
- **"could not see if ... pull request(s) were merged":** o GitHub não respondeu sobre eles, ou o seu token não os alcança. O
  resto continua, e o próximo `gaia run` pergunta de novo.
- **Você quer mais trabalho em uma issue com o pull request já mesclado ou fechado:** reabra a issue se ela está fechada,
  mude o texto, depois tire e ponha de novo o rótulo `ready`. O `gaia run <issue>` começa uma tarefa nova da base atual e
  abre outro pull request. A tarefa anterior fica como concluída. Se o texto é o mesmo, nada começa.
- **"changed while the adjustment was being made":** alguém enviou um commit pro pull request, e nada do ajuste foi
  enviado. Peça de novo com `gaia correct ... --apply`; ele parte do commit novo. Se ela também diz que a branch **foi
  reescrita** ("was rewritten"), olhe a branch antes: o que estava lá pode ter sumido.
- **"changed after a push that seemed to fail":** a conexão falhou durante o envio do ajuste, e depois a branch mudou. O
  ajuste pode estar lá, por exemplo depois de um rebase, ou não. Olhe a branch e peça de novo só o que falta. O próximo
  ajuste só recebe o contrato deste se o commit dele estiver lá.
- **"has commits that gaia did not make", depois de o CI não passar:** alguém enviou um commit pra branch, por exemplo um
  merge pra resolver um conflito ou o botão "Update branch" do GitHub. O agente não foi chamado, e esses commits ficam. Peça
  a correção por cima deles com `gaia correct <issue> "<o quê>" --why "<motivo>" --apply`. Se você mesmo corrigir e o CI
  passar, o `gaia run <issue>` termina a tarefa. Se esses commits saírem da branch, o `gaia run <issue>` continua uma
  correção que estava pronta. Se a mensagem diz que a branch **foi reescrita** ("was rewritten"), olhe a branch antes: o
  que o `gaia` enviou pode ter sumido.
- **"CI did not pass" e "attempt(s) were not enough":** a correção não passou nos checks, então não foi enviada. Se o CI
  falhou por acaso, rode o CI de novo no GitHub: quando passar, o `gaia run <issue>` termina a tarefa. Até lá, ele só
  olha o CI e não chama o agente. Pra pedir outra correção, use `gaia correct ... --apply`.
- **"has commits that gaia did not make", na publicação:** alguém enviou um commit pra branch antes de o `gaia`
  terminar, por exemplo enquanto o agente corrigia uma falha no CI. O agente pode já ter sido chamado, e esses commits
  ficam. A mensagem diz se a mudança **não foi enviada** ("was not sent"), se **já foi enviada** ("was already sent") e
  está embaixo desses commits, porque só a etapa do pull request falhou, ou se a branch **pode não ter mais a mudança**
  ("may not have"), como depois de um rebase ou de um push que pareceu falhar: olhe a branch antes. O CI passar não
  termina a tarefa, e o `gaia run
  <issue>` sozinho dá a mesma resposta enquanto o pull request está aberto ou não existe.
  - **Com o pull request aberto:** o `gaia correct <issue> "<o quê>" --why "<motivo>" --apply` parte desses commits. Uma
    mudança que não foi enviada não vai junto, então peça também. Ela está no `change.diff`. A que já foi enviada não
    precisa ser pedida de novo: se não falta mais nada, faça o merge do pull request.
  - **Sem pull request, ou com ele fechado sem merge:** o `gaia run <issue> --restart` recomeça em outra branch, o que
    refaz o trabalho e gasta mais tokens. O `gaia cancel <issue>` desiste. Se a mudança já foi enviada, você
    também pode abrir o pull request, a partir dessa branch. Um pull request que o `gaia` não abriu ou não registrou
    conta como inexistente, porque o `gaia correct` o recusa.
  - **O pull request recebeu merge:** o próximo `gaia run` termina a tarefa.
- **"another gaia did not stop using":** o outro está com o clone há 5 minutos, talvez em um download travado. Encerre
  o outro, se ele não terminar sozinho, e rode de novo: os dois continuam de onde estavam.
- **"the disk could not be checked":** por 30 segundos, nem o sandbox nem o Docker disseram quanto disco ele usa. Veja se
  o Docker está funcionando e rode de novo: a tarefa continua da mesma etapa. O agente parte
  da última cópia do que tinha escrito.
- **"the sandbox that makes the difference used all of its 256 MB of memory":** o que o agente escreveu não saiu do
  sandbox. O `gaia run <issue>` parte da última cópia. Se acontecer de novo, pare: cada vez gasta o agente. Procure um
  arquivo muito grande no projeto.
- **"Docker has ... CPUs, and a sandbox is set to take ...":** nada foi criado, e o `gaia` não diminui sozinho. Ponha o
  número que a mensagem mostra em `cpus`, no seu [`config.toml`](configuration.pt-BR.md), ou dê mais CPUs ao Docker. Se
  `GAIA_CPUS` estiver definida, ela vem antes do arquivo. Depois rode de novo. Os scripts de `sandbox/` não leem o arquivo, e a
  mensagem deles diz a variável a definir.
- **"Docker has ... MB of memory, and a sandbox is set to take ...":** o mesmo, com `memory` e `GAIA_MEMORY`. O Docker informa
  um pouco menos do que você deu a ele, então um com 6 GB não aceita um sandbox de `6g`. O número da mensagem é toda a
  memória do Docker: um menor deixa um pouco pro próprio Docker e pros outros contêineres.
- **"invalid CPUs" ou "invalid memory for a sandbox":** nada foi criado. `GAIA_CPUS` ou `GAIA_MEMORY` é zero, pequena demais ou
  não é um tamanho. Corrija, ou tire a variável pra usar o seu `config.toml`.
- **"the change writes over ..., which the project already has":** a tarefa precisou editar `.claude/settings*.json` ou algo
  em `.claude/hooks/`. Eles ficam fora do sandbox, então o agente não via o que ia apagar, e nada dessa tentativa foi
  enviado. Renomear ou apagar um deles também conta. Se quem salvou a mudança foi uma versão anterior do `gaia`, a tarefa
  espera antes de chamar o agente. Faça essa edição você, num commit seu.
  - **Ainda sem pull request:** diga na issue que já está feita. Mudar a issue pede a aprovação de novo, e aí o
    `gaia run <issue>` recomeça.
  - **Com um pull request aberto,** como em um ajuste ou depois de uma falha no CI: envie o commit pra branch dele, e não
    mude a issue. Depois peça o resto com `gaia correct ... --apply`, que parte dele.
- **"the agent did not start: .claude/settings.json, which the change adds, names ...":** uma tentativa anterior escreveu
  configurações que citam a variável do seu token ou da sua chave de API, e que poderiam tomar o lugar dele. A tarefa falha, e
  rodar de novo dá a mesma resposta, sem usar o agente. O arquivo está no `change.diff` ou no `unfinished.diff`, nos registros
  das tentativas.
  - **Ainda sem pull request:** diga na issue que as configurações não podem citar essa variável e aprove de novo, ou
    recomece com `gaia run <issue> --restart`.
  - **Com um pull request aberto:** não mude a issue. Peça o que falta com `gaia correct ... --apply`, que aceita uma
    tarefa que falhou assim e parte do pull request. Se as configurações ainda não foram enviadas, diga ali que elas não
    podem citar essa variável. Se já estão no pull request, elas não param este pedido: ficam fora do sandbox, então edite
    você, num commit na branch dele, se for preciso.
- **Um check falha só no sandbox porque não acha `.claude/settings.json` ou um hook:** eles faltam de propósito. Faça o
  check aceitar isso, ou tire ele de `checks` no `gaia.toml` e deixe pro CI.
- **Sobrou uma worktree:** ela fica até o pull request receber merge ou ser fechado, e o próximo `gaia run` a remove. Pra
  remover agora, `gaia cancel <issue>`.
- **"the review found ... serious problem(s)":** esse conteúdo não foi enviado. O `gaia status <issue>` mostra cada achado,
  com a prova. Rodar de novo dá a mesma resposta, porque o conteúdo é o mesmo. Antes de parar, o autor tem uma rodada pra
  corrigir, mostrada como `rework`, a não ser que seja de segurança. A mensagem diz como ela terminou. Se um
  `--minutes` menor não deixou tempo pra ela, o `gaia run <issue>` sem ele ainda faz a correção.
  - **Ainda sem pull request:** deixe a issue mais clara e aprove de novo, ou recomece com `--restart`.
  - **Com um pull request aberto,** como em um ajuste ou depois de uma falha no CI: ele fica como estava. Peça o que falta
    com `gaia correct ... --apply`, que parte dele. Não use `--restart` nem mude a issue: os dois começam do zero e abrem
    outro pull request.
  - **Nunca copie um achado de segurança pra issue ou pro pull request:** eles podem ser públicos. Uma correção fica neste
    computador, mas o texto do pull request é escrito a partir dela: diga o que fazer, não qual é a falha.
  - **Se você não concorda,** a mudança está no `change.diff`, pra você enviar à mão.
- **"The change decided this, and it was yours":** nada foi enviado ainda. O `gaia answer <issue> yes` mantém a decisão, e o
  `gaia answer <issue> no --instead "use azul"` diz o que você quer no lugar: o autor faz uma vez, mostrado como `revise`,
  e tudo é checado e revisado de novo. Nenhuma outra resposta é gravada, e **o pull request mostra o que
  você escreve no `--instead`**. Depois, `gaia run <issue>`. Sobre segurança, a resposta é só sim ou não. Com um não a
  tarefa espera, e um sim ainda é aceito depois.
  - **Pra mudar uma imagem,** em um projeto com `visual_checks`: adicione `--images`, como em
    `gaia answer <issue> no --instead "Adicione uma imagem" --images`. Sem isso, uma correção depois do CI não pode mudar
    nenhuma imagem, diga o texto o que disser. Sem `--instead`, a opção é recusada. No terminal, o `gaia run` pergunta a
    cada resposta, e uma resposta vazia deixa a pergunta toda pra depois. Um sim, ou um `--images`, vale pra tarefa inteira.
  - **"If you asked for an image and it is missing":** nenhuma resposta tinha `--images`, então a correção depois do CI não
    mudou nenhuma imagem. Peça a imagem com `gaia correct <issue> "..." --why "..." --apply`. Isso aparece no fim depois
    de qualquer `--instead` sem `--images`, porque o `gaia` não adivinha se o texto pede uma imagem: se não pede, ignore.
  - **Pra ver o que cada resposta liberou,** em um projeto com `visual_checks`: o `gaia status <issue>` mostra
    `Lets a correction after CI change images` depois de cada resposta com `--instead`. Uma gravada por uma versão anterior
    não libera, e mostra `no`.
  - **"what you asked for did not pass" ou "what came back is the change that you did not want":** a rodada do autor acabou, e o código
    checado fica guardado. Pra enviar como estava, aceite a decisão com `gaia answer <issue> yes`, uma vez pra cada uma que você
    recusou, e depois `gaia run <issue>`, que não chama nenhum agente. Outro `--instead` não é gravado. Se você continua não querendo, recomece
    com `--restart` ou, com um pull request aberto, peça com `gaia correct ... --apply`. Uma rodada em que só faltou tempo continua.
- **"This task looks too large":** o plano estima mais linhas alteradas que o seu [`split_above`](configuration.pt-BR.md), e nenhum código
  foi escrito. Ele pergunta uma vez por tarefa, antes das outras perguntas do contrato, e só estas duas respostas são gravadas:
  - **`gaia answer <issue> split`,** que é o que ele recomenda, encerra a tarefa na hora e mostra as partes, cada uma com título e
    texto. O `gaia` não cria issues: abra você, ou deixe uma parte nesta issue e aprove de novo. O `gaia status <issue>`
    mostra as partes outra vez.
  - **`gaia answer <issue> whole`** e depois `gaia run <issue>` seguem com o mesmo contrato, sem planejar de novo. Se o
    contrato tem outras perguntas, elas vêm em seguida, e as respostas delas ainda geram um novo.
  - **Em um ajuste,** `split` encerra só o ajuste. O pull request continua aberto e como estava: peça uma parte por vez com
    `gaia correct ... --apply`.
  - **Se ele pergunta demais ou de menos,** mude o `split_above`. A estimativa é do agente, e pode errar.
- **"the contract came out wrong twice":** nada foi escrito, e a mensagem diz o que estava errado. O `gaia run <issue>` dá a
  mesma resposta sem chamar o agente, também depois de uma interrupção.
  - **Ainda sem pull request:** deixe a issue mais clara e aprove de novo, ou recomece com `--restart`. Os dois dão duas
    tentativas novas.
  - **Com um pull request aberto,** como em um ajuste: ele fica como estava. Peça de novo com `gaia correct ... --apply`.
- **"the difference has ... bytes and the reviewer gets at most 110000":** o código está escrito e checado, e fica guardado, mas
  ninguém o revisou e nada foi enviado. O `gaia run <issue>` mede de novo e dá a mesma resposta, sem gastar a assinatura.
  Nenhuma opção aumenta o máximo: divida a tarefa.
  - **Ainda sem pull request:** deixe uma parte na issue, aprove de novo e rode, o que recomeça. As outras partes vão em outras
    issues. O que foi escrito fica no `change.diff`.
  - **Com um pull request aberto,** como em um ajuste ou depois de uma falha no CI: ele fica como estava. Peça uma parte por vez
    com `gaia correct ... --apply`.
- **"the time ran out during the review":** o código está escrito e checado, e fica guardado. O `gaia run <issue>` continua da
  revisão, com até 10 minutos a mais só pra ela: nada é escrito nem checado de novo. Se eles também acabarem, a tarefa volta
  a esperar, e nada soma tempo sozinho. Cada vez gasta mais tokens, então a partir da segunda a mensagem também diz
  como recomeçar, ou pedir de novo se há um pull request aberto, e como desistir.
- **"... so the review did not end":** ela chegou a outro limite, como o disco do sandbox dela ou 100 MB de saída. O código está escrito e
  checado, e fica guardado. O `gaia run <issue>` repete só a revisão, o que gasta mais tokens. Se ela sempre termina assim, a mensagem diz
  como recomeçar, ou pedir de novo se há um pull request aberto.
- **"the review did not start":** faltavam menos de 6 minutos, pouco pra uma revisão terminar, então o agente não foi
  chamado. O resto é como acima: o código checado fica guardado, e o `gaia run <issue>` dá até 10 minutos pra revisão. Com
  `--minutes` abaixo de 6 ela também não começa, e a mensagem diz isso: rode sem ele, ou com 6 ou mais.
- **"the limit of ... minute(s) for this task was reached", antes do pull request:** a tarefa espera, com a última cópia do
  que foi escrito. Cada `gaia run <issue>` dá até 15 minutos a mais e continua dali. Nada dá tempo sozinho. A mensagem
  também diz como recomeçar ou desistir.
- **"... MB of disk is free, and gaia needs ... MB":** a tarefa espera, com a última cópia do que foi escrito. Libere espaço
  e rode de novo. Enquanto não houver, ela termina na hora e não chama o agente.
- **"the limit of ... minute(s) for this task was reached", com um pull request aberto:** não sobrou tempo pra escrever, por
  exemplo, o conserto de uma falha no CI. Rodar de novo não chama o agente. Peça o que falta com `gaia correct ... --apply`,
  que tem o seu próprio limite de tempo. Se foi só um `--minutes` menor que acabou, a mensagem diz isso: o `gaia run
  <issue>` sem ele continua.
- **"has changes that gaia did not make" ou "has files that Git ignores":** você mexeu na worktree, e o `gaia` não toca
  nela. Envie ou copie o que quiser guardar. O `gaia cancel <issue> --force` apaga a worktree e a branch local dela.
  Pastas que o Git ignora inteiras, como `node_modules/`, ou pelo conteúdo, como `build/*`, não contam, nem o
  `.DS_Store`: não guarde nada seu nelas, porque some com a worktree e não volta. Uma pasta como `build/*` ainda conta
  se o Git guarda ali mais do que um `.gitkeep`.
- **"could not clean up":** abra o Docker e rode de novo.

### Ele avisa que outros usuários ainda podem ter acesso a um arquivo
O `gaia` mantém `~/.local/state/gaia` só pra você e corrige isso em todo comando. Esse arquivo não pôde ser corrigido, em
geral porque é de outro usuário, como depois de um `sudo`. A tarefa continua. Veja de quem ele é com `ls -l` e pegue de volta:

```bash
sudo chown "$(id -un)" <arquivo>
gaia status      # corrige, e o aviso some
```

Pra conferir que nada está aberto a outros, isto não pode mostrar nada:

```bash
find ~/.local/state/gaia ! -type l \( -perm -040 -o -perm -020 -o -perm -010 -o -perm -004 -o -perm -002 -o -perm -001 \)
```

## Ver como foram os checks e o CI
```bash
gaia status <issue>
```

Cada etapa que rodou checks tem uma linha pra cada um, em ordem, e `Failed tests` embaixo dos que não passaram. As esperas pelo CI vêm depois
das etapas, uma linha cada: outro `gaia run` é outra espera. As horas são as do relógio deste computador.

- **`Failed tests: unknown`:** não deu pra ler os nomes. O check pode não ser um teste, pode ter falhado antes dos testes, como na compilação, ou
  usa um executor que não é `cargo test`, Vitest ou Playwright. Ele também pode ter sido cortado, ou impresso 1 MB ou mais. O fim da saída
  está em `check-*.log`, nos [registros da tentativa](#uma-tarefa-parou).
- **`exit code unknown`:** um sinal terminou o check, o check foi cortado, ou o código não foi registrado.
- **`duration unknown` numa espera pelo CI:** o `gaia` morreu no meio dela, ou ainda está esperando.
- **Tudo `unknown`:** a versão que rodou ainda não registrava isso.
- **`cut` no lugar do resultado:** o sandbox terminou antes do check, como pelo `gaia stop` ou por um limite. Não diz nada sobre a mudança.
  Se o próprio `gaia` foi morto ou forçado a terminar, aquele check não tem linha.

Depois de [voltar pra uma versão anterior](#voltar-pra-versão-anterior), esses detalhes continuam no registro e não aparecem. O que aquela
versão rodar fica `unknown` depois.

## Ver quanto uma tarefa esperou por você
```bash
gaia status <issue>
```

Depois das esperas pelo CI vem uma linha pra cada vez que a tarefa esperou por você:

```
Wait for you: question (contract), started 2026-12-31 10:03:20, ended 2026-12-31 12:13:20, duration 2 h 10 min

Wait for you: ci, started 2026-12-31 12:30:00, still going on, duration until now 45 min 12 s
```

- **Ela termina** com a sua última resposta que faltava, ou quando o próximo `gaia run` começa uma tentativa ou olha o CI. Cancelar, recomeçar, um
  ajuste ou um merge que o `gaia` vê também a encerram. Uma execução que para antes disso, pelo mesmo motivo, não.
- **Depois de um não sobre segurança** ela continua: a tarefa só segue com um sim, ou se você recomeçar.
- **`Waits for you: unknown`:** a versão que rodou a tarefa não registrava isso. Com `until` e um horário, as que vieram depois estão registradas.
- **`ended unknown`:** uma versão anterior a encerrou, depois que você [voltou pra ela](#voltar-pra-versão-anterior).

O `gaia report` [soma todas](#ver-o-que-cada-projeto-usou-num-período).

## Ver o que uma tarefa usou deste computador
```bash
gaia status <issue>
```

Cada etapa tem uma linha pra todos os sandboxes juntos e uma pra cada um: `agent`, `agent-diff`, que faz a diferença,
`agent-copy`, que faz as cópias do trabalho, `checks`, `review`, e os proxies. `4x` quer dizer que 4 tiveram aquele nome. Depois vêm cada check e
cada comando longo do agente.

- **Pra saber se duas tarefas cabem juntas,** some o maior `peak memory` de `Sandboxes, all together` de cada uma, e compare com a
  memória do Docker. Isso é o que elas usaram, não o que podem usar: o `gaia` continua só começando uma segunda tarefa se os limites das duas couberem.
- **`unknown`:** nada foi lido. Não é zero. Um sandbox que durou menos de um ou dois segundos pode não ser visto, e a memória de um
  check curto também não. Se tudo está `unknown` numa etapa nova, veja o `measure-errors.txt` nos registros da tentativa.
- **`at least`:** uma parte não foi lida, e o fim da linha diz qual: sandboxes `not measured`, ou quanto tempo ficou `without a reading`.
  A CPU do `agent-diff` e do `agent-copy`, e o total que as inclui, sempre dizem isso: não se sabe o que eles usaram depois da última leitura.
- **`not measured`:** um comando do agente que levou menos de 10 segundos, ou que rodou ao mesmo tempo que outro. Um que está
  `in the background` não tem fim conhecido, então conta como rodando até o agente terminar, e os que vêm depois não rodaram sozinhos.
- **"Docker has no socket on this computer":** o Docker em uso está em outro, e só um local é medido. A tarefa não é
  afetada.
- **Um `gaia review`** não tem tarefa: as últimas linhas dizem onde está o `measures.json` dele, com a CPU em milissegundos e o resto em bytes.

Se uma medição falha, a tarefa segue sem ela. Depois de voltar pra uma versão anterior, os números continuam no registro e não
aparecem.

## Ver que sites o agente tentou
```bash
cat ~/.local/state/gaia/runs/<run>/sites.log      # o `gaia status <issue>` mostra a execução de cada tentativa
```

```
agent allowed 41 api.anthropic.com:443
agent refused 2 docs.rs:443
```

Cada linha tem o sandbox, o resultado, quantas vezes e o site com a porta. Ela é escrita quando o sandbox é destruído, também por um limite ou
pelo `gaia stop`. Fica só neste computador, e nenhum comando a mostra.

- **`refused`:** o site não está na lista do projeto, ou a porta não é a 443. O agente não chegou nele. Pra liberar um, ponha em
  `domains` no `gaia.toml` e em `allow_domains` no seu [`config.toml`](configuration.pt-BR.md). O Claude Code também tenta alguns sozinho.
- **`allowed`:** foi liberado, mesmo que o site não tenha respondido.
- **Sem o arquivo:** nada foi tentado, o log é [antigo](#logs-antigos) e termina em `.gz`, ou a versão que rodou ainda não o escrevia.
- **`[removed: ...]` num nome:** ele tinha uma parte do token ou de uma chave, ou era longo demais. Se era o seu token ou a sua chave, o agente
  tentou pôr isso no nome de um site: olhe o `events.jsonl`, e revogue.
- **"the log of its proxy could not be read to the end":** pode ter havido mais sites. O Docker não respondeu em 5 segundos.

## Ver o que cada projeto usou num período
```bash
gaia report                                         # os últimos 30 dias, com hoje
gaia report --since 2026-12-01 --until 2026-12-31   # os dois dias incluídos
```

Ele funciona de qualquer pasta e mostra todo projeto do registro com uma etapa, ou uma espera por você, no período. Só com `--until`, o período são os 30 dias que
terminam ali; só com `--since`, ele vai até hoje.

- **O que conta** é cada etapa que começou nesses dias, no horário local deste computador. Uma etapa que passa da meia-noite conta inteira no
  dia em que começou.
- **Custo:** o que foi cobrado de uma chave de API, a estimativa com assinatura e o que não tem origem conhecida ficam em linhas diferentes,
  nunca somados. `Without the cost of 1 step(s)` quer dizer que falta o valor dessa etapa.
- **Tempo:** do agente e dos checks. `unknown in 1 step(s)` quer dizer que o tempo real pode ser maior. Um check cortado soma
  o tempo até ali. Se o próprio `gaia` morreu, o check em andamento não deixou tempo, então a etapa dele aparece como `unknown`. Uma etapa
  cortada sem um check cortado no registro também, porque uma versão anterior não registrava isso.
- **`Waited for you`** é quanto as tarefas esperaram por uma resposta, ou por algo que só você resolve, como uma falha, um limite ou o CI que não
  passou. Depois vem cada motivo, como nas paradas abaixo. Cada espera conta inteira no dia em que começou, então uma aberta antes do período não
  aparece. Tarefas que esperaram ao mesmo tempo são somadas. Veja [cada espera de uma tarefa](#ver-quanto-uma-tarefa-esperou-por-você).
  - **`still going on, counted until now`:** essas esperas ainda não terminaram, então o número cresce cada vez que você olha.
  - **`unknown in 1 task(s)`:** parte das esperas dela não foi registrada, porque uma versão anterior a rodou. Não é zero.
  - **Fica de fora:** a espera pelo CI, pelo limite de uso e pela fila, e o tempo depois do `gaia stop` ou de o `gaia` morrer.
- **As paradas (`Stops`)** têm o [tipo](architecture.pt-BR.md#o-tipo-de-uma-parada) que o `gaia status` mostra:

  | Motivo | O que aconteceu |
  |---|---|
  | `time`, `disk`, `limit` | O tempo, o disco ou outro limite acabou |
  | `usage` | O limite de uso foi atingido |
  | `gate` | O contrato, os checks ou uma regra do `gaia` não passaram, e não houve outra tentativa |
  | `ci` | O CI não passou, não terminou ou não começou |
  | `finding` | A revisão achou algo que para a mudança. Uma correção que não passou, ou que não chegou ao fim por um limite, pelo tempo ou pelo agente, faz parte dessa parada, também depois que você recomeça |
  | `question (...)` | Ele perguntou sobre o contrato (`contract`), o tamanho dele (`size`), arquivos protegidos (`protected`) ou uma decisão que a revisão achou (`review` ou `security`). Perguntas feitas juntas contam uma vez, mesmo que você tenha respondido na hora: `question (review, security)` tem os dois tipos, e `question (contract, size)` também |
  | `question` | O que voltou depois da sua resposta ainda era a mudança que você não queria |
  | `refusal` | O agente recusou, ou o token do modelo estava na mudança |
  | `interrupted` | O `gaia stop`, ou o `gaia` morreu, no meio de uma etapa ou entre duas, como na espera pelo CI |
  | `error` | Algo falhou, como o Docker ou a rede, ou o agente não tinha nada pra entregar |
  | `other` | O resto, como um conflito ou um pull request fechado |
  | `unknown` | O registro não diz por quê |

- **Paradas de antes dos tipos** mantêm o nome de como a etapa terminou, porque nada adivinha o tipo: `failed`, `limit`,
  `out of time`, `no space`, `paused`, `refused`, `gave up`, `error` ou `waiting`. Se o motivo era só um texto, é `unknown`.
- **Uma parada entre duas etapas,** como o CI que não passou, só é conhecida enquanto é o estado atual da tarefa: as anteriores não são
  contadas. Desistir com `gaia cancel` não é uma parada.
- **`Still at work`:** uma etapa que ainda não terminou. Não é uma parada, e o custo e o tempo dela ainda são `unknown`.
- **Os pull requests** são os das tarefas com uma etapa no período, cada um uma vez, também com ajustes. Eles podem ter sido abertos antes:
  a data não é registrada.
- **`merge:`** tem o commit e o horário, em UTC, do merge que está no registro. Este comando não consulta o GitHub: um merge aparece
  depois que um `gaia run` ou a fila o vê. `none seen` quer dizer que nenhum merge foi visto até agora, e `unknown` é só pra uma tarefa
  de uma versão anterior, até o GitHub confirmar um merge.

## Testar só o revisor
Tudo o que ele lê fica em arquivos, e o resultado também. Serve pros mesmos tipos de projeto de uma tarefa:

```bash
gaia review --base <commit ou pasta> --diff mudanca.diff --request pedido.md --contract contrato.md \
  --answers respostas.md --report relato.md --output resultado.json
```

- **`--base`:** um commit, de dentro do projeto dele, ou uma pasta com o projeto **antes** da mudança. As regras e os
  checks vêm do `gaia.toml` que está ali. Numa pasta, o que o `.gitignore` cita fica de fora.
- **`--diff`:** o que o `git diff --binary` escreve. O fim conta: um patch cortado é recusado. Um que mostraria mais de 110.000 bytes ao
  revisor também, o mesmo máximo de uma tarefa: divida.
- **`--answers`:** o que a pessoa respondeu. Deixe de fora se não houve pergunta.
- **`--report`:** o que o autor diz. O revisor só recebe depois da primeira resposta.
- **O tempo dele** é o limite de uma tarefa, e o revisor recebe quanto falta. Aqui ele começa mesmo com menos de 6 minutos.
- **`--output`:** um arquivo novo. `review` tem as duas respostas, `blocking` os números dos achados que parariam a
  mudança, `uses` o que cada resposta custou e quanto demorou, e `seconds` o tempo todo. Se falhar, `error` diz por quê.
  Em `uses`, `paid_by` é `api_key` se o custo foi cobrado, `subscription` se é uma estimativa, ou `null` se não dá pra saber.
  Uma resposta cortada, como quando o tempo acaba, tem o tempo, os turnos e os tokens lidos até ali, e `null` no que não se sabe.

Ele usa a assinatura, ou a [chave de API que você pedir](#usar-uma-chave-de-api-numa-execução), os limites e a vaga de uma tarefa: roda junto com uma, mas não com duas nem com outra revisão. Não acessa o GitHub nem abre o registro das
tarefas. Os registros dele ficam em `~/.local/state/gaia/reviews/runs/<run>`, e não na pasta dos registros das tarefas. Eles incluem
[o que ele usou deste computador](#ver-o-que-uma-tarefa-usou-deste-computador). Se ele não falhar, `logs` no arquivo do `--output` tem essa pasta.

## A fila
O `gaia queue` continua as tarefas começadas e depois roda as issues novas com `ready`, da marcada há mais tempo pra mais nova, nos `projects` do seu [`config.toml`](configuration.pt-BR.md). Ele trabalha até o `gaia stop` e não começa junto com o computador. Antes de voltar de versão, tire o `projects`: a versão anterior o recusa.

- **Ela continua** uma tarefa que foi interrompida, cuja pausa acabou ou cujas perguntas você respondeu, se a issue ainda tem `ready` e o mesmo texto. Ela mantém o `--minutes`, o `--attempts` e o `--lines` do seu último `gaia run`, e nunca dá mais tempo.
- **"3 things wait for you":** nenhuma issue nova começa enquanto 3 tarefas têm um pull request sem merge, uma pergunta ou uma falha, contando as antigas. Uma sem pull request que está rodando em outro terminal não conta. Faça o merge, responda, ou desista com `gaia cancel <issue>`, na pasta dela. Uma aprovação que falhou antes da tarefa conta até você aprovar de novo ou tirar o rótulo.
- **"was cut twice":** o `gaia` morreu duas vezes nessa tarefa, também por Ctrl+C ou no `gaia run`. Veja o motivo e use `gaia run <issue>`. O `gaia stop` não conta.
- **"is from an earlier version":** não se sabe quais limites dela foram diminuídos. Use `gaia run <issue>` uma vez, com eles se quiser.
- **Ela espera** sem issues, e enquanto a última leitura diz que mais de 70% da janela de 5 horas ou 85% da semanal foi usada. Uma leitura vale por 5 horas ou 7 dias desde que chegou, mesmo se a etapa dela terminou depois. Sem nenhuma, só uma tarefa começa, a não ser que um limite de uso já tenha voltado antes. Com `GAIA_KEYCHAIN` ou junto com outra fila, ela não começa.
- **"the usage limit was reached, until it comes back":** nada começa nem continua antes dessa hora, mesmo se você parar a fila e começar de novo. O `gaia run <issue>` não espera por ela, e não libera a fila. Quando o limite de 5 horas volta, a leitura antiga dele não vale mais, mesmo se a etapa dela terminou depois disso, mas a semanal ainda vale. O que uma chave de API atingiu não segura a fila.
- **Ela para** depois de duas falhas seguidas, como sem internet (nenhum projeto listado pode ser lido), e quando não se sabe a hora da volta do limite de uso. Uma tarefa sem tempo ou sem disco conta como falha se não tem pull request, e uma issue que não pôde ser lida também. Uma pergunta, um segredo na issue ou um pull request aberto que precisa de você não conta como falha.
- **"its task was left as it was":** o que falhou foi o Docker, o GitHub ou o servidor do projeto, ou o agente não alcançou a API, como sem internet. Não foi a tarefa, então a fila parou. Resolva o que a mensagem diz e comece a fila de novo: ela continua essa tarefa. Se ela sempre parar ali, desista da tarefa com `gaia cancel <issue>`, na pasta dela.
- **"the agent could not reach the API":** ele não conectou, a conexão caiu ou a espera acabou. Na fila, comece de novo quando a conexão voltar. Depois de um `gaia run`, a tarefa fica `failed`: rode de novo. Um erro que a API respondeu, como um 503, faz a tarefa falhar nos dois casos.
- **"was skipped":** a mensagem diz por quê. Continue uma tarefa que falhou, ou cuja pausa não tem fim conhecido, com `gaia run <issue>`, na pasta dela. Se nenhuma tarefa começou, como quando o GitHub não deixou ler a issue, aprove de novo: tire e ponha o rótulo. Ou use `gaia run <issue>`: depois que ele começa a tarefa, a fila não repete o erro antigo.

## Duas ao mesmo tempo
Rode cada uma em seu terminal. `gaia run`, `gaia correct --apply`, `gaia review` e `gaia queue`, mesmo enquanto só espera, ocupam uma de duas vagas; o
`gaia cancel` não ocupa nenhuma, e só é recusado enquanto a própria issue, ou uma versão anterior do `gaia`, trabalha. Quando uma não começa, nada foi gasto:

- **"2 are already at work":** espere uma terminar. O `gaia status` mostra as tarefas, mas não um `gaia review`.
- **"a second task does not fit now":** a mensagem diz quanto falta de memória do Docker ou de disco livre. Feche outros
  contêineres, dê mais memória ao Docker ou espere a primeira terminar. Com o padrão de 6 GB por sandbox, duas tarefas
  precisam de uns 14 GB de memória do Docker, fora os outros contêineres. Um `memory` menor no seu
  [`config.toml`](configuration.pt-BR.md) pede menos, mas a primeira tarefa conta com o que tinha quando começou.
- **"an earlier version" ou "another version of gaia is at work":** espere essa terminar.

## Parar tudo
O `gaia stop` funciona de qualquer pasta, diz onde cada issue parou e como continuar, e não começa nada sozinho.

- **"forced to end":** esse `gaia` não respondeu por 1 minuto. Uma tarefa registrada continua da cópia anterior. Se a
  tarefa já tinha terminado, a mensagem diz como, e o `gaia status <issue>` diz o que fazer.
- **"ended by itself":** ninguém parou. A mensagem tem o projeto e o estado da tarefa, e o `gaia status <issue>`, na pasta dela,
  tem o resto. "with no task recorded" ou "with no adjustment recorded" quer dizer que terminou antes disso, e só o terminal
  dele diz por quê.
- **"had not started its task":** rode o mesmo comando de novo. Se era o `gaia run`, ele começa a tarefa, ou continua a que já
  existia.
- **"before it was recorded" ou "starts over":** um ajuste ou uma revisão, que o `gaia run` não traz de volta. Rode o mesmo
  comando de novo, com outro `--output` se for uma revisão.
- **"still at work" ou "an earlier version of gaia is at work":** encerre esse no terminal dele e rode `gaia stop` de novo.

## Logs antigos
No fim de cada `gaia run`, os logs de todas as execuções, menos as 20 mais recentes, são comprimidos. A primeira vez pode demorar, se
houver muitos. Pra ler um sem mudar nada:

```bash
gzip -dc ~/.local/state/gaia/runs/<run>/events.jsonl.gz | less
```

Pra apagar os que têm mais de 3 anos, de tarefas concluídas ou canceladas, em todos os projetos:

```bash
gaia clean          # só lista
gaia clean --yes    # apaga, sem volta
```

O registro, o `change.diff` e o `review.json` ficam. Depois disso, o `gaia status <issue>` mostra as ferramentas e o contexto dessas
execuções como `unknown`.

- **"could not be compressed and stay as they are":** a mensagem diz por quê, como falta do `gzip` ou de disco livre. A tarefa não é
  afetada, e o próximo `gaia run` tenta de novo.
- **"its issue is being worked on, so its logs stay":** rode de novo quando esse `gaia` terminar.

## Voltar pra uma cópia do registro
O `gaia` copia o `~/.local/state/gaia/gaia.db`, o único histórico das tarefas, pra `backups/`, ao lado dele. Faz isso quando uma
etapa começa ou enquanto a fila espera, se a última cópia tem 24 horas ou mais. Ficam as 7 mais recentes. A data em cada nome
está em UTC. Sem o `gaia` em uso não há cópia nova, e todas ficam no mesmo disco: perder o disco perde tudo.

Voltar perde o que veio depois da cópia: as tarefas mais novas somem do histórico, e as outras voltam pra etapa em que
estavam. Primeiro rode `gaia stop`, e só continue se nada ainda estiver em andamento.

**Se o `gaia stop` falhar porque o registro está danificado,** como com "file is not a database" ou "database disk image is malformed",
ele pediu a todo `gaia` que parasse, mas não diz se todos pararam. Não mova nada ainda. Procure os que restaram (**não testado** no macOS):

```bash
ps -A -ww -o pid= -o args= | grep '[g]aia'
```

Cada linha tem o número de um processo e o comando dele. Os que você deve encerrar são aqueles cujo comando é `gaia`, com ou sem uma
pasta antes, como `gaia run 12` ou `gaia queue`. Encerre cada um com Ctrl+C no terminal dele, ou com `kill <número>`, e rode o
comando acima de novo. Só continue quando não restar nenhum deles, e não comece outro `gaia` até a cópia estar no lugar.

Depois escolha uma cópia:

```bash
ls ~/.local/state/gaia/backups
```

Ponha o nome dela no lugar de `<copy>`. O registro atual fica guardado numa pasta nova, `before-restore-…`. Os arquivos `-wal` e
`-shm` têm que ir junto, porque estragariam o restaurado. O `mv` falha se não existe mais registro, e tudo bem. O `cp -n` não escreve
por cima de um registro que ainda está lá:

```bash
cd ~/.local/state/gaia
OLD=$(mktemp -d before-restore-XXXXXX)
mv gaia.db* "$OLD"/
cp -n "backups/<copy>" gaia.db
```

O `gaia status` tem que mostrar as tarefas. Um teste roda esses comandos no Linux; no macOS eles **não foram testados** à mão. Pra desfazer,
pare tudo do mesmo jeito, tire os arquivos `gaia.db*` do caminho e traga de volta os que estão em `before-restore-…`.

- **Antes do `gaia run` ou do `gaia queue`:** procure no GitHub pull requests que a cópia não conhece. Tire o `ready` das
  issues deles, ou o `gaia` pode refazer esse trabalho. Worktrees e branches posteriores à cópia também continuam lá.
- **"the record could not be copied":** a tarefa continua, e o `gaia` tenta de novo na próxima etapa. A mensagem diz por quê, como
  disco cheio ou uma pasta `backups` em que não dá pra escrever. As cópias anteriores ficam.
- **Arquivos com outros nomes** em `backups/` nunca são apagados. Pra guardar uma cópia por mais tempo, copie com outro nome.

## Limpar um sandbox abandonado
O `gaia` e os scripts limpam o que criam, e o próximo `gaia run` limpa o que uma queda deixou. Os passos abaixo são pros
scripts de `sandbox/`, que só deixam algo pra trás se forem mortos à força ou se o computador desligar.

```bash
pgrep -fl '(task|test|agent-escape)\.sh'      # ainda tem algo rodando?
docker ps -a --filter label=gaia --format '{{.Label "gaia"}}  {{.Status}}  {{.Names}}'
```

A primeira coluna é a execução. Se ela não estiver em uso, remova só ela:

```bash
RUN=<run>
docker ps -aq --filter "label=gaia=$RUN" | xargs docker rm -fv
docker network ls -q --filter "label=gaia=$RUN" | xargs docker network rm
```

Os registros em `~/.local/state/gaia/runs/<run>` não são tocados.

## Trocar o token do modelo
1. Crie o token novo com `claude setup-token`. **Não testado aqui.**
2. Guarde. O comando pede o valor, então ele não fica no histórico do terminal:

   ```bash
   security add-generic-password -U -a "$USER" -s gaia-claude -w
   ```

   Em outros sistemas, salve num arquivo que só você leia e ponha o caminho em `GAIA_TOKEN_FILE`.
3. Confira que ele está lá, sem mostrar:

   ```bash
   security find-generic-password -a "$USER" -s gaia-claude >/dev/null && echo found
   ```
4. Rode o `sandbox/task.sh`, que usa a assinatura, pra confirmar que funciona.
5. Revogue o token antigo na sua conta do Claude. **Não testado aqui.**

## Usar uma chave de API numa execução
Ela cobra da sua conta do Console a cada uso, então o `gaia` nunca faz isso sozinho, nem quando a assinatura acaba.

1. Guarde a chave num item só dela no Keychain, nunca no `gaia-claude`. O comando pede o valor:

   ```bash
   security add-generic-password -U -a "$USER" -s gaia-api -w
   ```
2. Indique o item em cada execução que deve usar a chave. Não use `export` na variável: toda execução seria cobrada.

   ```bash
   GAIA_KEYCHAIN=gaia-api gaia run 12
   ```

Também funciona com `gaia correct --apply` e `gaia review`. O próximo `gaia run` sem a variável volta pra assinatura, mesmo na
mesma issue. O `gaia status <issue>` diz quais etapas foram cobradas de uma chave e mais ou menos quanto, à parte das
estimativas da assinatura. O Console mostra o que foi cobrado.

- **"does not hold a subscription token":** há uma chave de API no `gaia-claude` ou no `GAIA_TOKEN_FILE`, e a execução não
  pediu por ela. Nada foi cobrado. Guarde o token ali de novo, e a chave num item só dela.
- **O `GAIA_TOKEN_FILE` vem antes do `GAIA_KEYCHAIN`** e só aceita token de assinatura. Deixe sem ele pra usar uma chave.
  Sem o Keychain do macOS, não há como usar uma.

## O token do GitHub
Com ele, o `gaia` só alcança os repositórios que você escolher. Sem ele, o `gaia` usa o seu próprio login, que alcança tudo.

1. No GitHub, crie um token de acesso pessoal do tipo **fine-grained**, com data de validade e só com os repositórios dos seus
   projetos:

   | Permissão | Acesso |
   |---|---|
   | Contents, Pull requests | Leitura e escrita |
   | Issues, Actions, Commit statuses | Leitura |

   Não inclua Workflows. Assim o GitHub recusa uma mudança em `.github/workflows/`, e essa você mesmo envia.
2. Guarde. O comando pede o valor:

   ```bash
   security add-generic-password -U -a "$USER" -s gaia-github -w
   ```

   Em outros sistemas, salve num arquivo que só você leia e ponha o caminho em `GAIA_GITHUB_TOKEN_FILE`. Um `GH_TOKEN` já
   definido vem antes dos dois.
3. Rode qualquer tarefa. O aviso sobre o seu próprio login some.

O `gaia` avisa quando faltam 14 dias ou menos. Pra trocar o token, repita os passos e apague o antigo no GitHub.

O `gaia` só entrega o token ao `gh` e aos comandos do Git que falam com o GitHub. Eles vão por HTTPS, mesmo que o `origin` use
SSH, e a sua configuração do Git não muda.

## Arquivos protegidos no merge
Com `ask_protected = "merge"`, uma mudança nos arquivos de `protected` vai pra um pull request sem pergunta, e o check `protected`
segura o merge até você aprovar. **O que se perde:** o código fica no GitHub, e roda no CI, antes de você olhar. Se o CI dá segredos a um
script que está em `protected`, pense duas vezes.

### Ligar
Nesta ordem, porque **nada segura o merge antes do passo 3:**

1. Tenha o check na branch padrão: `.github/workflows/rules.yml` e `scripts/rules.sh`. Em outro projeto, copie o job `protected`, com os
   eventos do topo do arquivo, e o script. Se uma política do Actions limita o `pull_request_target`, permita esse arquivo.
2. Crie a etiqueta:

   ```bash
   gh label create protected-approved --description "The protected files of this pull request were read"
   ```
3. Exija o check `protected` na branch base: no GitHub, em Settings > Rules > Rulesets, em "Require status checks to pass". Num pull request
   que já estava aberto, ele só começa depois de um evento, como um commit novo ou uma edição.
4. Ponha `ask_protected = "merge"` no `gaia.toml`, na branch base. Vale pras tarefas que começarem depois disso.

Pra desligar, tire a opção primeiro. Aprove ou feche os pull requests marcados, e só então deixe de exigir o check.

### Aprovar
Leia os arquivos da lista, no topo do pull request, no último commit dele. Depois ponha a etiqueta. O `gaia` nunca faz isso:

```bash
gh pr edit <number> --add-label protected-approved
```

- **O check falha e a etiqueta está lá:** um commit novo, uma edição do título ou do texto, ou outra etiqueta veio depois dela. Leia o que
  mudou, tire a etiqueta e ponha de novo:

  ```bash
  gh pr edit <number> --remove-label protected-approved
  gh pr edit <number> --add-label protected-approved
  ```
- **"Only `protected` did not pass, because it waits for you":** a tarefa terminou. O que falta é a sua aprovação e o merge.
- **A tarefa ainda pergunta antes do envio:** o arquivo é da lista fixa, como `.github/`, `gaia.toml` ou `AGENTS.md`, ou a tarefa começou antes da opção.
- **Quem pode aprovar:** qualquer pessoa que possa pôr etiquetas no repositório. Quem pode editar o texto também pode tirar a marca.
- **Um pull request que o `gaia` não abriu não tem a marca,** então esse check passa nele.

## O CI travou
```bash
gh pr checks <number>
gh run list --branch <branch>
```

- **Um check obrigatório espera uma máquina:** cancele e rode de novo.

  ```bash
  gh run cancel <run-id>
  gh run rerun <run-id> --failed
  ```
- **"This one did not run", ao lado de um check visual que falhou:** o CI o pulou, então nenhuma imagem dele foi comparada.
  Rode esse também antes de decidir.
- **O pull request tem conflitos:** o CI não começa, e o `gaia` diz quais arquivos conflitam. Faça o merge da base na branch,
  resolva e envie. Depois faça o que a mensagem diz: rode `gaia run <issue>` de novo, ou peça o ajuste outra vez.
- **"no CI check showed up":** o GitHub não listou nenhum check por cerca de 30 minutos, e nenhum é obrigatório. O de
  [arquivos protegidos](#arquivos-protegidos-no-merge) não conta, mesmo que tenha passado. Se o projeto
  tem CI, veja por que ele não começou, por exemplo com `gh run list`, e rode `gaia run <issue>` de novo. Se não tem, ponha
  `allow_no_ci_checks = true` no `gaia.toml`, na branch base. Só vale pra tarefas novas: pra terminar esta, revise e faça o
  merge do pull request, depois rode `gaia run <issue>`.
- **"gh pr checks failed", "the answer of gh pr checks could not be read" ou "gave a result that gaia does not know":** nada
  se sabe do CI, então a tarefa falha em vez de passar. Rode o primeiro comando acima pra ver o erro, resolva e rode
  `gaia run <issue>`: ele consulta o CI de novo, sem chamar o agente. Se só a resposta não é entendida, atualize o `gh` ou o
  `gaia`.
- **A branch está desatualizada:** `gh pr update-branch <number>`. Os checks rodam de novo.

## Um check obrigatório nunca começa
Compare o que a `main` exige com o que o pull request informa:

```bash
gh api 'repos/{owner}/{repo}/rules/branches/main' \
  --jq '.[] | select(.type == "required_status_checks") | .parameters.required_status_checks[].context'
gh pr checks <number>
```

| O que você vê | Causa provável | O que fazer |
|---|---|---|
| Um nome exigido que nenhum job informa | O job mudou de nome, ou a branch é de antes da troca | Atualize a branch. Se o nome mudou na `main`, mude também na regra |
| O `rules` falha antes de começar | A política do Actions não permite `pull_request_target` nesse arquivo | Confira o arquivo na política, com os comandos abaixo |
| O `rules` falha por causa do título ou do texto | A regra funcionou | Corrija o título ou o texto. O check roda de novo sozinho |
| O `protected` falha | O pull request muda arquivos protegidos, e ninguém aprovou a última versão dele | Leia os arquivos e [aprove](#aprovar) |

```bash
gh api 'repos/{owner}/{repo}/actions/policies' --jq '.policies[] | "\(.id) \(.name)"'
gh api 'repos/{owner}/{repo}/actions/policies/<id>' --jq '.conditions.workflow_path.include'
```

Não tire um check obrigatório pra destravar um merge. Troque o nome, mantendo o mesmo número de checks.
