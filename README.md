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

## Identidade visual

- `id.visual/` — originais em alta resolução (ícone e logo).
- `assets/` — derivados versionados e embutidos no binário:
  - `icon.ico` — ícone do executável/instalador (16–256 px).
  - `icon-256.rgba` — ícone da janela e da barra de tarefas (`ViewportBuilder::with_icon`).
  - `logo-512x256.rgba` — logo da barra superior da UI.
  - `icon.png` / `logo.png` — versões para documentação.

Os `.rgba` são RGBA crus carregados com `include_bytes!`: sem decoder em runtime e sem I/O de
disco no startup. Regenerar depois de trocar os originais:

```python
from PIL import Image

icon = Image.open("id.visual/Glossy Blue Folder Sync Icon.png").convert("RGBA")
logo = Image.open("id.visual/FileRSK Transfer Logo.png").convert("RGBA")

icon.resize((256, 256), Image.LANCZOS).save("assets/icon.png")
icon.resize((256, 256), Image.LANCZOS).save(
    "assets/icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)]
)
open("assets/icon-256.rgba", "wb").write(icon.resize((256, 256), Image.LANCZOS).tobytes())

logo.resize((512, 256), Image.LANCZOS).save("assets/logo.png")
open("assets/logo-512x256.rgba", "wb").write(
    logo.resize((512, 256), Image.LANCZOS).tobytes()
)
```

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
