<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="assets/logo-light.png" />
  <img src="assets/logo-light.png" alt="FileRSK" width="360" />
</picture>

# FileRSK v1.2.0

**Cliente FTP/FTPS/SFTP desktop para Windows e Linux, escrito em Rust.**  
Painel duplo local/remoto, fila de transferências persistente e baixo consumo de memória.

[![CI](https://github.com/Rescker/FileRSK/actions/workflows/ci.yml/badge.svg)](https://github.com/Rescker/FileRSK/actions/workflows/ci.yml)
[![Release](https://github.com/Rescker/FileRSK/actions/workflows/release.yml/badge.svg)](https://github.com/Rescker/FileRSK/actions/workflows/release.yml)
![Plataforma](https://img.shields.io/badge/Windows%20%7C%20Linux-x64-0078D4?logo=windows)
![Licença](https://img.shields.io/badge/Licença-MIT%20%2F%20Apache--2.0-blue)

<br />

<img src="assets/screenshot.jpg" alt="Interface do FileRSK" width="860" />

</div>

---

## Instalação

Baixe a versão mais recente na página de [**Releases**](https://github.com/Rescker/FileRSK/releases):

- **`FileRSK-Setup-1.2.0.exe`** *(recomendado no Windows)* — instalador por usuário (sem privilégios de administrador), com atalho no Menu Iniciar e desinstalador nativo.
- **`filersk.exe`** — executável portátil único para Windows, sem dependências externas.
- **`filersk-linux-x86_64.tar.gz`** — binário único para Linux (`x86_64`).

## Recursos

- **Painel duplo Local / Remoto** com ordenação natural, busca rápida por digitação e tabelas virtualizadas.
- **FTP, FTPS explícito/implícito e SFTP (SSH)** via `rustls` + `rustls-platform-verifier` (store do Windows) e `russh` + `russh-sftp` (`ring`, sem OpenSSL).
- **Fila por sessão com histórico persistente** em SQLite (WAL), pausa, retomada e cancelamento individual ou global.
- **Segurança:** credenciais salvas apenas no **Windows Credential Manager** (`keyring`), nunca em texto claro.
- **Operações estilo Windows Explorer:** renomear (`F2`), criar pasta/arquivo inline, excluir (`Del`), recortar/colar (`Ctrl+X` / `Ctrl+V`), desfazer (`Ctrl+Z`), drag-and-drop interno/externo e permissões (`SITE CHMOD`).
- **Interface multilíngue (`pt-BR` / `en`)** com tema claro/escuro e verificação discreta de atualizações.

## Atalhos principais

| Tecla | Ação | Tecla | Ação |
|---|---|---|---|
| `Tab` | Alternar painel ativo | `Enter` | Abrir pasta / transferir |
| `F2` | Renomear item inline | `F5` | Atualizar painel |
| `Del` | Excluir item(ns) | `Ctrl+Z` | Desfazer mover/renomear |
| `Ctrl+X` / `Ctrl+V` | Recortar e colar | `Ctrl+P` | Pausar/retomar fila |
| `Ctrl+A` | Selecionar tudo | `Ctrl+S` | Salvar site atual |

## Desenvolvimento

```powershell
cargo run -p filersk
```

Checks e empacotamento:

```bash
just ci         # fmt + lint + test + deny
just installer  # build release + instalador Inno Setup
```

Mais detalhes em [`AGENTS.md`](AGENTS.md) e [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## Disclaimer

Este projeto foi desenvolvido com auxílio de Inteligência Artificial utilizando **DeepSeek v4.1 Flash** e **Gemini 4 Hydrogen** para apoio na produção e revisão de código.

## Licença

Distribuído sob licença dupla [**MIT**](LICENSE-MIT) ou [**Apache-2.0**](LICENSE-APACHE).
