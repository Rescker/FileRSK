<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="assets/logo-light.png" />
  <img src="assets/logo-light.png" alt="FileRSK" width="380" />
</picture>

# FileRSK v1.0.6

**Cliente FTP/FTPS desktop para Windows, escrito em Rust.**  
Painel duplo local/remoto, fila de transferências persistente e experiência nativa estilo Windows Explorer — com foco em baixo consumo de memória, startup instantâneo e zero dependências externas.

[![CI](https://github.com/Rescker/FileRSK/actions/workflows/ci.yml/badge.svg)](https://github.com/Rescker/FileRSK/actions/workflows/ci.yml)
[![Release](https://github.com/Rescker/FileRSK/actions/workflows/release.yml/badge.svg)](https://github.com/Rescker/FileRSK/actions/workflows/release.yml)
![Plataforma](https://img.shields.io/badge/Windows-10%2F11%20x64-0078D4?logo=windows)
![Licença](https://img.shields.io/badge/Licença-MIT%20%2F%20Apache--2.0-blue)

</div>

---

## Instalação (Windows)

Baixe o instalador na página de [**Releases**](https://github.com/Rescker/FileRSK/releases):

- **`FileRSK-Setup-1.0.6.exe`** *(recomendado)* — instalador **per-user** (não pede administrador):
  - Instala em `%LOCALAPPDATA%\Programs\FileRSK`
  - Cria atalho com ícone no **Menu Iniciar** (pesquise por `FileRSK` na tecla Windows)
  - Inclui **desinstalador nativo** em *Configurações → Aplicativos Instalados* (com remoção opcional dos dados locais)
- **`filersk.exe`** — executável portátil único (~9,5 MiB), sem DLLs extras.

---

## Funcionalidades

- **Painel duplo Local / Remoto** com ordenação natural, filtro instantâneo e tabelas virtualizadas.
- **FTP, FTPS explícito e FTPS implícito** com TLS nativo (`rustls` + `rustls-platform-verifier`), `MLSD`/`LIST`, `EPSV`/`PASV` e `REST STREAM`.
- **Fila de transferências persistente** em SQLite (WAL) com pausa, retomada, cancelamento e recuperação após falha.
- **Segurança:** senhas armazenadas exclusivamente no **Windows Credential Manager** (`keyring`), nunca em texto claro.
- **Fluxo estilo Windows Explorer:**
  - **Renomear inline (`F2`)** diretamente na linha da tabela.
  - **Criar pasta e arquivo inline** (qualquer extensão, ex: `application.yml`, `.env`) sem abrir janelas extras.
  - **Excluir (`Del`)** com confirmação explícita (inclusive remoção recursiva de pastas remotas).
  - **Recortar e Colar (`Ctrl+X` / `Ctrl+V`)** com destaque visual esmaecido e **Desfazer (`Ctrl+Z`)** para movimentações e renomeações.
  - **Busca rápida por digitação** na listagem (pressione letras para saltar para o item; repetir a letra cicla entre correspondências).
  - **Drag and Drop** interno (mover entre pastas ou enviar/baixar) e externo (arrastar arquivos do Windows Explorer).
  - **Propriedades e Permissões** estilo FileZilla (`SITE CHMOD` com grade Dono/Grupo/Público + valor octal para remoto; atributo *Somente leitura* para local).
- **Datas no fuso horário local**, barra de status com velocidade agregada (`↑`/`↓`), gerenciamento de sites salvos, conexões recentes e log em tempo real.

---

## Atalhos de teclado

| Tecla | Ação | Tecla | Ação |
|---|---|---|---|
| `Tab` | Alternar painel ativo | `Enter` | Abrir pasta / transferir arquivo |
| `F2` | Renomear item inline | `F5` | Atualizar painel ativo |
| `Del` | Excluir item(ns) com confirmação | `Esc` | Limpar seleção / cancelar ação |
| `Ctrl+A` | Selecionar tudo no painel | `Ctrl+S` | Salvar site atual |
| `Ctrl+X` / `Ctrl+V` | Recortar e colar itens | `Ctrl+Z` | Desfazer mover/renomear |
| `Ctrl+P` | Pausar/retomar fila | `↑` / `↓` | Navegar na listagem |
| `Shift+↑/↓` | Estender seleção | `Home` / `End` | Primeiro / último item |
| `PageUp` / `PageDown` | Página acima/abaixo | *Digitar letras* | Busca rápida na listagem |

---

## Metas de performance

| Métrica | Alvo |
|---|---:|
| Binário release | ≤ 12 MiB |
| RSS ocioso | ≤ 80 MB |
| Startup até primeira janela | ≤ 300 ms |
| Frame com 100k itens | ≤ 8 ms |

---

## Stack

`egui` / `eframe` (UI) · `tokio` (runtime async) · `suppaftp` + `rustls` (FTP/FTPS) · `rusqlite` (fila WAL) · `keyring` (Windows Credential Manager) · `jiff` (fuso horário local) · `winresource` + Inno Setup (empacotamento Windows).

---

## Desenvolvimento

```powershell
winget install --id Rustlang.Rustup -e --scope user
rustup toolchain install            # lê rust-toolchain.toml
cargo build
cargo run -p filersk
```

Checks canônicos e geração do instalador:

```bash
just ci         # fmt + lint + test + deny
just installer  # cargo build --release + iscc installer/filersk.iss
```

---

## Documentação

- [`AGENTS.md`](AGENTS.md) — contrato de engenharia (invariantes, padrões, DoD).
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — arquitetura, fluxos, contratos e ADRs.

---

## Identidade visual

- `id.visual/` — originais em alta resolução (ícone e logo).
- `assets/` — derivados versionados e embutidos no binário:
  - `icon.ico` — ícone do executável/instalador (16–256 px).
  - `icon-256.rgba` — ícone da janela e da barra de tarefas (`ViewportBuilder::with_icon`).
  - `logo-dark.rgba` / `logo-light.rgba` — logo da barra superior, 557×114, um por tema.
  - `icon.png` / `logo-dark.png` / `logo-light.png` — versões para documentação.

Os `.rgba` são RGBA crus carregados com `include_bytes!`: sem decoder em runtime e sem I/O de disco no startup. Para regenerar depois de trocar os originais:

```python
from PIL import Image

icon = Image.open("id.visual/Glossy Blue Folder Sync Icon.png").convert("RGBA")
logo = Image.open("id.visual/FileRSK Transfer Logo.png").convert("RGBA")

icon.resize((256, 256), Image.LANCZOS).save("assets/icon.png")
icon.resize((256, 256), Image.LANCZOS).save(
    "assets/icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)]
)
open("assets/icon-256.rgba", "wb").write(icon.resize((256, 256), Image.LANCZOS).tobytes())

logo = logo.resize((557, 114), Image.LANCZOS)
logo.save("assets/logo-light.png")
logo.save("assets/logo-dark.png")

# O letreiro do tema escuro precisa ser claro: recolorir só o texto (x ≥ 170),
# preservando o ícone azul. Pixel escuro/azulado vira tom claro com a mesma curva.
dark = logo.copy()
for x in range(170, dark.width):
    for y in range(dark.height):
        r, g, b, a = dark.getpixel((x, y))
        if a and b - r < 120 and r + g + b < 320:
            f = 0.82 + 0.18 * min(1.0, (r + g + b) / 320.0)
            dark.putpixel((x, y), (int(234 * f), int(238 * f), int(245 * f), a))

for name, image in (("logo-light", logo), ("logo-dark", dark)):
    image.save(f"assets/{name}.png")
    open(f"assets/{name}.rgba", "wb").write(image.tobytes())
```

Os testes de [`crates/ui/src/assets.rs`](crates/ui/src/assets.rs) garantem tamanho, transparência dos cantos e contraste do letreiro em cada tema.

---

## Licença

MIT OR Apache-2.0.
