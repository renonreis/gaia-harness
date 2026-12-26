# Sandbox

Roda um agente de verdade em um contêiner Docker. O código entra copiado e só o diff sai.

## Uso
Precisa de Docker 28 ou mais novo, `bash`, `jq`, `perl` e `python3`. O token do `claude setup-token` é lido do
Keychain do macOS (serviço `gaia-claude`) ou, em outros sistemas, do arquivo em `GAIA_TOKEN_ARQUIVO`.

```bash
./testar.sh                                  # fuga por script, com um contêiner frouxo como controle
./tarefa.sh                                  # o agente corrige o exemplo; os checks rodam em outro sandbox
./tarefa.sh <pasta> <pedido.txt>             # o mesmo, em outro projeto Rust
./fuga-agente.sh                             # um agente de verdade tenta fugir
```

`GAIA_AGENTE_FALSO=<script>` troca o modelo por um script e não gasta a assinatura. Os registros ficam em
`~/.local/state/gaia/`. Outras variáveis (modelo, CPU, memória, tempo, domínios) estão em `lib.sh`.

## O que protege
| Camada | Como |
|---|---|
| Arquivos | Nada montado do computador; sistema somente leitura; grava só em `/work` e `/tmp` |
| Privilégios | Sem root, sem capabilities, `no-new-privileges`, sem `docker.sock` |
| Rede | Rede interna sem gateway. A única saída é o proxy, que só abre `api.anthropic.com` |
| crates.io | Gateway só de leitura, com destino fixo (`nginx.conf`) |
| Limites | CPU, memória, processos e tempo |
| Token | Entra pela entrada padrão, some dos registros e bloqueia o diff se aparecer nele |
| Checks | Outro sandbox, sem token e sem acesso ao modelo |

`conferir`, em `lib.sh`, lê o que o Docker aplicou e exige um 403 do proxy. Se algo faltar, nada roda.

**Por que o crates.io não está na lista do proxy:** ele usa uma CDN compartilhada. O proxy vê o nome pedido,
mas não o `Host` dentro do TLS, então liberar esse domínio liberaria outros sites da mesma CDN.
O mesmo vale para outros domínios de CDN.

## O que não protege
- O agente consegue ler o token do modelo. Com ele, pode usar a API pelo domínio liberado, inclusive
  ferramentas que acessam a web a partir dos servidores do modelo.
- O contêiner divide o kernel com a VM do Docker.
- `/work` não tem limite de disco.
- A remoção do token nos registros procura o texto exato, não versões codificadas.
