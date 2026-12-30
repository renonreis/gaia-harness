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
| Rede | Rede interna sem gateway. A única saída é o proxy, que só abre `api.anthropic.com` |
| Pacotes | Gateway só de leitura com destino fixo (`nginx.conf`): crates.io ou npm, nunca os dois |
| Imagem web | Node, pnpm e Chromium sem janela em versões fixas, já dentro dela. Nenhum navegador é baixado durante a tarefa |
| Arquivos temporários | Em `/work/tmp`, no disco, pros comandos (`TMPDIR`) e pro Claude Code (`CLAUDE_CODE_TMPDIR`). Contam no limite de disco e nunca entram na mudança. A `/tmp` tem 256 MB, em memória |
| Limites | CPU, memória, processos, tempo, disco e tamanho da mudança |
| Token ou chave de API | Chega pela entrada padrão, é tirado dos registros e bloqueia o diff se aparecer nele |
| Checks | Outro sandbox, sem o token e sem acesso ao modelo |

O `verify`, em `lib.sh`, lê o que o Docker aplicou e exige um 403 do proxy. Se faltar algo, nada roda.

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
- O contêiner divide o kernel com a VM do Docker.
- O limite de disco é uma conferência que o `gaia` faz a cada segundo, não uma parede, e serve pra acidentes. Um arquivo
  escondido de propósito, como um apagado e ainda aberto, não conta pro seu sandbox. Só o espaço livre do computador
  mostra ele, e um rápido pode passar disso antes de tudo ser destruído. Os scripts desta pasta não fazem essa conferência.
- Quando o agente usa todos os processos que pode, não dá pra perguntar ao sandbox dele, e o Docker mede por fora.
- A retirada do token ou da chave dos registros procura o texto exato, não versões codificadas.
