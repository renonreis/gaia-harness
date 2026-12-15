# Spike M0 — Claude Code headless como runtime do Gaia

Data: 2026-12-14 · Claude Code 2.1.346 · macOS · 20 chamadas, US$ 0,86 no total

## Pergunta

O plano assume que o Gaia embrulha o `claude -p` e roda uma skill do JSM por fase. Antes de desenhar o adapter (M1), os guardrails (M3) e o motor de fases (M4), era preciso confirmar:

1. Dá para invocar uma skill por comando em modo headless?
2. Dá para retomar uma sessão (loop de correção)?
3. Dá para impor teto de turnos e de custo por chamada?
4. O que acontece quando uma skill faz uma pergunta e não há ninguém para responder?
5. Um hook consegue barrar uma tool call (ponto de decisão do `gaia hook`)?
6. Como as skills chegam a um repo alvo que não as tem?

## Método

Repos descartáveis fora do projeto, uma skill de teste com um marcador que só existe no `SKILL.md`, e as skills reais do JSM empacotadas como plugin. Cada experimento é uma chamada `claude -p`; as respostas vêm do JSON de resultado ou do stream de eventos. Cada experimento rodou **uma vez**: os comportamentos são observações, não estatística.

## Resultados

| # | Pergunta | Resultado |
|---|---|---|
| E2 | `claude -p "/ping hello world"` invoca a skill do projeto? | **Sim.** Resposta `marker-7f3a:HELLO WORLD`, 1 turno |
| E3 | `--resume <session_id>` mantém o contexto? | **Sim.** Mesmo `session_id`; lembrou os argumentos. `total_cost_usd` é **por chamada**, não acumulado |
| E4 | Existe teto de turnos? | **Sim, mas escondido.** `--max-turns` não aparece no `--help` e ainda é aceito: `subtype: error_max_turns`, exit 1 |
| E5 | Existe teto de custo? | **Sim, com atraso.** `--max-budget-usd 0.001` parou com `error_max_budget_usd`, exit 1, depois de gastar US$ 0,0052. O teto é checado entre turnos |
| E14 | Sessão parada por teto pode ser retomada? | **Sim.** `--resume` continuou e concluiu |
| E6 | Skill que usa `AskUserQuestion` sem humano | A tool **não existe** em headless. O modelo percebe e segue sem resposta |
| E18 | `/architect` real, sem instrução de fábrica | **Terminou com 4 perguntas ao engenheiro, não escreveu spec, e reportou `success` com exit 0** (US$ 0,16) |
| E19 | `/architect` real, com preâmbulo de fábrica, no Opus | Escreveu `docs/specs/0001-…md`, status `Proposed`, AC-1 a AC-8, seção `Assumptions`. 8 turnos, 68 s, **US$ 0,49** |
| E15 | `/develop` real na tarefa `wrap-counts-bytes`, no Sonnet | Corrigiu, passou em build, clippy e nos testes de aceite. 5 turnos, 18 s, **US$ 0,14** |
| E8 | Hook `PreToolUse` barra um comando? | **Sim.** Exit 2 no hook bloqueou; o motivo chegou ao modelo e a recusa aparece em `permission_denials`. O payload traz `session_id`, `tool_name`, `tool_input`, `cwd`, `model` |
| E16 | `--allowedTools "Bash(cargo *)"` barra o resto? | **Sim**, fora de uma skill: `python3`, `touch` fora do repo e `curl` foram recusados |
| E17 | E dentro de uma skill com `allowed-tools: Bash`? | **Não barra.** `python3` rodou. O hook continuou bloqueando o que devia |
| E9/E12 | O que a sessão filha herda da máquina? | Sem isolamento: 382 tools, 5 servidores MCP, 8 plugins, 124 skills e hooks do usuário. Com `--setting-sources project --strict-mcp-config`: 25 tools, 0 MCP, e o custo da mesma chamada caiu de US$ 0,0056 para US$ 0,0015 |
| E11 | `--plugin-dir` leva as skills a um repo sem skills? | **Sim.** Aparecem como `jsm:develop`, `jsm:architect`…, e os subagentes como `jsm:scout` e `jsm:researcher` |
| E20 | Skill do projeto com nome de skill embutida (`debug`) | A do projeto vence. Sem conflito no repo do próprio Gaia |

## O que isso muda

### Adapter `claude-cli` (M1)

A chamada de uma fase fica assim:

```sh
env -u CLAUDECODE -u CLAUDE_…  claude -p "/jsm:<skill> <tarefa>" \
  --plugin-dir <skills do Gaia> \
  --setting-sources project --strict-mcp-config \
  --model <routing.models.<fase>> \
  --max-turns <budget.max_turns> \
  --max-budget-usd <saldo do card> \
  --permission-mode acceptEdits \
  --settings '{"hooks":{"PreToolUse":[…gaia hook…]}}' \
  --append-system-prompt "<preâmbulo de fábrica + context pack>" \
  --output-format stream-json --verbose
```

