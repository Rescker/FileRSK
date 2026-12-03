# FileRSK

Cliente **FTP/FTPS** desktop para Windows, escrito em Rust. Painel duplo local/remoto, fila de
transferências persistente e interface moderna e leve — inspirado em FileZilla/WinSCP, com foco em
baixo consumo de memória, startup rápido e transferências paralelas.

> **Status:** scaffolding inicial (v0.1.0). Nada de release ainda.

## Metas

| Métrica | Alvo |
|---|---:|
| Binário release | ≤ 12 MiB |
| RSS ocioso | ≤ 80 MB |
| Startup até primeira janela | ≤ 300 ms |
| Frame com 100k itens | ≤ 8 ms |

## Stack

`egui`/`eframe` (UI) · `tokio` (runtime) · `suppaftp` + `rustls` (FTP/FTPS) · `rusqlite` (fila) ·
`keyring` (credenciais no Windows Credential Manager).

## Documentação

- [`AGENTS.md`](AGENTS.md) — contrato de engenharia (invariantes, padrões, DoD).
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — arquitetura, decisões, roadmap e ADRs.

## Desenvolvimento

```powershell
winget install --id Rustlang.Rustup -e --scope user
rustup toolchain install            # lê rust-toolchain.toml
cargo build
cargo run -p filersk
```

Checks canônicos (espelhados no CI):

```bash
just fmt && just lint && just test && just deny
```

## Licença

MIT OR Apache-2.0.
