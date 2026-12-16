# Referências de comportamento

Duas referências indicadas pelo usuário, gravadas em funcionamento em 2026-12-15. Delas fica o comportamento. A aparência e o código são da affectUI, e o nosso desenho é próprio.

## Agent Inbox: o card no quadro

<https://www.affectui.com/components/agent-inbox>

- **O card abre no lugar.** Mostra os últimos passos, com a hora de cada um, e os botões do estado: aprovar e recusar, tentar de novo ou abrir. A altura leva 460 ms.
- **A resposta aparece antes de o card andar.** Ao aprovar, os botões somem e entra a linha "aprovado por você". Cerca de um segundo depois, o card muda de coluna.
- **O card anda aberto e fecha ao chegar.** O deslocamento leva 560 ms. Os outros cards abrem espaço ao mesmo tempo, e os contadores das colunas mudam junto.
- **Só o que está rodando se mexe em repouso:** um giro de 900 ms ao lado do tempo.

## Agent Crew: a equipe dentro do card

<https://www.affectui.com/components/agent-crew>

- **Um líder em cima e os agentes embaixo,** ligados por linhas. Cada cartão diz quem é, o modelo, o que faz agora e o que recebeu por último.
- **A entrega corre pela linha como luz,** entre 380 e 730 ms, conforme a distância.
- **Quem recebe se ilumina pela borda por onde a luz entrou,** e apaga em 950 ms.
- **Quem trabalha tem a marca cintilando,** em ciclos de 1,2 s, e um brilho que passa pelo texto da atividade a cada 2 s.
- **As barras crescem em 700 ms.** Todos os movimentos usam a mesma curva, rápida na saída e suave na chegada.
- **No fim, quem chama a pessoa é o líder:** a etiqueta dele vira "precisa de você", com a pergunta do merge.
