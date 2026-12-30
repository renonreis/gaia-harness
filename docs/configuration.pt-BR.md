# Configuração

[English](configuration.md) · **Português (Brasil)**

## `gaia.toml`: o arquivo do projeto, na raiz do repositório
- `base = "develop"`: branch de onde o trabalho parte e para onde vai o pull request. Padrão: a branch padrão, que também é de onde esta opção é lida. `gaia run --base` vem primeiro.
- `language = "Portuguese"`: idioma dos commits e pull requests. Padrão: inglês.
- `checks = ["npm test"]`: comandos que precisam passar, em ordem. Padrão: formato, lint e testes com `cargo` em um projeto Rust; obrigatório em qualquer outro.
- `visual_checks = ["Visual regression"]`: nomes dos checks do CI que comparam imagens, como aparecem no pull request. Quando só eles falham, a tarefa espera a pessoa, com as imagens novas, as diferentes e os arquivos comparados, e o agente não tenta corrigir. Quando outra coisa falha junto, o agente recebe só os outros logs, e a correção não pode mudar uma imagem, a não ser que você tenha pedido outra coisa com `--instead`. Se um desses checks é pulado, nenhuma imagem foi comparada, então a tarefa também espera. Elas vêm do log do Playwright, como ele escreve; com outra ferramenta, ou sem o log, o `gaia` diz que não sabe. Eles precisam passar mesmo se o GitHub não os exigir; por isso, um nome que nunca aparece também faz a tarefa esperar. Padrão: nenhum.
- `allow_no_ci_checks = true`: diz que o projeto não tem CI, então um pull request sem nenhum check pode concluir a tarefa, depois de 7 consultas seguidas, cerca de 2 minutos, sem nenhum. Sem esta opção, a tarefa espera a pessoa depois de cerca de 30 minutos. Ela nunca dispensa um check que o GitHub exige, um de `visual_checks` ou um que apareça no pull request durante essas consultas, e um erro do GitHub nunca é tratado como projeto sem checks. Não use se o projeto tem CI: checks que demorem mais que isso pra aparecer não seriam esperados. Só vale pra tarefas novas, porque cada uma mantém as regras com que começou. Uma versão anterior do `gaia` recusa esta opção. Padrão: `false`.
- `domains = ["example.com"]`: domínios de que o agente precisa, além do modelo e dos pacotes (crates.io ou npm). Isto só pede: a tarefa para se a pessoa não tiver cada um deles em `allow_domains`. Padrão: nenhum.
- `sensitive = ["src/auth/"]`: pastas (terminadas em `/`) ou arquivos que tornam uma mudança de risco alto, além dos que já vêm no programa. Padrão: nenhum.
- `protected = ["scripts/"]`: pastas ou arquivos cujas mudanças esperam a pessoa antes de serem enviadas e são de risco alto, além dos que já vêm no programa. Padrão: nenhum.
- Limites, que só podem diminuir os da pessoa; um valor maior não tem efeito. Padrão: o limite da pessoa. `limits.minutes = 20`: tempo do agente, dos checks e da revisão, somando todas as tentativas. `limits.attempts = 2`: quantas vezes o código pode ser escrito antes de desistir; uma falha no CI ganha mais uma, e um achado grave da revisão também. `limits.lines = 200`: linhas adicionadas e removidas, contando os binários e sem contar os arquivos de lock.

## `config.toml`: o arquivo pessoal, em `~/.config/gaia/`
A mesma pasta pode ter `preferences.md` e `golden-paths/`, explicados no [README](../README.pt-BR.md#configuração).

- `model = "claude-opus-5-6"`: modelo que o agente usa. Padrão: o do exemplo.
- `effort = "high"`: quanto o modelo pensa, como na opção `--effort` do Claude Code. Padrão: `medium`.
- `contract_language = "Portuguese"`: idioma do contrato e das perguntas dele. Padrão: o idioma da issue.
- `ready_label = "approved"`: etiqueta que marca uma issue como pronta. Padrão: `ready`.
- `allow_domains = ["example.com"]`: domínios que um projeto pode usar, se pedir. Padrão: nenhum.
- `notify = ["notify-send", "gaia"]`: comando que recebe cada aviso como último argumento. Padrão: uma notificação no macOS, nada nos outros sistemas.
- `projects = ["/home/me/project"]`: caminhos completos das pastas cujas tarefas começadas e issues aprovadas o `gaia queue` pega. Padrão: nenhuma, e a fila não começa. Uma versão anterior do `gaia` recusa esta opção.
- `cpus = 4`: CPUs de cada sandbox, em projetos Rust e web, em número inteiro a partir de 1. Com mais do que o Docker tem, a tarefa para e diz quantas há. Padrão: o do exemplo. `GAIA_CPUS`, no ambiente, vem antes.
- `memory = "6g"`: memória de cada sandbox, em número inteiro acima de zero com `g` ou `m`. Com mais do que o Docker tem, a tarefa para e diz quanta há. Uma [segunda tarefa](runbook.pt-BR.md#duas-ao-mesmo-tempo) precisa de espaço pras duas. Padrão: o do exemplo. `GAIA_MEMORY`, no ambiente, vem antes.
- `cpus` e `memory` só valem neste arquivo, porque o computador é seu: o `gaia.toml` os recusa. Uma mudança vale pro próximo comando; um `gaia` em andamento, também a fila, mantém o que tinha quando começou. Uma versão anterior do `gaia` recusa as duas opções.
- Limites, para todos os projetos; estes podem passar do padrão. Em uma tarefa, `gaia run --minutes`, `--attempts` e `--lines` só podem diminuí-los; o `gaia queue` e o `gaia correct --apply` mantêm o que o último `gaia run` da tarefa diminuiu. `limits.minutes = 60`: tempo do agente, dos checks e da revisão, somando todas as tentativas. Se ele acabar antes do pull request, cada `gaia run` dá até 15 minutos a mais, ou 10 só pra revisão se é ela que faltou, ou menos com `--minutes`. Uma revisão precisa de 6 minutos pra começar: com um limite menor aqui ou no projeto, ela só roda nesse tempo extra, e com um `--minutes` abaixo de 6 ela não roda. Padrão: 30. `limits.attempts = 5`: quantas vezes o código pode ser escrito antes de desistir; uma falha no CI ganha mais uma, e um achado grave da revisão também. Padrão: 3. `limits.lines = 500`: linhas adicionadas e removidas, contando os binários e sem contar os arquivos de lock. Padrão: 400.
