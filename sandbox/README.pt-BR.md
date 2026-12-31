# Sandbox

[English](README.md) · **Português (Brasil)**

Roda um agente de verdade num contêiner Docker. O código entra como cópia e só o diff sai.

## Usar
Precisa do Docker 28 ou mais novo, `bash`, `jq`, `perl` e `python3`. O token do `claude setup-token` é lido do Keychain do
macOS (serviço `gaia-claude`) ou, em outros sistemas, do arquivo em `GAIA_TOKEN_FILE`.
`GAIA_KEYCHAIN=<item>` escolhe outro item do Keychain naquela execução, e só esse item pode ter uma chave de API, que cobra
por uso. O que começa com `sk-ant-oat` é token de assinatura; qualquer outra coisa é chave. O `GAIA_TOKEN_FILE` vem antes.

```bash
./test.sh                                    # fuga por script, com um contêiner solto como controle
GAIA_STACK=web ./test.sh                     # o mesmo, com a imagem e os pacotes de projetos web
./task.sh                                    # o agente corrige o exemplo; os checks rodam em outro sandbox
./task.sh <folder> <request.txt>             # o mesmo, em outro projeto Rust
./agent-escape.sh                            # um agente de verdade tenta escapar
```

`GAIA_FAKE_AGENT=<script>` troca o modelo por um script e não gasta a assinatura. Os registros vão pra
`~/.local/state/gaia/`. As outras variáveis (modelo, esforço, ferramentas, CPU, memória, tempo, domínios) estão em
`lib.sh`.

O padrão é o Claude Opus 5.6 com esforço médio. O Claude Code não troca de modelo sozinho: se o modelo recusar ou estiver
fora do ar, a execução termina. Só o `agent-escape.sh` mantém a troca, porque o pedido dele pode ser recusado.

## O que ele protege
| Camada | Como |
|---|---|
| Arquivos | Nada montado do computador; sistema só de leitura; escreve só em `/work` e `/tmp` |
| Privilégios | Sem root, sem capabilities, `no-new-privileges`, sem `docker.sock` |
| Rede | Rede interna sem gateway. A única saída é o proxy. Além dos pacotes abaixo, pra um agente, também o da revisão, ele só abre `api.anthropic.com` e os `domains` do `gaia.toml` do projeto, cada um permitido pela pessoa no `allow_domains`. Pros checks, ele não abre mais nada |
| Pacotes | Gateway só de leitura com destino fixo (`nginx.conf`): crates.io ou npm, nunca os dois |
| Imagem web | Node, pnpm e Chromium sem janela em versões fixas, já dentro dela. Nenhum navegador é baixado durante a tarefa |
| Arquivos temporários | Em `/work/tmp`, no disco, pros comandos (`TMPDIR`) e pro Claude Code (`CLAUDE_CODE_TMPDIR`). Contam no limite de disco e nunca entram na mudança. A `/tmp` tem 256 MB, em memória |
| Limites | CPU, memória, processos, tempo, disco e tamanho da mudança |
| Token ou chave de API | Chega pela entrada padrão, é tirado dos registros e bloqueia o diff se aparecer nele |
| Configurações e hooks do projeto | `.claude/settings*.json` e `.claude/hooks/`, em qualquer pasta, não entram. Se uma mudança adiciona configurações, a revisão dela não as carrega, e o agente que escreve carrega, com os hooks, comandos e variáveis delas anulados. O `CLAUDE.md` entra |
| Checks | Outro sandbox, sem o token e sem acesso ao modelo |

O `verify`, em `lib.sh`, lê o que o Docker aplicou e exige um 403 do proxy. Se faltar algo, nada roda.

**Por que os dois:** um hook roda sozinho, ao lado do token, antes de alguém revisar. Deixar os arquivos de fora não cobre
uma mudança que os adiciona, porque ela entra por cima da cópia. Por isso o `agent`, em `lib.sh`, também passa ao Claude Code
um `--settings` que vence os do projeto, inclusive quando ele os lê de novo no meio de uma sessão. Desligar só os hooks não
basta: o `apiKeyHelper` também é um comando, e uma variável como `BASH_ENV` faz o shell rodar um arquivo. O
`--setting-sources project` fica, porque é ele que carrega o `CLAUDE.md`. O `test.sh` prova isso com o Claude Code de verdade,
um token falso e sem rede, então não custa nada.

**Configurações que citam a variável do token param o agente.** Qualquer outra variável que elas citam mantém o valor que
tinha. A que guarda o token ou a chave de API em uso ainda não tem nenhum, e passar o segredo ali o colocaria em um argumento.
Por isso, se o `.claude/settings.json` de uma mudança a cita em qualquer lugar, o agente não começa, e o erro diz o arquivo e a
variável.

**O agente que escreve ainda carrega as configurações que uma mudança adiciona,** como quando corrige essa mudança ou
continua um trabalho inacabado. Os hooks, comandos e variáveis delas são anulados, e mais nada: as permissões, por exemplo,
ainda valem. O revisor não carrega nada disso. Antes de ele começar, o `gaia` põe essas configurações inteiras na diferença e
tira os arquivos do sandbox dele. Quando `.claude` é um atalho pra uma pasta com configurações, o que sai é o atalho, mesmo
que o projeto já o tivesse. O revisor é avisado do que foi retirado, e de que isso pode não vir da mudança. O projeto e a
mudança conservam tudo. Os scripts em `.claude/hooks/` ficam lá pra serem lidos:
sem configurações, nada os executa.

**Um check que lê configurações ou hooks do projeto não os encontra** no sandbox. Deixe ele pro CI, ou faça com que aceite que eles faltem.

**Por que o crates.io não está na lista do proxy:** ele usa uma CDN compartilhada. O proxy vê o nome pedido, mas não o
`Host` dentro do TLS, então liberar esse domínio liberaria outros sites da mesma CDN.
O mesmo vale pro npm e pra outros domínios de CDN.

**O que os gateways aceitam:** leitura, de um caminho que só tem os caracteres de nomes e versões de pacotes: letras,
números, `@/._~!'()*+-`, e `/`, `@` e `+` quando codificados. Nada pode vir depois do caminho. O resto recebe 403.

**O que o gateway do npm também recusa:** publicar, fazer login, ver a conta e buscar. Ele entrega os pacotes e o registro
público de quem construiu cada um. Uma tarefa ainda pode instalar qualquer pacote público; quais podem rodar scripts,
quem decide são as regras do projeto.

## O que ele não protege
- O agente consegue ler o token ou a chave de API do modelo. Com isso, pode usar a API pelo domínio liberado, inclusive ferramentas que
  acessam a web a partir dos servidores do modelo.
- As configurações que uma mudança adiciona valem pro agente que escreve, menos os hooks, comandos e variáveis delas.
- O resto de `.claude/`, como skills e agentes, entra, e o que eles mandam o agente fazer também.
- O contêiner divide o kernel com a VM do Docker.
- O limite de disco é uma conferência que o `gaia` faz a cada segundo, não uma parede, e serve pra acidentes. Um arquivo
  escondido de propósito, como um apagado e ainda aberto, não conta pro seu sandbox. Só o espaço livre do computador
  mostra ele, e um rápido pode passar disso antes de tudo ser destruído. Os scripts desta pasta não fazem essa conferência.
- Quando o agente usa todos os processos que pode, não dá pra perguntar ao sandbox dele, e o Docker mede por fora.
- A retirada do token ou da chave dos registros procura o texto exato, não versões codificadas.
