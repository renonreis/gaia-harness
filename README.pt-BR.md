# gaia

[English](README.md) · **Português (Brasil)**

Um programa que leva uma tarefa até um PR usando um agente de código: o código controla as etapas, os limites e a
publicação; o agente escreve dentro de um [sandbox](sandbox/README.pt-BR.md); uma pessoa decide e faz o merge.

Esta é a primeira versão. Funciona em projetos Rust e web hospedados no GitHub, até duas tarefas por vez.

## Usar
Precisa do que o [sandbox](sandbox/README.pt-BR.md) precisa, mais o `git` 2.41 ou mais novo e o `gh`, com login feito. Na
pasta do projeto:

```bash
gaia run 12                    # leva a issue 12 até um pull request; rode de novo pra continuar
gaia queue                     # continua as tarefas começadas e depois roda as issues novas aprovadas dos projetos que você listou
gaia status                    # todas as tarefas; com um número, os detalhes de uma
gaia report                    # custo, tempo, paradas, esperas por você e pull requests de cada projeto nos últimos 30 dias
gaia answer 12 "keep the data" # responde a uma pergunta que parou a tarefa
gaia answer 12 split           # encerra uma tarefa que parece grande demais e mostra as partes; `whole` segue com ela
gaia correct 12 "rename the flag to --quiet" --why "clearer for beginners" --apply
gaia stop                      # para tudo o que está em andamento neste computador e guarda o que foi escrito
gaia cancel 12
gaia clean                     # lista os logs que podem ser apagados; só com --yes eles são apagados
```

Enquanto o agente trabalha, cada coisa que ele faz é uma linha, com o tempo desde o começo da etapa, como
`1 min 12 s  Read src/main.rs`. O conteúdo dos arquivos, a saída dos comandos e o raciocínio do agente não aparecem.
Um check tem uma linha antes de começar. Enquanto ele roda, um sandbox é preparado, ou o `gaia` espera o CI ou a volta do
limite de uso, uma linha a cada 30 segundos diz há quanto tempo. A do CI também conta os checks que passaram, falharam e
estão pendentes.