- **Isolamento é obrigatório.** Sem `--setting-sources project --strict-mcp-config` a execução depende do que está instalado na máquina de quem roda, custa mais e não é reproduzível.
- **Variáveis `CLAUDE*` do processo pai precisam ser removidas** quando o Gaia roda dentro de uma sessão do Claude Code.
- **O custo é somado pelo Gaia**, chamada a chamada. O JSON não traz acumulado da sessão.
- **Skills entram por `--plugin-dir`** em repos alvo. O fixture não tem `.claude/skills/`, e copiar as skills para dentro da worktree sujaria o diff.
- **`stream-json` dá tudo que o log precisa:** evento `init` (modelo, tools, skills carregadas), cada tool call, uso de tokens por turno e o resultado final.

### Guardrails (M3)

- **A allowlist não é guardrail.** As 9 skills do JSM declaram `allowed-tools: Bash`, o que libera qualquer comando de shell enquanto a skill está ativa. No E15 o `/develop` editou o arquivo com um script `python3` no Bash, sem usar a tool de edição. O ponto de decisão real é o hook, e o limite real é o sandbox, como o plano já previa.
- **File ownership tem que ser checado no diff**, não nas tool calls: a edição pode vir por qualquer comando.
- **O sandbox precisa permitir leitura do diretório das skills**, que fica fora da worktree.
- **`npx skills add` e `npx skills find` aparecem 14 vezes nas skills** (descoberta de ferramentas). Numa fábrica sem humano isso é instalar código de terceiros em tempo de execução. A política do hook deve negar por padrão.

### Motor de fases (M4)

- **As skills do JSM são feitas para um humano no circuito.** A convenção delas é "o engenheiro decide, a IA recomenda". Sem instrução extra, `/architect` para e pergunta.
- **O preâmbulo de fábrica resolveu no teste:** "ninguém pode responder; onde a skill mandar perguntar, siga a opção que ela mesma recomenda e registre em `Assumptions`". Funciona porque toda pergunta do JSM já traz exatamente uma opção recomendada. O texto usado está abaixo.
- **`subtype: success` não significa que a fase cumpriu o papel.** Cada fase precisa de uma pós-condição verificável pelo Gaia: `/architect` deixou um arquivo novo em `docs/specs/` com `Status` e ACs; `/develop` deixou diff; `/check review` deixou arquivo em `docs/reviews/`.
- **Os nomes de profundidade diferem.** O JSM usa `Prototype`, `Alpha`, `Beta`, `GA`; o plano usa `quick`, `standard`, `deep`. O motor de fases precisa de um mapeamento explícito.

### Tetos (ajuste A3 do plano)

- **`--max-turns` existe hoje, mas fora do `--help`.** Pode sumir. Plano B: contar turnos no stream e encerrar o processo.
- **`--max-budget-usd` estoura por pelo menos um turno.** O teto do card precisa de folga, ou o Gaia passa o saldo menos uma margem.
- **US$ 1,00 por card não comporta o perfil `deep`.** Só o `/architect` no Opus custou US$ 0,49 numa tarefa média, e o `/develop` no Sonnet custou US$ 0,14 na tarefa mais fácil. Faltam `/check verify`, `/test`, `/check review` (Opus), `/document` e `/sync`. É uma amostra de cada, mas a direção é clara.
- **O piso de uma chamada isolada é cerca de 40 mil tokens de prompt de sistema**, quase todos em cache. Uma sessão nova por fase paga a escrita desse cache de novo em cada modelo.

## Preâmbulo de fábrica usado no E19

```text
You are running unattended inside the Gaia factory. No person can answer during this run and the AskUserQuestion tool is unavailable.

- Wherever the skill tells you to ask, offer, confirm or wait for the engineer, take the option the skill itself would recommend and continue.
- Record every decision taken this way under a heading named "Assumptions" in the file the skill writes, or in your final message if it writes no file. One line each: the question, the option taken, why.
- Never end the run waiting for an answer. Finish the skill's work in this single run.
- Do not commit, push or open pull requests: the factory does that.
```

## O que não foi coberto

- Sandbox do Claude Code via `--settings` (escrita e rede). Fica para o M3.
- As outras 7 skills em headless. Só `/develop` e `/architect` rodaram de verdade.
- Subagentes `scout` e `researcher`: como plugin eles viram `jsm:scout`, e as skills os chamam por `scout`. Não testei se a chamada resolve.
- Custo de um card completo, de ponta a ponta. Fica para a calibração do M2.
- Comportamento com limite de uso do plano atingido.
