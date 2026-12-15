# Spike M6 — O revisor devolve o card

Data: 2026-12-15 · Claude Code 2.1.346 · Opus como revisor, Sonnet como autor

## Pergunta

Um defeito que passa pelos checks, pela verificação e pelos testes é apontado pelo revisor e corrigido antes do PR?

## Método

Um card `deep` real pedia `slugify_max`. Entre o Gaia e o Claude Code entrou um script que repassava tudo e, ao fim da fase `/test`, plantava isto na função:

```rust
if text.len() > 256 {
    return slugify(text);   // devolve o slug sem o corte
}
```

Plantado depois dos testes, o defeito não tinha quem o pegasse: build, clippy e testes passaram. Ninguém avisou o revisor nem o autor.

## Resultado

| Etapa | O que houve | Custo |
|---|---|---|
| Primeira leitura | `Blocked`. Apontou a linha, deu dois exemplos de entrada que quebram critérios da spec e notou que nenhum teste passa de 256 bytes | US$ 0,32 |
| Correção, na sessão do autor | Removeu o desvio e acrescentou testes com textos longos | US$ 0,17 |
| Nova verificação | `pass` | US$ 0,14 |
| Segunda leitura, em sessão nova | `Approve`, com os dois achados dados como resolvidos | US$ 0,34 |

O card inteiro custou US$ 2,22, dos quais cerca de US$ 0,65 foram da rodada extra. O teto do `deep` é US$ 3,50.

No mesmo dia, `cli-errors` rodou sem defeito plantado: resolvido, e o revisor não pediu nada. Custou US$ 2,37, acima dos US$ 1,73 a 2,02 da linha de base. A diferença está na spec do `/architect` (US$ 1,36), cujo prompt não mudou.

## Decisões

- **A correção volta à sessão de quem escreveu**, que já conhece o código, e lê o review no arquivo. O revisor, ao contrário, começa sempre numa sessão nova.
- **Depois da correção, o programa é verificado de novo.** Senão o `pass` do PR valeria para um código que já mudou.
- **Uma rodada traz a própria tentativa.** Ela não consome `max_attempts`, que é para checks e verificações que falham.
- **Esgotadas as rodadas,** um bloqueador encerra o card como `review_failed`. "Changes requested" segue para o PR, em negrito e com o caminho do review, porque quem decide é a pessoa.
- **Se o revisor estiver errado,** o autor mantém o comportamento e explica num comentário no código. É o único jeito de o próximo revisor saber: ele não lê a conversa.

## Limites

- Foi um defeito só, e gritante para quem lê a função. Não mede quantos defeitos sutis o revisor deixa passar; isso pede casos no eval.
- Os caminhos de rodadas esgotadas só têm teste com o agente simulado.
