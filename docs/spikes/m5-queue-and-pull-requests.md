# Spike M5 — Fila, teto diário e pull request

Data: 2026-12-15 · Claude Code 2.1.346 · gh 2.105.0 · macOS 27.2.1

## Pergunta

1. Como saber que o limite de uso da conta foi atingido, e quando ele volta?
2. Três cards ao mesmo tempo, no mesmo repositório, interferem um no outro?
3. O que o `gh` faz sozinho que uma fábrica sem ninguém olhando não pode deixar?

## Limite de uso

Toda chamada ao Claude Code emite um evento `rate_limit_event`, com `status` (`allowed`, `allowed_warning` ou `rejected`), `resetsAt` e a janela a que se refere (5 horas ou 7 dias). Um resultado recusado traz `api_error_status` 429. O Gaia lê os dois e, na falta deles, o texto do erro.

**O que não foi visto:** uma recusa de verdade. O formato do evento foi observado com `status: allowed`; o caminho de recusa está coberto por teste com a resposta simulada. Sem o horário de volta, o worker espera 30 minutos e tenta de novo.

## Prova com cards reais

Um repositório privado de teste com o fixture, `max_parallel = 3` e três cards, um por caminho do routing:

| Card | Profundidade | Escolhida por | Custo | Tempo do run |
|---|---|---|---|---|
| `wrap` contar caracteres | `quick` | rótulo `bug` | US$ 0,24 | 46 s |
| Documentar os comandos no README | `quick` | só cita arquivos `.md` | US$ 0,19 | 41 s |
| `slugify_max` | `standard` | padrão | US$ 1,09 | 117 s |

- Viraram 3 PRs em 2 min 4 s, o tempo do mais longo. Cada um tem só os arquivos do próprio card, e o GitHub deu os três como mescláveis.
- As worktrees foram removidas depois da publicação, e o checkout ficou limpo.
- Com o teto diário reduzido para US$ 1,00, o quarto card não começou, e `gaia worker --until-empty` terminou com código 1.
- Depois de mesclar um PR e fechar outro, `gaia task sync` levou os cards para `done` e `rejected`.

Gasto real do M5, com os evals: cerca de US$ 2,10.

## O que mudou no Gaia por causa disso

| Observado | Decisão |
|---|---|
| Sem `--repo`, o `gh` de um fork abre o PR no projeto de origem | O endereço vem sempre do remoto em `land.remote` |
| O `gh` escreve dicas na saída de erro | Só a saída padrão é lida como resposta |
| `@nome` num texto de PR notifica quem tem esse nome no GitHub, e textos de código têm `@types/node` e decoradores | Um `@nome` solto vira código antes de publicar |
| O texto do PR dizia "the factory's commands pass" | A fase `/document` diz que são os checks do projeto |
| Dois cards com o mesmo título, iniciados juntos, achavam o mesmo nome livre | As worktrees são criadas uma de cada vez; o segundo ganha um número |
| Um run interrompido gasta e não chega a registrar | O custo sai do log do run, que é gravado a cada chamada, e o worker varre os do último dia ao iniciar |

## Limites conhecidos

- Um card que bate no limite de uso perde o que já tinha feito e recomeça do zero.
- O teto diário impede novos cards, mas os que estão rodando terminam: o excesso vai até `max_parallel` vezes o teto de um card.
- Cards em paralelo partem da mesma base. Se dois mexem no mesmo trecho, o segundo PR terá conflito, e resolver é com você.