- **Você aprova uma issue colocando o rótulo `ready` nela.** Se o texto mudar depois, ela precisa do rótulo de novo.
- **Dê a ele um token do GitHub restrito ao seu projeto.** Sem um, ele usa o seu próprio login, e avisa. O
  [runbook](docs/runbook.pt-BR.md#o-token-do-github) explica como.
- **Outro agente revisa a mudança antes do envio.** Um problema grave e provado volta pra correção uma vez, e faz
  a tarefa esperar você se continuar. A revisão conta
  no limite de tempo, junto com a escrita e os checks. Ela só começa com 6 minutos ou mais restantes. Se houver
  menos, ou se o tempo acabar nela, o código checado fica guardado, e rodar a tarefa de novo continua da revisão.
- **Ele usa a sua assinatura do Claude.** Pra pagar uma execução com uma chave de API, peça: `GAIA_KEYCHAIN=<item> gaia run 12`.
  O [runbook](docs/runbook.pt-BR.md#usar-uma-chave-de-api-numa-execução) explica como.
- **Uma tarefa que parece grande demais pergunta antes de escrever.** Quando o plano estima mais de 400 linhas alteradas, ou
  o seu `split_above`, você escolhe: dividir nas partes sugeridas, que você abre como issues, ou seguir inteira com o mesmo
  contrato. O [runbook](docs/runbook.pt-BR.md#uma-tarefa-parou) explica as duas.
- **O `gaia queue` não espera as suas respostas:** ele segue pra próxima issue, e volta a uma tarefa depois que você responde. Com 3
  coisas esperando você, como pull requests abertos, ele não pega issue nova. Veja o [runbook](docs/runbook.pt-BR.md#a-fila).
- A tarefa para quando chega a um limite, e espera quando a decisão é sua ou quando acaba o tempo ou o disco. Nada recebe merge.

### Quando o resultado precisa de um ajuste
O `gaia correct <issue> "<o quê>" --why "<motivo>" --apply` faz o ajuste no pull request aberto: um contrato novo só sobre
o ajuste, o mesmo sandbox, a mesma comparação, os mesmos checks e a mesma revisão, e mais um commit. Ele parte do que o pull request tem
agora no GitHub, então os commits de outras pessoas ficam, e nada é substituído. A tarefa precisa estar esperando ou
concluída, sem pergunta aberta. Ele também aceita uma tarefa que falhou porque as configurações na mudança dela citam a
variável do seu token ou da sua chave de API. Se o pull request recebeu merge, foi fechado, tem conflito ou muda nesse meio-tempo, o
`gaia` para e explica.

Cada ajuste tem os mesmos limites de tempo, tentativas e linhas da tarefa, também os que você diminuiu no último `gaia run`
dela, contados do zero. Uma issue com ajustes pode gastar mais no total do que uma sem.

Sem `--apply`, a correção é só registrada, por exemplo depois de você mesmo mudar.

### O que foi usado
Todo `gaia run` termina com o tempo total, os tokens e o custo deles. Ele diz se você paga aproximadamente esse
valor (`Charged to an API key`) ou se ele é só uma estimativa, com assinatura (`Estimate at API prices`). Os dois numa tarefa aparecem
à parte, nunca somados. Uma etapa de antes de o `gaia` registrar isso é `Unknown`: ele não adivinha. O pull request não mostra custo.

O `gaia status <issue>` mostra o mesmo por etapa, com os turnos dela, e também cada ferramenta, comando, ferramenta MCP, skill e busca na web:
quantas vezes, por quanto tempo e quanto devolveu.

Uma etapa interrompida, que falhou sem resultado ou que ficou sem tempo mostra o que se sabia até ali: o tempo que o `gaia` mediu, e os turnos e os
tokens lidos, por cada resposta do modelo. O custo dela e os tokens que ela escreveu são `unknown`, porque o Claude Code só os
informa no fim. Se o próprio `gaia` morreu, faltam os últimos segundos. Um total sem todos os custos ou todos os tokens avisa.

Ele também mostra para onde foram os tokens de cada etapa, inclusive em tarefas já registradas, e sem chamar o agente:

- **Quanto o contexto cresceu depois de cada turno.** É exato, pelo que o Claude Code informa em cada mensagem. Um turno é uma
  resposta do modelo. Se o contexto encolheu, a queda aparece.
- **Os cinco comandos que mais trouxeram tokens pra ele,** incluindo leituras de arquivo. É uma estimativa, porque o Claude Code
  não informa os tokens de cada ferramenta: o crescimento depois de um turno é dividido pelo tamanho de cada resposta, e inclui
  o que o agente escreveu. Comandos idênticos são somados, e só a primeira linha de cada um aparece. Leituras de partes
  diferentes de um arquivo são comandos diferentes, então o mesmo arquivo pode aparecer mais de uma vez.

Um agente iniciado pelo agente fica de fora: ele tem um contexto próprio. O que não dá pra saber, como o que veio depois do
último turno de uma etapa interrompida, aparece como `unknown`.

### Como foram os checks e o CI
O `gaia status <issue>` também mostra cada check de cada etapa, e cada espera pelo CI, com a hora no relógio deste computador:

```
  Check cargo fmt --check: passed, started 2026-12-31 10:02:11, duration 1 s, exit code 0
  Check cargo test --locked: failed, started 2026-12-31 10:02:12, duration 48 s, exit code 101
    Failed tests:
    - tests::says_hello

Wait for CI: started 2026-12-31 10:09:40, duration 3 min 20 s
```

Os nomes dos testes que falharam são lidos do que o `cargo test`, o Vitest e o Playwright imprimem. Se não dá pra ler, ou não todos, o
`gaia` diz `unknown`. O mesmo vale pra tudo que não foi registrado, como numa tarefa de antes de o `gaia` registrar isso, ou a duração de
uma espera pelo CI que foi cortada. Nada disso muda o resultado de um check nem vai pro GitHub. O
[runbook](docs/runbook.pt-BR.md#ver-como-foram-os-checks-e-o-ci) explica como ler.

### O que foi usado deste computador
O `gaia status <issue>` também mostra, por etapa, o tempo de CPU, o pico de memória e o disco de cada sandbox e do proxy dele, e
de todos juntos. Com eles dá pra ver se tarefas cabem lado a lado:

```
Sandboxes, all together: CPU 3 min 20 s, peak memory 2,310 MB, disk 1,204 MB
  - agent: CPU 2 min 5 s, peak memory 2,300 MB, disk 804 MB
  - agent-proxy: CPU 0.4 s, peak memory 12 MB, disk 0 MB
Each check:
  - cargo test --locked: CPU 41.2 s, peak memory 1,480 MB, disk 400 MB
Commands of the agent, with the peak memory of its whole sandbox while each one ran:
  - 48 s, 2,300 MB: Bash cargo test --locked
  - 37 of less than 10 s: not measured
```

A leitura é feita por fora, mais ou menos uma vez por segundo, então um pico mais curto pode escapar. O que não deu pra ler é
`unknown`, nunca zero, e `at least` marca um número que pode ser maior. Etapas de antes de o `gaia` medir isso também são
`unknown`. Os números ficam neste computador: nenhuma issue, pull request ou agente os recebe. O
[runbook](docs/runbook.pt-BR.md#ver-o-que-uma-tarefa-usou-deste-computador) explica como ler.

### Por quanto tempo os logs ficam
- **No fim de cada `gaia run`,** os logs de todas as execuções, menos as 20 mais recentes, são comprimidos com o `gzip` do sistema,
  sem perder nada. O `gaia status <issue>` mostra o mesmo com eles.
- **Nada apaga um log sozinho.** O `gaia clean` lista os que podem sair, em todos os projetos: mais de 3 anos depois do fim da
  execução, e só de tarefas concluídas ou canceladas. O `gaia clean --yes` apaga, sem volta.
- **O registro, as mudanças e as revisões ficam.** O que vinha de um log apagado aparece como `unknown`.

O [runbook](docs/runbook.pt-BR.md#logs-antigos) diz como ler um log comprimido.

### O que cada projeto usou num período
O `gaia report --since 2026-12-01 --until 2026-12-31` mostra, por projeto, o custo, o tempo, quanto as tarefas esperaram por
você, por que elas pararam e os pull requests delas. Sem datas, são os últimos 30 dias. Ele funciona de qualquer pasta e só lê o registro:

```
o/r: 9 step(s) of 3 task(s)
  Charged to an API key, about: US$ 0.75.
  Estimate at API prices, with a subscription: US$ 6.40. Without the cost of 1 step(s).
  Agent: 52 min 7 s, and unknown in 1 step(s). Checks: 11 min 30 s
  Waited for you: 1 d 2 h 10 min (1 still going on, counted until now)
    - question (contract): 1 d 2 h 10 min (1 still going on, counted until now)
  Stops:
    - question (contract): 2
    - usage: 1
  Pull requests: 1
    - https://github.com/o/r/pull/10 (merge: 3f2a9c1e7b5d4806a1c2e3f4b5d6a7c8e9f01234 at 2026-12-20T14:03:11Z)
```

Cobrança, estimativa e custo de origem desconhecida nunca são somados, e o que não foi registrado é `unknown`, nunca zero. Cada
parada tem o tipo que o `gaia status` mostra, e cada pull request o merge que o `gaia` registrou, ou `none seen`. Uma
espera por você vai de quando a tarefa parou até a sua última resposta que faltava, ou até a próxima execução que avançou. O
`gaia status <issue>` mostra cada uma de uma tarefa. Esperas de antes de o `gaia` registrar isso são `unknown`. O
[runbook](docs/runbook.pt-BR.md#ver-o-que-cada-projeto-usou-num-período) explica o que conta e o que cada motivo significa.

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
  confere de novo. As regras estão em `scripts/rules.sh`. O nome de uma ferramenta dentro de um caminho, como
  `.claude/settings.json` ou `CLAUDE.md`, não é atribuição; em um link ou domínio, continua sendo.
- **Antes do merge, rode `scripts/rules.sh merge <number>`.** No squash, o GitHub pode incluir coautores e gravar o e-mail
  da sua conta, e o CI só veria isso depois. Pra evitar, ligue "Keep my email addresses private" no GitHub e use o
  endereço `noreply` nos seus commits.
- **Os testes ficam longe do seu login.** O `tests/isolated/run.sh` roda cada um com uma pasta pessoal temporária. O `gh` e
  o Keychain são trocados, e um teste que os chame falha. O `git` recusa a rede, mas isso sozinho não faz o teste falhar.
- Código `unsafe` é proibido.

## Versões
```bash
scripts/version.sh install    # testa e compila o commit atual, confere, guarda e ativa
scripts/version.sh rollback   # reativa a versão anterior
scripts/version.sh list
```

Elas ficam em `~/.local/share/gaia/versions`, e o comando ativo é um link em `~/.local/bin/gaia`. Voltar de versão não
depende do `gaia`: funciona mesmo que a versão nova não abra.

Por enquanto, o CI testa só no Linux, porque as máquinas macOS do GitHub muitas vezes eram lentas demais. Por isso o
`install` roda os testes neste computador; se eles falharem, a versão atual continua em uso.

Cada `install` acrescenta uma linha a `~/.local/state/gaia/installs.log` com o tempo que levou, também quando falha. O
[runbook](docs/runbook.pt-BR.md#comparar-o-tempo-das-instalações) explica como ler.

## Configuração
[Esta página](docs/configuration.pt-BR.md) tem todas as opções, com o padrão e um exemplo para copiar.

- **O projeto,** em `gaia.toml`. Ele é lido da branch base, então uma tarefa não consegue mudar as próprias regras.
- **Você,** em `~/.config/gaia/`, fora deste repositório. Sem essa pasta, tudo funciona com padrões neutros.
  - **`config.toml`:** as suas opções, como o modelo, os limites e os domínios que você permite.
  - **`preferences.md`:** o que você já decidiu, qualquer que seja o projeto. O agente que planeja segue e não pergunta
    de novo.
  - **`golden-paths/`:** um arquivo por stack, como `rust.md`. O agente recebe só os que o projeto usa.

## Licença
[MIT](LICENSE-MIT) ou [Apache 2.0](LICENSE-APACHE), à sua escolha (`MIT OR Apache-2.0`).
