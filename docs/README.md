# Documentação — FileRSK

| Documento | Onde | Papel |
|---|---|---|
| [`../AGENTS.md`](../AGENTS.md) | raiz | Contrato de engenharia: invariantes, padrões, DoD, protocolo para agentes |
| [`ARCHITECTURE.md`](ARCHITECTURE.md) | `docs/` | Arquitetura canônica: stack, módulos, fluxos, fila, UI, segurança, roadmap, ADRs |
| [`archicture.md`](archicture.md) | `docs/` | Alias do nome histórico, aponta para o canônico |

## Por que `AGENTS.md` fica na raiz

Ferramentas de agente (incluindo o próprio omp) procuram `AGENTS.md` **na raiz do repositório**.
Mantê-lo lá evita duas cópias do mesmo contrato divergindo com o tempo. Este índice é o ponto de
entrada para quem abre `docs/` primeiro.

## Regras de manutenção

- Fonte de verdade única: `AGENTS.md` (processo/estilo) e `docs/ARCHITECTURE.md` (design).
- Mudança estrutural (novo crate, dependência, estado, protocolo, decisão de UI) exige ADR em
  `docs/ARCHITECTURE.md` §17 **antes** do código.
- Não duplique o conteúdo destes documentos em outros arquivos; linke.
- Toda saída de agente termina com a linha: `Entregue conforme agents e archicture`.
