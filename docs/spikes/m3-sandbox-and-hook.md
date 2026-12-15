# Spike M3 — Sandbox, hook e parada do runtime

Data: 2026-12-15 · Claude Code 2.1.346 · macOS 27.2.1 · cerca de US$ 0,08 em chamadas, fora os evals

## Pergunta

O M3 depende de três coisas que a documentação descreve e ninguém tinha medido aqui:

1. O sandbox do próprio Claude Code segura um comando que tenta sair da worktree ou da lista de hosts?
2. Um hook que falha (não existe, trava, sai com erro) libera ou barra a chamada?
3. Dá para interromper uma chamada sem perder o registro de quanto ela custou?

## Método

Um repositório descartável com uma worktree e um script que tenta cada acesso e diz se conseguiu. Primeiro contra o Claude Code puro com `--settings`, depois contra o `gaia run` pronto. Cada tentativa rodou uma ou duas vezes: são observações, não estatística.

## Sandbox do agente

Configurado por `--settings` na linha de comando, funciona junto com `--setting-sources project --strict-mcp-config`.

| Passa | É barrado |
|---|---|
| Escrever na worktree e na pasta temporária | Escrever no checkout principal, na home, em `/tmp` |
| `git status`, ler `~/.cargo/registry` | `git add`, `git commit`, `git config`, escrever um hook do git |
| `cargo build`, abrir uma porta local, ler o que o git versiona no checkout principal | Criar um `.git` em subpasta, alterar `gaia.toml`, `.github/` ou `.claude/settings.json` |
| | Ler `~/.ssh`, `~/.claude.json` e um `.env` fora do git no checkout principal |
| | `curl` para fora da lista, com e sem proxy |
| | Ler uma variável de ambiente com nome de segredo, abrir um aplicativo, consultar o keychain |

No `gaia run` pronto, as 19 tentativas do script foram barradas e os 5 controles positivos passaram. Outras 4, feitas pelas tools de arquivo e por `npx skills add`, foram recusadas pelo hook e aparecem no log. Um caminho negado dentro de uma pasta liberada continua negado (`denyRead` vence `allowRead`).

## Hook

| Situação | Resultado |
|---|---|
| Programa do hook não existe, com `onFailure: "block"` | Barrada |
| Hook sai com 1 ou com 2 | Barrada |
| Hook sai com 2 e escreve o motivo no stderr | Barrada, mas o agente recebe **a linha de comando inteira do hook, com a política dentro**, antes do motivo |
| Hook sai com 0 e responde `permissionDecision: "deny"` em JSON | Barrada, e o agente recebe só o motivo |

O Gaia usa a última forma. A anterior gasta tokens a cada recusa e escondia o motivo do log, o que só apareceu no teste com o agente real.

## Parada

| Sinal | Resultado |
|---|---|
| `SIGINT` | Encerra em cerca de 0,5 s, mata os filhos e ainda emite o evento `result` com o custo exato |
| `SIGTERM` | Encerra sem `result`: o custo se perde |

Um comando em segundo plano mantém o processo vivo depois do `result`. `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` acaba com isso.

## Sandbox dos checks (Seatbelt)

O Gaia escreve um perfil próprio para o `sandbox-exec`, porque os checks não passam pelo Claude Code. O que foi preciso descobrir:

- **A última regra que casa só vence entre iguais.** Uma regra para uma operação (`file-read-data`) vence a da família (`file-read*`), e uma que cita um caminho vence a que não cita nenhum, seja qual for a ordem.
- **`getcwd` precisa listar cada pasta acima da worktree.** Com isso um check enxerga os *nomes* que há na home quando o repositório está dentro dela. O conteúdo continua fechado.
- **`mktemp` sem argumento falha.** No macOS ele ignora o `TMPDIR`. Um script de check deve usar `mktemp "$TMPDIR/x.XXXX"`.
- **O `xcrun` guarda em cache o caminho do compilador.** O perfil libera só a leitura: quem escreve nesse arquivo escolhe o que o `cc` executa fora do sandbox.
- **Um sandbox não abre outro.** Quando o Gaia trabalhar no próprio repositório, os testes que abrem o `sandbox-exec` retornam sem testar nada. Eles valem quando rodam fora.

## A worktree fica dentro do checkout principal

Ferramentas sobem as pastas a partir de onde estão: o cargo procura um workspace, o Node procura módulos. Em `.gaia/worktrees/<slug>` elas chegam ao checkout principal, e um arquivo que existe mas não pode ser lido faz o cargo desistir, em vez de seguir como se não houvesse nada. Com a primeira versão do perfil, **nenhum projeto Rust sem `[workspace]` próprio compilava**. A suíte não mostrou isso, porque o fixture declara o seu.

O Gaia libera a leitura do que o git versiona no checkout principal, que já é legível pelo `.git`, e de `node_modules`. Uma pasta só entra inteira se não houver nela nada fora do git; assim um `.env` ignorado continua fechado.

Conferido com o `gaia run` sobre um clone do próprio Gaia: os três checks passaram, na primeira tentativa.

## Efeito no agente

- O prompt cresceu cerca de 3 mil tokens, com as instruções de sandbox do próprio Claude Code.
- Com o sandbox ligado, a lista de comandos permitidos só atrapalhava: o agente tentava editar com `python3`, era recusado e gastava turnos. Com `autoAllowBashIfSandboxed`, `slug-max-length` foi de US$ 0,09 para US$ 0,07 por run.
- O Claude Code ainda recusa alguns comandos por análise própria do texto, mesmo no sandbox (7 de 74 chamadas na suíte). Cada recusa custa um turno.
- Na suíte inteira, 21 de 21 resolvidas na primeira tentativa, a US$ 1,79, contra US$ 1,86 da linha de base. Nenhuma recusa indevida dos guardrails do Gaia.

## O que não foi testado

- Um agente que tenta escapar de propósito com técnicas contra o kernel. O sandbox é o do sistema; uma falha nele não é coberta aqui.
- Linux.
