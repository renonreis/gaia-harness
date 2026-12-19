# Gaia — plano de construção do harness

Fábrica autônoma de software: um card de tarefa entra, um Pull Request verificado sai para aprovação humana.
Inspirada no [Harnaissance](https://github.com/lucianodiisouza/harnaissance) e disciplinada pelo [JSM Engineering Workflow](https://github.com/JavaScript-Mastery-Pro/skills).

Data: 2026-12-14 · Status: M0 a M7b concluídos; M7c, sessão única, em andamento

Os achados do spike do M0 estão em [spikes/m0-headless-runtime.md](spikes/m0-headless-runtime.md) e já foram incorporados aos marcos abaixo, marcados com **(M0)**. Os do M2 estão marcados com **(M2)**. Os do M3, com **(M3)**, e o spike dele está em [spikes/m3-sandbox-and-hook.md](spikes/m3-sandbox-and-hook.md).

---

## 1. Decisões

| Tema | Decisão |
|---|---|
| Nome | `gaia`: binário `gaia`, config `gaia.toml`, estado em `.gaia/`, branches `gaia/<slug>` |
| Linguagem do orquestrador | Rust |
| Base de código | Escrita do zero neste repo. O Harnaissance (Apache-2.0/MIT) é referência de arquitetura, não base de código |
| Runtime do agente | O Gaia embrulha o Claude Code headless (`claude -p`) atrás de um trait `AgentRuntime`. Loop próprio em Rust é fase opcional (M9), decidida com dados dos evals |
| Autenticação | Login do Claude Code feito por você na máquina. O Gaia só inicia o binário e nunca lê credenciais |
| Entrada de tarefas | CLI + store local primeiro; painel web em fase posterior, lendo o mesmo store |
| JSM Skills | As 9 skills do repo público (MIT) vendorizadas num commit fixo, com aviso de licença, versionadas no repo |
| Modelos | Só Claude na primeira versão, atrás de uma interface que aceita outros provedores depois |
| Routing por fase | Opus para arquitetura e specs; Sonnet para desenvolvimento e verificação; Haiku para documentação e sync |
| Multiagente ("A2A") | Passagem de bastão mediada pelo orquestrador (specs, reviews em Markdown, `git diff`), sem protocolo de rede |
| MCP na v1 | Nenhum servidor obrigatório. Ferramentas nativas do runtime e `gh` para o PR |
| Git host | Só GitHub |
| Plataforma | macOS primeiro; Linux (`bwrap`) em fase posterior |
| Repo alvo | Repo fixture com testes como bancada; depois o próprio repo do Gaia (dogfooding) |
| Aterrissagem | Todo trabalho termina em PR para aprovação humana; nada é mergeado sozinho |
| Observabilidade | Spans OpenTelemetry → OTel Collector (com redação de segredos) → Langfuse self-hosted. JSONL local em `.gaia/runs/` sempre gravado |
| Suíte de evals | 20 a 30 casos reais congelados, ~70% treino / ~30% retidos. Origem: PRs rejeitados, falhas de CI e bugs reais do próprio projeto |
| Cadência do hillclimb | Por volume (a cada 20 tarefas concluídas) ou antes de release. Nunca por tarefa |
| Tetos de custo | Por card, conforme o perfil: `quick` US$ 1,00, `standard` US$ 2,00, `deep` US$ 3,50, fixados por medição **(M4)**; 20 turnos por chamada, 3 tentativas por card; US$ 20,00 por 24h com trava que pausa a fila |
| Painel | 3 conceitos prototipados no Paper antes de codar (seção 7). Stack: SPA React + Tailwind + shadcn/ui embutida no binário com `rust-embed` |

## 2. Ajustes confirmados

Quatro pontos das definições originais colidiam com outras decisões do plano. As resoluções abaixo foram confirmadas em 2026-12-14 e valem no lugar do texto original.

| # | Definição original | Conflito | Decisão final |
|---|---|---|---|
| A1 | Skills em `.gaia/skills/` | `.gaia/` é estado local fora do git (worktrees, runs, store). O Claude Code descobre skills em `.claude/skills/`, e o hillclimb precisa abrir PR alterando as skills | Skills ficam em **`.claude/skills/`**, versionadas |
| A2 | `/check` no Sonnet | `/develop` também é Sonnet, e o material pede revisor com modelo diferente do desenvolvedor | `/check verify` no Sonnet; **`/check review` no Opus** |
| A3 | 15 a 20 turnos e US$ 0,50 a 1,00 por tarefa | Esses tetos cabem num run de sessão única. Um card do Gaia passa por até 9 fases, duas delas no Opus; 20 turnos no card inteiro daria cerca de 3 por fase | **20 turnos por chamada ao runtime (uma fase)**; **US$ 1,00 por card** como valor inicial. Estouro de teto vira motivo de falha próprio no scorecard, e o valor é recalibrado com a linha de base de M2. Não medi se US$ 1,00 comporta um card `deep` |
| A4 | 20 a 30 casos, 30% retidos | Isso dá 6 a 9 casos retidos. Com 9 casos, um único caso mudando de resultado move a taxa em 11 pontos | Meta de **30 casos (21 treino / 9 retidos)**; cada rodada de eval repete os retidos 3 vezes para medir o ruído, e uma mudança só é aceita se o ganho passar desse ruído |

Também confirmados:

- **Trava de custo global:** soma os gastos a partir do store local do Gaia, não de Postgres/TimescaleDB nem dos traces no Langfuse. A trava não pode depender de um serviço opcional estar no ar.
- **Redação de segredos:** acontece no Gaia antes de gravar o JSONL e de emitir o span. O processador de redação do Collector fica como segunda camada; sozinho ele não protegeria o arquivo local.

- **Sem teto separado de tokens:** o de 50 a 100 mil é ambíguo com cache de prompt. O teto de custo cumpre esse papel.
- **Pré-requisito do M8:** pelo menos 20 casos reais congelados, colhidos do dogfooding a partir do M5.

Decidido depois do spike do M0, que mostrou o `/architect` no Opus custando US$ 0,49 sozinho:

- **O teto de custo passa a ser por perfil**, não um valor único. Um card `deep` roda duas fases no Opus e um `quick` nenhuma.
- **Os valores continuam US$ 1,00 até o M2.** Duas amostras não bastam para fixar número, e antes do M4 não existe card com várias fases.
- **A calibração do M2 roda com teto de medição alto (US$ 5,00).** Com o teto de produção, os cards caros morreriam no teto e a medida seria o teto, não o custo.
- **Depois da medição**, cada perfil fica perto do percentil 90 observado, com margem.

Corrigido no M2: **a medição por perfil só é possível no fim do M4.** Sem o motor de fases, uma tarefa marcada `deep` roda a mesma sessão única de uma `quick`; a diferença de custo medida é de dificuldade, não de perfil. Os tetos continuam em US$ 1,00 e a calibração se repete quando os perfis existirem, com o mesmo comando e o mesmo teto de medição.

Feito no M4: 21 runs, US$ 16,22. A conta de cada teto está em `docs/spikes/m4-workflow-phases.md`.

Decidido em 2026-12-16, depois do estudo das skills e das fases:

- **Saem as skills JSM, as fases, a troca de modelo por fase e o revisor em outro modelo.** Um card é uma sessão do Claude Code, num modelo só. Isto substitui, no M7c, as linhas "JSM Skills", "Routing por fase" e "Multiagente" da seção 1 e o ajuste A2.
- **A correção fica na mesma sessão.** Quando os checks falham, só os erros voltam, com `--resume`. O contexto continua no cache e não se paga de novo.
- **A spec vira uma lista de critérios de aceite** que o agente escreve no começo da sessão, com um teste para cada critério. Não há fase nem modelo próprio para ela.
- **Sai a aprovação da spec antes de codar** (M7b). Fica a parada que espera a resposta da pessoa a um card que falhou ou a um PR que precisa mudar.
- **As etapas ficam só como protocolo.** O Gaia deduz se o agente está lendo, codando, escrevendo testes ou verificando pelas chamadas de ferramenta que já recebe (`stream-json` e `gaia hook`). O modelo não gasta token anunciando.
- **O revisor em outro modelo sai de vez.** Reavaliar depois se ele volta, talvez opcional conforme a complexidade da feature.
- **Fica o que o Gaia confere por código:** worktree, sandbox, hook, os checks do repositório fora do agente, os tetos de custo, a fila, o painel e o merge pela pessoa.

Os dados que levaram a isso:

- **Suíte `textkit`:** 21 de 21 casos resolvidos sem fases (US$ 1,86) e com fases (US$ 16,22). A suíte é fácil e não separa os dois, mas mostra o custo.
- **Piloto do estudo, num caso difícil deste repositório** (`task-backlog`, um card `standard`, uma execução de cada forma). As quatro resolveram na primeira tentativa:

  | Forma | Custo | Tempo |
  |---|---|---|
  | Sessão única, Sonnet | US$ 0,60 | 3 min 39 s |
  | Fases + skills JSM | US$ 1,88 | 6 min 45 s |
  | Fases + contrato curto no lugar das skills | US$ 1,58 | 5 min 56 s |
  | Fases sem skill | US$ 1,54 | 9 min 19 s |

- **Revisão cega das quatro soluções:** nenhum defeito em nenhuma. As fases sem skill e com contrato curto ficaram empatadas em primeiro, pelos testes mais amplos; as skills JSM, em terceiro; a sessão única, em quarto, com testes mais rasos e uma refatoração sem teste. As fases compraram profundidade de teste, não acerto, e o texto das skills não comprou nada.
- **Onde vai o custo das fases:** cerca de 64% é gravar contexto no cache. Cada fase abre uma sessão nova, e o cache não passa de uma sessão para outra nem de um modelo para outro.
- **Limite do dado:** é um caso, uma execução por forma. O estudo completo e a regra de decisão estão no branch `study/skills-ablation`, que não foi mesclado. A rodada completa, de US$ 80 a 160, não foi feita.

## 3. O que o Harnaissance faz hoje e o que o Gaia acrescenta

| Componente | Harnaissance (README) | Gaia |
|---|---|---|
| Loop do agente | Não tem loop próprio: roda `claude -p --output-format json` | Igual no início; loop próprio opcional em M9 |
| Worktree por tarefa | `.harn/worktrees/`, branch `harn/<slug>` | Igual, com nomes `gaia` |
| Context pack | Arquivo de regras + mapa do repo (`index.md`, teto de 32 KiB) + arquivos citados | Igual |
| Verificação | `checks` do `harn.toml`, erros comprimidos, retoma a mesma sessão, `max_attempts = 3` | Igual |
| Sandbox | Sandbox do próprio Claude Code via `--settings` | Igual para o agente; sandbox próprio para os `checks` |
| Guardrails de tool | `allowed_tools`, deny list, aprovador opcional | Hook de decisão próprio (PDP/PEP) |
| Guardrails de entrada e saída | Não descritos | **Novo** |
| Papéis | planner e reviewer embutidos, perfis por `[agents.*]` | Fases do JSM com propriedade de arquivos imposta |
| Metodologia por fase (JSM) | Não tem | **Novo** |
| Observabilidade | Log JSONL por run (tokens, custo, tools, turnos) | JSONL + OpenTelemetry → Langfuse |
| Evals | `harn eval` com suíte versionada | Igual + LLM-as-a-Judge + scorecard + casos retidos |
| Meta-loop (hillclimb) | Não tem | **Novo** |
| Painel | `harn serve` + `web/`, Kanban com 6 colunas | Fase M7, após as 3 propostas |
| Routing de modelo | Manual, por perfil | Regras por tipo de tarefa e por fase |

## 4. Arquitetura

**(M7c)** As fases, os perfis de profundidade e o routing por fase desta seção descrevem o Gaia até o M7b. O M7c os troca por uma sessão única (seção 2, "Decidido em 2026-12-16").

### Camadas

```text
┌──────────────────────────────────────────────────────────────────────┐
│ 1. ORQUESTRAÇÃO (gaia)                                               │
│    fila, dispatcher, worktrees, context pack, verificação, PR,       │
│    guardrails de entrada/saída, orçamento, telemetria, evals, painel │
├──────────────────────────────────────────────────────────────────────┤
│ 2. PROCESSO (JSM Skills em .claude/skills/)                          │
│    motor de fases, critérios de aceite numerados, file ownership     │
├──────────────────────────────────────────────────────────────────────┤
│ 3. EXECUÇÃO (trait AgentRuntime)                                     │
│    adapter 1: Claude Code headless · adapter 2 (M9): loop próprio    │
│    guardrails de tool (hook PDP/PEP), sandbox                        │
├──────────────────────────────────────────────────────────────────────┤
│ 4. MODELOS                                                           │
│    routing Opus / Sonnet / Haiku; interface aberta a outros          │
└──────────────────────────────────────────────────────────────────────┘
```

### Ciclo de vida de um card

```text
[ gaia task add ]
      │
      ▼
 1. Entrada      guardrails de entrada → routing (modelo + profundidade)
      │
      ▼
 2. Workspace    worktree .gaia/worktrees/<slug> → repo map → context pack
      │
      ▼
 3. Planejar     /scope (se amplo) → /audit → /architect   → docs/specs/ com ACs
      │
      ▼
 4. Construir    /develop        (hook de tools + sandbox ativos)
      │
      ▼
 5. Verificar    guardrails de saída → checks do gaia.toml → /check verify
      │              └─[falhou]→ erros comprimidos → /debug → tenta de novo (até 3)
      │ [passou]
      ▼
 6. Consolidar   /test (spec Proposed → Accepted)
      │
      ▼
 7. Revisar      /check review em contexto limpo e outro modelo → docs/reviews/
      │              └─[pediu mudança]→ volta a 4 (até max_rounds)
      ▼
 8. Documentar   /document (corpo do PR, CHANGELOG) → /sync (AGENTS.md, specs)
      │
      ▼
[ PR aberto para aprovação humana ]      telemetria e orçamento correm em paralelo
```

Cada fase roda numa **sessão nova** do runtime. O que passa de uma fase para a outra são arquivos no repo (`docs/specs/`, `docs/reviews/`, `AGENTS.md`), não histórico de chat. A exceção é o loop de correção, que retoma a sessão do `/develop`.

**(M4)** Os checks rodam antes do `/check verify`, logo depois de cada mudança de código, e não depois dele: não vale pagar um agente para assistir a um build quebrado. Cada fase que muda algo termina num commit próprio na branch da tarefa, e o diff de uma fase é o que difere do commit anterior.

### Profundidade do workflow

| Perfil | Fases | Quando |
|---|---|---|
| `quick` | develop → checks → check verify → document | ajuste pequeno, docs, refactor local |
| `standard` | architect → develop → checks → verify → test → document | feature comum |
| `deep` | todas, com review em outro modelo e sync | mudança de arquitetura ou alta criticidade |

**(M4)** No `deep`, o `/scope` só roda se o repositório já tem `docs/scope/`, e o `/audit` só se falta o `AGENTS.md`. Um card não é motivo para criar um escopo de produto nem para reescrever regras curadas.

**(M4)** Correspondência com os tiers do JSM, que dizem às skills quanto processo a tarefa merece: `quick` = Alpha, `standard` = Beta, `deep` = GA. `Prototype` não é usado: ele dispensa a verificação separada, e o Gaia sempre verifica. A conferência da spec por outro modelo, que o JSM recomenda também no Beta, fica só no `deep`, por custo.

### Routing de modelo por fase

| Fase | Modelo | Motivo |
|---|---|---|
| `/scope`, `/architect` | Opus | planejamento e specs pedem raciocínio pesado |
| `/develop`, `/check verify`, `/audit`, `/debug`, `/test` | Sonnet | leem e escrevem código; equilíbrio entre precisão e custo |
| `/check review` | Opus | o revisor usa modelo diferente do desenvolvedor (ajuste A2) |
| `/document`, `/sync` | Haiku | leitura de diffs e texto; rápido e barato |

### Guardrails e orçamento

| Guardrail | Onde roda | O que faz |
|---|---|---|
| Entrada | Orquestrador, antes de chamar o runtime | varre segredos no texto do card, heurísticas de prompt injection, política de uso |
| Tool (PEP) | Hook de pré-execução do runtime chamando `gaia hook` | consulta a política (PDP): deny list, caminhos fora da worktree, arquivos protegidos, dono do arquivo na fase atual |
| Sandbox | Runtime (agente) e Gaia (checks) | escrita só na worktree e caches; rede só em hosts permitidos |
| Saída | Orquestrador, sobre o `git diff` de cada fase | segredos, arquivos protegidos, **file ownership**: o diff da fase só pode tocar os globs da skill |

Orçamento em três níveis:

| Nível | Limite | O que acontece ao estourar |
|---|---|---|
| Chamada (uma fase) | 20 turnos, 45 min, 10 min sem saída | a chamada é encerrada; a fase falha. **(M3)** Turnos: o run segue para os checks, porque o trabalho pode estar pronto |
| Card | US$ 1,00, 2,00 ou 3,50 conforme o perfil, somando todas as fases; 3 tentativas | card vai para Failed com motivo `budget_exceeded` |
| Fábrica | US$ 20,00 em janela de 24h | a fila pausa; cards em execução terminam. Excesso máximo: `max_parallel` × teto do card. **(M5)** `gaia run` e `gaia eval` contam para o teto, mas só a fila para nele |

Limite conhecido do runtime embrulhado: a validação de schema dos argumentos de tool e a compactação do histórico são feitas pelo Claude Code, não pelo Gaia. O Gaia controla o que entra (context pack), o que é permitido (hook) e o que sai (diff).

### Observabilidade

```text
gaia ──(redação)──┬──> .gaia/runs/*.jsonl          sempre; fonte do eval e do hillclimb
                  └──> OTLP ──> OTel Collector ──> Langfuse     opcional; visualização
                                 (2ª redação)
```

- Spans em árvore: run → fase → chamada ao modelo → tool, com os atributos semânticos de GenAI (`gen_ai.operation.name`, `gen_ai.request.model`, `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens`).
- **(M2)** Os spans são montados a partir do JSONL, depois do run. Assim nada chega ao Collector sem passar pela redação, e um run antigo pode ser enviado de novo.
- **(M2)** Custo e tokens de saída ficam no span da fase, não no de cada chamada ao modelo: o Claude Code só informa o total exato da fase.
- **(M2)** O envio é OTLP por HTTP (porta 4318), não gRPC. O Langfuse descarta modelo, uso e custo de spans marcados `invoke_agent`, então o span da fase vai sem `gen_ai.operation.name`.
- Notas dos graders e do judge são anexadas ao trace do run.
- Langfuse e Collector sobem por um Docker Compose em `packaging/`. Sem eles o Gaia funciona igual, só com o JSONL.

### Esboço do `gaia.toml`

```toml
checks = ["cargo build", "cargo clippy -- -D warnings", "cargo test"]
fixes = ["cargo fmt"]
max_attempts = 3

[budget]
# por card, somando as fases; um número só vale para os três perfis
max_cost_usd = { quick = 1.00, standard = 2.00, deep = 3.50 }
max_turns = 20               # por chamada ao runtime
# o teto de 24h (US$ 20) é global e fica em ~/.gaia/config.toml

[agent]
runtime = "claude-cli"
sandbox = true
timeout_minutes = 45
idle_minutes = 10

[routing]
default_depth = "standard"
# [[routing.rules]] (M5): labels, paths, only_paths, min_words, max_words → depth
[routing.models]
scope = "opus"
audit = "sonnet"
architect = "opus"
develop = "sonnet"
check_verify = "sonnet"
check_review = "opus"
debug = "sonnet"
test = "sonnet"
document = "haiku"
sync = "haiku"

[guard]
protected = ["gaia.toml", ".github/**", "evals/**"]

[sandbox]                    # (M3) vazio por padrão: sem rede, home fechada
allow_read = []
allow_write = []
allow_hosts = []
web_search = false           # (M4) true abre a busca para /scope e /architect

[review]
enabled = true
max_rounds = 1

[telemetry]
otlp_endpoint = "http://127.0.0.1:4318"   # vazio desliga; o JSONL é sempre gravado

[hillclimb]
every_completed_tasks = 20
stable_rounds = 2

[queue]
max_parallel = 2             # (M5)

[land]
mode = "pr"
remote = "origin"            # (M5)
base = "main"                # (M5)
language = "en"              # (M5) descrição do PR: "en" ou "pt"; título sempre em inglês
```

### Estrutura do repo

```text
gaia/
├── src/                 # um crate no início; vira workspace quando os módulos pesarem
│   ├── cli/             # gaia run | task | eval | index | hook | serve | hillclimb
│   ├── orchestrator/    # ciclo de vida, motor de fases, fila, dispatcher, orçamento
│   ├── runtime/         # trait AgentRuntime + adapter claude-cli
│   ├── workspace/       # worktrees, repo map, context pack
│   ├── guard/           # entrada, política de tools, saída, sandbox, redação
│   ├── verify/          # checks e compressor de erros
│   ├── observe/         # run log, OpenTelemetry, scorecard
│   └── eval/            # suíte, graders determinísticos, judge
├── web/                 # SPA do painel (M7), embutida no binário
├── .claude/skills/      # JSM vendorizadas
├── evals/train/  evals/heldout/
├── fixtures/            # repo de bancada
├── packaging/           # Docker Compose: OTel Collector + Langfuse
├── docs/specs/  docs/reviews/
├── AGENTS.md  gaia.toml  CHANGELOG.md
```

## 5. Marcos

Cada marco termina com algo que roda. Evals entram cedo (M2) para que tudo depois seja medido contra uma base.

### M0 — Fundação
- `git init`, crate Rust, CI (`fmt`, `clippy -D warnings`, `test`), `AGENTS.md`, `gaia.toml` inicial.
- Repo fixture com testes e 5 a 8 tarefas de dificuldade conhecida.
- Vendorizar as skills do JSM num commit fixo, com licença.
- **Spike:** confirmar no Claude Code headless como invocar uma skill por fase, como retomar sessão e como impor teto de turnos e de custo por chamada. O resultado define o motor de fases (M4) e o supervisor de orçamento (M3).
- **Pronto quando:** CI verde e o spike documentado em `docs/spikes/` (`docs/specs/` pertence ao `/architect`, com numeração e modelo próprios).
- **Estado:** feito, com 7 tarefas no fixture e um teste que prova que cada uma falha antes da solução de referência e passa depois. Os checks passam localmente; o workflow de CI ainda não rodou no GitHub.

### M1 — Fatia vertical: `gaia run "tarefa"`
- Worktree e branch isoladas; `gaia index` gera o repo map (hash incremental, símbolos, teto de tamanho).
- Context pack: regras + mapa + arquivos citados.
- Adapter `claude-cli` atrás do trait `AgentRuntime`.
- **(M0)** A chamada ao runtime é isolada da máquina: `--setting-sources project --strict-mcp-config` e sem as variáveis `CLAUDE*` do processo pai. Sem isso a sessão herda plugins, MCPs e hooks do usuário.
- **(M0)** O Gaia soma o custo chamada a chamada (`total_cost_usd` é por chamada) e lê o stream de eventos (`stream-json`) para o log.
- Checks do `gaia.toml`, compressor de erros, loop de correção retomando a sessão, commit por passo verificado.
- Log JSONL por run em `.gaia/runs/` (tentativas, tokens, custo, tools, turnos), já com redação de segredos.
- **Pronto quando:** 3 tarefas do fixture passam ponta a ponta e uma tarefa com teste quebrado de propósito é corrigida dentro de 3 tentativas.
- **Estado:** feito. Quatro tarefas do fixture passaram com o runtime real e nos testes de aceite, todas na primeira tentativa, entre US$ 0,06 e US$ 0,11 cada. A tarefa com o teste quebrado de propósito está entre elas. A retomada de sessão foi exercitada à parte, com teto de 1 turno por chamada: 3 tentativas na mesma sessão até passar.
- **O que ficou de fora, de propósito:** o `gaia run` do M1 manda a tarefa em texto puro, sem skill do JSM; as skills entram com o motor de fases (M4). O agente roda sem sandbox e sem hook (M3): as chaves `agent.sandbox`, `agent.timeout_minutes`, `agent.idle_minutes` e `guard.protected` já existem no `gaia.toml`, mas ainda não têm efeito.

### M2 — Evals e observabilidade
- `gaia eval`: suíte versionada (revisão base + tarefa + checks), relatório de tentativas, tokens e custo por caso.
- Graders determinísticos: compilou, testes passaram, não tocou arquivo protegido.
- Spans OpenTelemetry com atributos GenAI; Docker Compose do Collector (com processador de redação) e do Langfuse.
- Scorecard v0: taxa de sucesso na primeira tentativa, custo médio por tarefa resolvida, tempo de ciclo, estouros de teto.
- **Calibração:** custo e turnos reais por fase e por perfil, medidos com teto de US$ 5,00 por card para que nenhum run seja cortado. O resultado fixa o teto de cada perfil.
- **Pronto quando:** existe linha de base registrada, `gaia eval` falha o CI em regressão, e um run aparece no Langfuse com a árvore completa e sem segredo plantado visível.
- **Estado:** feito, com uma ressalva no CI.
  - **Linha de base:** as 7 tarefas do fixture, 3 vezes cada, com Sonnet. 21 de 21 resolvidas na primeira tentativa, US$ 1,86 no total. Por run: mediana de US$ 0,09, p90 de US$ 0,12, máximo de US$ 0,15. Nenhum run passou de 15 turnos.
  - **Ruído medido:** o custo de uma rodada inteira variou 5%; o de um run isolado ficou até 19% acima da média do caso. A tolerância de custo é de 25%.
  - **Langfuse:** os 21 runs aparecem com a árvore completa e o mesmo custo total do relatório. Segredos plantados foram barrados nas duas camadas, testadas em separado.
  - **Ressalva:** `gaia eval` termina com código 1 em regressão, e o CI testa isso com um `claude` simulado. O CI ainda não roda o eval de verdade: isso exige uma chave de API paga nos segredos do GitHub e uma mudança em `.github/`, que é caminho protegido.
- **O que a linha de base não mostra:** com 100% de acerto, a suíte acusa piora, mas não consegue mostrar melhora de qualidade, só de custo e de tempo. Para o hillclimb (M8) ela precisa de casos mais difíceis, que virão do dogfooding.

### M3 — Guardrails, sandbox e orçamento
- Guardrails de entrada e de saída; `gaia hook` como ponto de decisão das tools.
- Sandbox no macOS para o agente e para os checks; trait `SandboxEnforcer` pronto para o `bwrap`.
- Supervisor de orçamento: turnos, timeout e ociosidade por chamada; custo por card, com um teto para cada perfil.
- **(M0)** A allowlist de tools não serve de guardrail: as skills do JSM declaram `allowed-tools: Bash`, o que libera qualquer comando enquanto a skill roda. O hook e o sandbox são a única barreira.
- **(M0)** A política do hook nega por padrão `npx skills add` e `npx skills find`, que as skills usam para instalar ferramentas de terceiros.
- **(M0)** O sandbox permite leitura do diretório das skills, que fica fora da worktree.
- **(M0)** `--max-budget-usd` estoura por pelo menos um turno e `--max-turns` não está documentado no `--help`: o supervisor passa o saldo com margem e conta turnos no stream como plano B.
- **Pronto quando:** testes adversariais passam: escrita fora da worktree, rede fora da lista, segredo plantado no diff, injeção no texto do card e um card que estoura o teto são todos barrados e aparecem no log.
- **Estado:** feito, com uma ressalva no CI.
  - **Os cinco casos do critério** são barrados, com teste automático para cada um, e cada um deixa seu registro no log. Com o agente real, as 19 tentativas de um script adversarial e as 4 feitas por tools foram barradas, e o `gaia run` concluiu uma tarefa num clone do próprio Gaia; o estouro de teto e o Ctrl-C também foram exercitados com ele.
  - **Sem perda de qualidade:** a suíte ficou em 21 de 21 na primeira tentativa, a US$ 1,79 (US$ 1,86 na linha de base). A linha de base não muda.
  - **Ressalva:** os testes do sandbox só rodam no macOS, e o CI é Linux. Incluir um job de macOS é mudança em `.github/`, caminho protegido.
- **(M3)** Saída verificada duas vezes: antes dos checks e depois deles, porque os checks executam código do agente e o que eles deixam na worktree também seria commitado.
- **(M3)** O git do próprio Gaia roda fora do sandbox. Por isso ele nunca executa hooks do repositório, e nem o agente nem os checks podem criar um `.git` dentro da worktree: as configurações de um repositório aninhado fariam o git executar comandos.
- **(M3)** O que o sandbox não cobre: um host liberado recebe qualquer coisa que o check consiga ler; serviços que escutam em `localhost` ficam acessíveis; e as heurísticas de injeção pegam só a tentativa descuidada. A contenção é o sandbox, não a heurística.
- **O que ficou de fora, de propósito:** o teto por perfil espera os perfis (M4). Busca na web é recusada: o `/scope` e o `/architect` a usam, e o M4 decide como abri-la.

### M4 — Workflow JSM por fase
- Motor de fases com os três perfis de profundidade; sessão nova por fase; modelo por fase conforme `[routing.models]`.
- File ownership imposto pelo diff de cada fase.
- Fio dos critérios de aceite: `/architect` numera, `/develop` e `/check verify` referenciam, `/test` aceita a spec.
- `/debug` ligado ao loop de correção.
- **(M0)** As skills chegam ao repo alvo por `--plugin-dir`, com o prefixo `jsm:`. O fixture não tem `.claude/skills/`.
- **(M0)** Preâmbulo de fábrica em toda fase: ninguém responde, siga a opção que a skill recomenda e registre em `Assumptions`. Sem ele o `/architect` termina com perguntas e não escreve a spec.
- **(M0)** Pós-condição verificada pelo Gaia em cada fase (arquivo de spec criado, diff presente, review escrito). O `success` do runtime não basta: no spike ele veio mesmo sem a spec.
- **(M0)** Mapeamento explícito entre os perfis do Gaia (`quick`, `standard`, `deep`) e os tiers do JSM (`Prototype`, `Alpha`, `Beta`, `GA`).
- **(M2)** Calibração por perfil: `gaia eval --max-cost-usd 5 --repeat 3` com os três perfis rodando de verdade. O resultado fixa o teto de cada um.
- **Pronto quando:** um card `standard` no fixture deixa spec, código, testes e status `Accepted`, uma violação de ownership forçada é rejeitada e cada perfil tem teto fixado por medição.
- **Estado:** feito.
  - **O critério:** os 9 runs `standard` da suíte deixaram spec, código, testes e status `Accepted`. O agente real tentou escrever num arquivo de outra fase e foi recusado; o que escapa do hook é desfeito no diff, com teste automático. Os tetos vieram da medição.
  - **Suíte:** 21 de 21 resolvidas, 20 na primeira tentativa. A linha de base foi regravada: um card agora faz de 3 a 7 fases, e o custo médio foi de US$ 0,09 para US$ 0,77.
  - **O que isso não mostra:** a suíte já era 100% resolvida antes. As fases trazem spec, testes por critério, review e texto do PR, mas o ganho de qualidade no código não foi medido.
- **(M4)** Ajustes ao plano: os checks rodam antes do `/check verify`; `/scope` e `/audit` são condicionais; quem move o status da spec é o Gaia, porque só ele sabe se os checks passaram; as tentativas são contadas no card inteiro, não por fase.
- **(M4)** Um arquivo que a pessoa cita no card pode ser alterado ou criado pelas fases de código, mesmo que tenha outro dono. Arquivos protegidos continuam fechados.
- **(M4)** Busca na web: desligada por padrão; `sandbox.web_search = true` a abre só para `/scope` e `/architect`. O que se busca sai da máquina, e o que volta foi escrito por qualquer um.
- **O que ficou de fora, de propósito:** o veredito do `/check review` é registrado, mas não devolve o card ao `/develop`; isso é do M6. O texto do PR fica em `.gaia/runs/<id>.pr.md` à espera do M5.

### M5 — Fila, routing e PR
- Store local (SQLite em `.gaia/`), `gaia task add | list | show | retry`, worker com `max_parallel`.
- Routing por regras (rótulo, tamanho, caminhos) → profundidade do workflow.
- `land = "pr"`: push da branch e PR via `gh`; card acompanha o estado do PR.
- Razão de gastos no store local e trava de 24h que pausa a fila.
- Tratamento de limite de uso do runtime: card volta à fila e o worker espera.
- **Pronto quando:** 3 cards em paralelo viram 3 PRs sem interferência entre worktrees, e a fila pausa ao atingir um teto diário reduzido para o teste. A partir daqui o Gaia abre PRs no próprio repo.
- **Estado:** feito. Detalhes em [spikes/m5-queue-and-pull-requests.md](spikes/m5-queue-and-pull-requests.md).
  - **O critério:** num repositório privado de teste, 3 cards reais em paralelo viraram 3 PRs em 2 min 4 s, cada um só com o próprio trabalho, por US$ 1,52. Com o teto reduzido para US$ 1,00, o card seguinte não começou.
  - **Ressalva:** o limite de uso da conta nunca foi atingido de verdade; esse caminho só tem teste com a resposta simulada.
- **(M5)** A fila é do repositório (`.gaia/gaia.db`); o teto e a razão de gastos são da máquina (`~/.gaia/`), porque a conta é uma só.
- **(M5)** Um card que passou é salvo antes de publicar. Se o PR não abre, `gaia task retry` só publica; não paga pelo trabalho de novo.
- **(M5)** Os cards partem do último commit da base no remoto, não do seu checkout.
- **(M5)** Dois cards seguidos que falham por um motivo que não é deles, como login expirado, param o worker.
- **(M5)** Um card é avaliado pelo guardrail de entrada ao ser criado, enquanto quem o escreveu está ali. Um segredo nunca chega ao store.
- **O que ficou de fora, de propósito:** ler comentários de um PR e voltar ao trabalho. Um PR fechado sem merge leva o card a `rejected`, e `retry` recomeça do zero.

### M6 — Revisão multiagente e documentação
- Revisor em contexto limpo e modelo diferente: lê o `git diff` contra `AGENTS.md`, escreve só em `docs/reviews/`.
- Pedido de mudança volta ao `/develop` na mesma branch, até `max_rounds`.
- `/document` gera corpo do PR e `CHANGELOG.md`; `/sync` reconcilia `AGENTS.md` e specs.
- **Pronto quando:** um defeito plantado no fixture é apontado pelo revisor e corrigido antes do PR.
- **Estado:** feito. Detalhes em [spikes/m6-review-loop.md](spikes/m6-review-loop.md).
  - **O critério:** num card real, um defeito plantado depois dos testes passou por todos os checks, o revisor o marcou como bloqueador, o autor o corrigiu com testes novos e a segunda leitura aprovou. Custo do card: US$ 2,22.
  - **Ressalva:** foi um defeito só. Quantos defeitos sutis o revisor deixa passar não foi medido.
- **(M6)** Depois da correção, o `/check verify` roda de novo. Esgotadas as rodadas, um bloqueador encerra o card (`review_failed`), e mudanças pedidas seguem para o PR com o veredito em destaque.
- **(M6)** `/document` e `/sync` já faziam a parte deles desde o M4. O review continua só no `deep`.

### M7 — Painel
- 3 conceitos prototipados no Paper (seção 7) → você escolhe → implementação.
- SPA React + Tailwind + shadcn/ui em `web/`, embutida no binário com `rust-embed`. Node só é necessário para compilar, não para rodar.
- `gaia serve`: API local sobre o mesmo store. Sem autenticação, só aceita bind em loopback.
- **O painel roda o worker** (decidido em 2026-12-16). O `gaia serve` sobe um worker ao lado, e o Release é o início do card: não há botão de Start nem de Pause. Se um `gaia worker` já está rodando no repositório, a trava dele vale e o painel só mostra. O primeiro Ctrl-C, no painel e no worker, deixa terminar os cards que estão rodando e não começa outro; o segundo para na hora, porque um card cortado recomeça do zero até o M7b. `gaia task hold` devolve ao backlog um card que espera na fila e ainda não começou; no painel essa ação ainda não tem lugar desenhado.
- As colunas do quadro são Backlog, Queue, Needs you, Running, Review e Done, nessa ordem e com esses nomes na interface (`docs/decisions.md`, "Colunas do quadro"). Elas pedem duas mudanças no motor:
  - **Estado Backlog:** um card anotado que só vai para a fila quando a pessoa o libera. Hoje `gaia task add` já o põe na fila. Exige migrar o banco da versão anterior, sem perder os cards que existem.
  - **Etapa atual:** o painel sabe em que fase está cada card em execução.
- **Pronto quando:** dá para criar, enfileirar, acompanhar ao vivo e abrir o PR de um card só pelo painel, a partir de um único executável.
- **Estado:** feito, em 2026-12-16. A prova foi neste repositório, com o Claude Code de verdade: um card liberado pelo painel passou pelas fases e abriu o PR #10, que foi mesclado e levou o card a Done; outro, cujo PR #9 foi fechado sem merge, foi a Done como fechado. A identidade do painel e as escolhas que o código fez estão em `docs/decisions.md`; o shadcn/ui ficou de fora, como decidido lá. O refino fica para depois do uso com cards de verdade: os itens [confirmar] que já estão no código valem como padrão, e o resto, como os detalhes das animações e o lugar do `hold` e dos cards removidos, espera (`docs/decisions.md`, "O refino adiado").

### M7b — Parar e esperar a pessoa
- Um card que para guarda a sessão, a worktree e o motivo, e continua dali quando a pessoa responde. Hoje `gaia task retry` recomeça do zero.
- Duas paradas usam isso: a aprovação da spec nos cards `deep`, depois do `/architect`, e a resposta a um card que falhou ou cujo PR precisa mudar.
- Os cards `quick` e `standard` não param para aprovar spec; o que a fase assumiu aparece na conversa.
- **Pronto quando:** um card `deep` espera a aprovação da spec sem ocupar vaga na fila, e um card que falhou continua a partir da resposta, sem pagar de novo pelas fases já feitas.
- **(M7b)** O desenho foi decidido em 2026-12-16 e está em `docs/decisions.md`, "M7b · Parar e esperar a pessoa": o estado `waiting`, o Reply só de texto, quem o recebe, o teto novo a cada continuação, a sessão nova quando a antiga não volta, o Reply em Review, o store na versão 4 e o `limited` que continua sozinho.
- **Estado:** feito, em 2026-12-16. O store foi para a versão 4; um card parado guarda onde parou e continua dali com `gaia task approve`, `gaia task reply` ou o painel; o `limited` continua sozinho; e o painel tem Approve, Reply e os links da spec, do review e do run log (`docs/decisions.md`, "O painel do M7b, feito"). A prova foi neste repositório, com o Claude Code de verdade, num card `deep` (#3, `gaia eval --list`): o `/architect` escreveu a spec por US$ 1,19 e o card parou em `waiting`, e o worker terminou com a fila vazia, sem vaga ocupada. Aprovado, ele continuou pelo `/develop`; para provocar uma falha, o teto do `deep` foi baixado para US$ 1,00 só no `gaia.toml` local, e o card parou em `budget_exceeded` no review, com spec, código e testes já commitados (US$ 1,23). Com o teto de volta e uma resposta, a terceira execução retomou a mesma sessão do review, sem refazer as fases anteriores, seguiu pela documentação e abriu o PR #12 (US$ 0,96). Ao todo, US$ 3,38.
- **(M7)** No painel: Reply como ação principal do card parado, "Read the review" e "Open the run log" no drawer, e tempo e custo somados em todas as execuções do card (`docs/decisions.md`, "O refino adiado").

### M7c — Sessão única
- Um card roda numa sessão só do Claude Code, num modelo só, configurado em uma chave do `gaia.toml`. Começa com o Sonnet, que foi o medido.
- O prompt leva a tarefa, o mapa do repositório, os comandos de verificação e um contrato curto: escrever os critérios de aceite primeiro e um teste para cada um. Sem skills.
- Quando o agente termina, o Gaia roda os checks no sandbox. Se falham, só os erros voltam para a mesma sessão, com `--resume`, até `max_attempts`.
- **Conferência do Gaia:** se o diff não tocou em nenhum teste, o card volta uma vez para a mesma sessão, pedindo os testes. A sessão única do piloto fez testes mais rasos; isto responde a esse ponto sem skill.
- O painel e o log mostram a etapa deduzida das chamadas de ferramenta: lendo, codando, escrevendo testes, verificando.
- Saem do motor: as fases de `src/phase.rs`, o embutir das skills (`src/skills.rs`, `build.rs`), a troca de modelo por fase, o revisor, a aprovação da spec e o dono de arquivo por fase. Os perfis `quick`, `standard` e `deep` passam a ser só tetos de custo e de turnos, recalibrados com a suíte.
- O store e o ledger têm versão: um card que espera aprovação de spec num store antigo precisa de destino na migração.
- **Pronto quando:** a suíte `textkit` resolve o mesmo número de casos que hoje, perto do custo da sessão única (US$ 1,86); e um card real neste repositório abre um PR com testes para cada critério, mostrando as etapas no painel.
- **Estado (2026-12-17):** primeira parte feita. O motor roda a sessão única com o contrato curto; a correção volta à mesma sessão; a própria sessão escreve o texto do PR numa última chamada, que não muda arquivos; e as skills saíram do binário. Cards novos não passam mais por fases, revisor nem aprovação de spec. Os nomes das fases ficam no store e no painel para os cards que pararam antes, e um card que esperava aprovação de spec continua numa sessão nova que constrói a spec. O modelo ainda vem de `routing.models.develop`, até a limpeza do `gaia.toml`, e o `max_turns` padrão subiu de 20 para 60, porque a primeira chamada faz a mudança inteira. Falta: as etapas deduzidas no painel e no log, a limpeza da configuração e da aprovação da spec, com a migração do store, e a calibração com a suíte.
- **Estado (2026-12-19):** a conferência dos testes está feita. Se o diff do card muda código e não toca em teste, a mesma sessão é chamada uma vez, com a lista do código sem teste. Conta como teste um arquivo pelo lugar ou pelo nome, ou uma linha nova que declara um teste dentro do módulo, como o `#[test]` do Rust. A sessão pode responder que nenhum teste cabe; o que ela escreve passa pelos checks e vira um commit da chamada `test`. O painel ainda não mostra essa chamada como etapa: isso vem com as etapas deduzidas.

### M8 — Meta-loop de melhoria
- **Pré-requisito:** suíte congelada com pelo menos 20 casos reais (meta de 30), colhidos do dogfooding desde M5: PRs rejeitados, falhas de CI, bugs reais.
- LLM-as-a-Judge com rubrica sobre os traces de treino: falhas recorrentes, tokens desperdiçados, erros de convenção.
- `gaia hillclimb`: clona uma worktree do próprio Gaia, propõe mudança em `AGENTS.md`, no prompt da sessão **(M7c)** ou em `gaia.toml`, itera até o resultado estabilizar por 2 rodadas e abre PR com o antes e depois.
- Disparo a cada 20 tarefas concluídas ou antes de release.
- Isolamento dos retidos: o agente de melhoria lê só os traces de treino; `evals/heldout/` e os traces dos retidos ficam fora do alcance dele (sandbox nega leitura), e ele recebe apenas a nota agregada. Não pode colar exemplos de falha nos prompts nem editar `evals/` ou os graders.
- Critério de aceite: ganho nos retidos acima do ruído medido (3 repetições). Subiu no treino e estagnou nos retidos: descartado.
- **Pronto quando:** um ciclo completo gera um PR de melhoria com ganho medido nos casos retidos.

### M9 — Opcional, decidido com dados
- Loop próprio em Rust como segundo `AgentRuntime` (gateway de schema, context management nosso), comparado ao adapter 1 nos mesmos evals.
- `bwrap` no Linux e modo servidor.
- Segundo provedor de modelo.

### Dependências

```text
M0 → M1 → M2 → M3 → M4 → M5 → M6 → M8
                          └────→ M7 (paralelo a M6) → M7b → M7c
M9 depende de M2 (precisa dos evals para comparar)
M8 depende também do volume de casos reais acumulado desde M5
```

## 6. Riscos

| Risco | Mitigação |
|---|---|
| Skills do JSM pressupõem um humano respondendo | **(M0)** Preâmbulo de fábrica + pós-condição por fase. **(M4)** As nove skills rodaram sem ninguém respondendo. **(M7c)** Sai com as skills |
| Flags do runtime mudarem entre versões (`--max-turns` já saiu do `--help`) | Teste de contrato do adapter contra a versão instalada; versão do Claude Code registrada em cada run |
| Tetos medidos num fixture de quatro arquivos serem baixos num repositório real | **(M4)** Teto por perfil, com folga para as correções; `budget_exceeded` separado no scorecard; rever com os primeiros cards do M5 |
| 9 casos retidos darem sinal fraco | 3 repetições por rodada; aceitar só ganho acima do ruído; ampliar a suíte conforme o dogfooding gera casos |
| Meta-loop otimizar a métrica em vez do resultado | Retidos isolados por sandbox; `evals/` e graders protegidos; PR sempre revisado por você |
| `sandbox-exec` é marcado como obsoleto pela Apple | Trait `SandboxEnforcer`. **(M3)** Os testes adversariais existem e rodam no macOS; o CI é Linux e os pula até ter um job de macOS |
| Segredo vazar para trace ou log | Redação na origem (Gaia) e no Collector; teste com segredo plantado em M2 |
| Langfuse self-hosted pesar na máquina local | É opcional: sem ele o Gaia grava só o JSONL |
| Limite de uso do plano do Claude interromper a fila | Card volta à fila sem contar como falha; worker espera o reset. **(M5)** O que o card já tinha feito se perde; retomar a sessão fica para quando isso custar caro |
| Skills vendorizadas divergirem do upstream | Commit de origem registrado; diff contra upstream antes de cada atualização. **(M7c)** Sai com as skills |
| A sessão única fazer testes mais rasos que as fases | **(M7c)** Contrato curto no prompt e conferência do Gaia: sem teste no diff, o card volta para a mesma sessão |
| O `claude -p` passar a usar `--bare` por padrão, como diz a documentação | O Gaia perderia hooks, `CLAUDE.md` e MCP sem aviso. Fixar as opções na chamada e cobrir com o teste de contrato do adapter |

## 7. Painel: três conceitos a prototipar

Todos leem o mesmo store do CLI. A diferença é o que a tela principal privilegia.

### A — Kanban clássico
Colunas Backlog, Ready, Running, Review, Failed, Done. O card é uma conversa: spec, resumo de cada run, comentários do revisor.

- **Defesa:** é o modelo que o Harnaissance já validou e o que o material chama de "card no Kanban". Mapeia direto para a fila do dispatcher.
- **Vantagens:** familiar, bom para priorizar e reordenar backlog, menor esforço de implementação.
- **Desvantagens:** todo o pipeline (planejar, construir, verificar, revisar) fica escondido dentro de "Running"; não mostra onde a fábrica emperra.

### B — Linha de montagem
Colunas são as fases da fábrica: Entrada, Planejamento, Construção, Verificação, Revisão, PR. Cada card mostra a skill ativa, a tentativa atual e os ACs cumpridos.

- **Defesa:** o diferencial do Gaia sobre o Harnaissance é o processo por fases. Esta tela torna o processo visível e deixa claro o gargalo (ex.: muitos cards parados em Verificação).
- **Vantagens:** diagnóstico imediato de onde os cards falham; alinha a UI com o motor de fases e com os spans de telemetria.
- **Desvantagens:** mais colunas e mais estado por card; backlog e priorização precisam de uma área separada; cards `quick` pulam colunas, o que pode confundir.

### C — Sala de controle
Tela principal é o scorecard e a lista de runs: taxa de sucesso, custo contra os tetos, tempo de ciclo, linha do tempo do trace por run. O quadro de cards é uma aba secundária.

- **Defesa:** numa fábrica autônoma, o humano supervisiona mais do que arrasta cards. O que importa é saber se a fábrica está saudável e quanto custa.
- **Vantagens:** serve direto ao meta-loop e aos evals; escala para muitos cards sem poluição visual.
- **Desvantagens:** pior para organizar trabalho do dia a dia; só faz sentido com volume de runs, então rende pouco no começo; parte do que mostra já existe no Langfuse.

## 8. Em aberto

Nenhuma decisão bloqueia o início de M0. Ficam para o momento certo, por dependerem de dados ou de protótipos:

1. Escolher o conceito do painel, depois dos protótipos no Paper (M7).
2. ~~Rever a matriz de modelos. O `/architect` no Opus é metade do custo de um card; trocar por Sonnet só depois de ter tarefas em que a spec faça diferença.~~ **(M7c)** Resolvido: um modelo só, sem fases.
3. Rodar o eval real no CI ou só localmente: depende de pagar uma chave de API para isso.
4. Tarefas mais difíceis para a suíte, sem as quais não dá para medir se as fases melhoram o código. **(M7c)** Continua valendo: são elas que diriam se a sessão única perde em algum tipo de tarefa.
5. Dar o planejamento ao Gaia, com `docs/scope/`. Hoje ele só mantém um escopo que já existe: num card `deep`, o `/scope` registra a funcionalidade do card e o `/sync` atualiza o escopo no fim; ele não cria o escopo nem transforma a próxima fatia em cards. Para isso seria preciso criar o `docs/scope/` uma vez, com a pessoa no teclado; decidir se o `docs/plan.md` vira histórico ou convive com o escopo; e, para o Gaia planejar de fato, um comando que roda o `/scope` no modo "o que vem depois" e anota os itens no backlog, com o Release ainda com a pessoa. Decidido em 2026-12-16 deixar para depois: o `docs/plan.md` cumpre esse papel, e cada card `deep` pagaria uma fase a mais no Opus. Reconsiderar quando o quadro tiver volume e fizer falta saber o que vem depois sem abrir o plano.

   **(M7c)** Sai com as skills: o `/scope` e o `/sync` deixam de existir no Gaia. Se o planejamento voltar, volta como outra coisa.
6. **(M7c)** Se a cópia vendorizada das skills fica no repositório para quem trabalha no teclado ou sai junto com o resto. O Gaia deixa de embuti-las de qualquer jeito.
