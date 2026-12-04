# AGENTS.md — Contrato de engenharia do FileRSK

> Fonte de verdade para qualquer agente (humano ou IA) que altere este repositório.
> Leia **`docs/ARCHITECTURE.md`** antes de mudanças estruturais. Em conflito, `docs/ARCHITECTURE.md`
> vence em decisões de design; este arquivo vence em processo, estilo e qualidade.

---

## 1. O produto

**FileRSK** é um cliente **FTP/FTPS** desktop para Windows, escrito em Rust, com painel duplo
local/remoto, fila de transferências persistente e UI moderna e clean. Referências funcionais:
FileZilla e WinSCP. Diferencial: ser **mais leve e mais rápido** que ambos.

Metas de produto (medidas, não marketing):

| Métrica | Meta | Limite aceitável |
|---|---:|---:|
| Binário release (`.exe`) | ≤ 12 MiB | 20 MiB |
| RSS ocioso (1 conexão, sem transferência) | ≤ 80 MB | 120 MB |
| RSS com listagem de 100k itens | ≤ 150 MB | 200 MB |
| Startup até primeira janela | ≤ 300 ms | 500 ms |
| Frame típico com 100k itens (virtualizado) | ≤ 8 ms | 16 ms |
| Atualizações de progresso na UI | 10 Hz | 20 Hz |

Escopo de protocolo: **FTP puro, FTPS explícito e FTPS implícito**. SFTP é v2 (ver roadmap);
a arquitetura deve permitir adicioná-lo sem reescrever o core.

---

## 2. Estado atual do repositório

Workspace funcional com 7 crates (`domain`, `protocol`, `store`, `engine`, `app`, `ui`, `filersk`),
buildando e testando no alvo **`x86_64-pc-windows-gnu`**. Versões realmente resolvidas em
2026-12-03 (ver `Cargo.lock`):

| Crate | Versão | Observação |
|---|---|---|
| `suppaftp` | 13.1.0 | feature `tokio-rustls-ring` + `deprecated` (FTPS implícito) |
| `rustls` / `rustls-platform-verifier` | 0.23.48 / 0.7.1 | `ring`, sem OpenSSL |
| `egui` / `eframe` / `egui_extras` | 0.38.0 | API `egui::Panel::top/bottom`; `App::ui(&mut Ui, ..)` |
| `tokio` / `tokio-util` | 1.54.1 / 0.7.20 | `TaskTracker`, `CancellationToken` |
| `rusqlite` | 0.43.0 | `bundled` (exige `gcc`/`ar` no PATH) |
| `keyring` | 3.6.3 | feature `windows-native` |
| `rfd` / `natord` | 0.18.0 / 1.0.9 | diálogos nativos, ordenação natural |

**Toolchain local (Windows):** `stable-x86_64-pc-windows-gnu` + MinGW-w64 (WinLibs UCRT) em
`%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_*\mingw64\bin`.
O alvo MSVC exigiria Visual Studio Build Tools com privilégio de administrador. Se a máquina tiver
MSVC, basta trocar o canal em `rust-toolchain.toml`; o código não depende do alvo.

`rusqlite` com `bundled` compila SQLite via `cc`, então `gcc.exe` e `ar.exe` precisam estar no
PATH — em shell bash use separador `;` no PATH do Windows, não `:`.

Versões citadas em `docs/ARCHITECTURE.md` são referência; o `Cargo.lock` é a verdade.

---

## 3. Comandos canônicos

O CI **não inventa comandos**: ele chama as receitas do `justfile`.

```bash
just fmt      # cargo fmt --all -- --check
just lint     # cargo clippy --workspace --all-targets -- -D warnings
just test     # cargo test --workspace
just doc      # cargo test --workspace --doc
just deny     # cargo deny check
just commits  # commitlint dos commits desde origin/main
just ci       # fmt + lint + test + deny
```

Commits seguem Conventional Commits **com escopo obrigatório e mensagem em pt-BR**:

```
feat(fila): adiciona retomada de upload
fix(protocolo): trata LIST sem ano em arquivos recentes
```

Regras aplicadas por `commitlint.config.mjs` (hook em `.githooks/commit-msg`, ative com
`just hooks`): cabeçalho < 100 caracteres, descrição em minúsculas, sem ponto final, escopo
presente. Tipos permitidos: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`,
`chore`, `style`, `revert`.

Regras:

- `cargo fmt` e `clippy -D warnings` são gates; não entregue com warning.
- **Nunca** use `RUSTFLAGS="-D warnings"` global: invalida cache e contamina build scripts.
  Use `-- -D warnings` no clippy e `build.warnings = "deny"` no `.cargo/config.toml`.
- Benchmarks só em `workflow_dispatch`/nightly; nunca gate de PR por número em runner compartilhado.
- Testes de rede usam servidor local (`libunftp`); **proibido** teste que dependa da internet.

---

## 4. Invariantes de arquitetura (não negociáveis)

1. **Core headless.** `domain`, `protocol`, `engine` e `store` não dependem de `egui`, `eframe`
   nem de nada de UI. A UI é um adaptador que envia `Command` e consome `Event`.
2. **A UI nunca bloqueia.** Nenhum I/O de rede ou disco na thread de pintura. Nenhum `block_on`,
   `recv()` bloqueante, `sleep` ou leitura de arquivo dentro de `update()`.
3. **Uma conexão de controle = um ator.** `AsyncFtpStream` não é compartilhado entre tasks;
   o ator é o único dono do socket e serializa comandos.
4. **Navegação nunca espera transferência.** Sessão de navegação separada do pool de transferência,
   com orçamento de conexões por site (modelo FileZilla).
5. **Virtualização é requisito, não otimização.** Tabelas e árvores constroem widgets apenas para
   linhas visíveis. Nunca materialize um widget por item do diretório.
6. **Progresso é amostrado.** Contadores atômicos + snapshot agregado a ~10 Hz. Nunca um evento
   por chunk lido; nunca `unbounded_channel`.
7. **Persistência antes da rede (write-ahead).** O estado `Running`/`attempt_id` é gravado antes de
   abrir a conexão de dados; após crash, o item volta para `Queued`.
8. **Capacidades, não suposições.** `FEAT`, `MLSD`, `REST STREAM`, `SIZE`, `MDTM`, session reuse e
   EPSV são detectados e degradados com fallback explícito.
9. **Segredo nunca em texto claro.** Senhas só no Windows Credential Manager via `keyring`;
   nunca em SQLite, config, log, telemetria ou mensagem de erro.
10. **Sem `unwrap`/`expect`/`panic!` fora de teste.** `panic = "abort"`: um panic em worker derruba
    o app e o usuário perde a fila. Use `?`, `let ... else`, `.get().ok_or(...)`.
11. **Dependência nova é decisão de arquitetura.** Só entra com justificativa (manutenção, licença,
    tamanho, `unsafe`, alternativas) e `cargo deny check` verde.
12. **Mudança de comportamento atualiza teste e documentação.** Sem exceção.

---

## 5. Padrões de código Rust

### 5.1 Toolchain e formatação

- `edition = "2024"`, `resolver = "3"`, stable pinada em `rust-toolchain.toml`.
- `rust-version` no `Cargo.toml` espelha o pin. Bump trimestral, em PR próprio.
- Nada de features nightly. Nada de `#![feature(...)]`.

`rustfmt.toml` (somente opções estáveis):

```toml
style_edition = "2024"
edition = "2024"
max_width = 100
newline_style = "Unix"
use_field_init_shorthand = true
use_try_shorthand = true
```

`imports_granularity`, `group_imports` e `wrap_comments` são unstable: **não use**.

### 5.2 Lints

`Cargo.toml` do workspace; cada crate declara `[lints] workspace = true`.

```toml
[workspace.lints.rust]
unsafe_code = "deny"
unused_must_use = "deny"

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
pedantic = { level = "warn", priority = -1 }
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
indexing_slicing = "deny"
print_stdout = "deny"
print_stderr = "deny"
dbg_macro = "deny"
todo = "deny"
unimplemented = "deny"
```

- `pedantic` é warning; corrija ou justifique com `#[expect(lint, reason = "...")]`.
- Proibido `#[allow]` silencioso. Use `#[expect(..., reason = "...")]`; se a exceção ficar obsoleta,
  `unfulfilled_lint_expectations` quebra o build.
- Em `#[cfg(test)]`, permita no módulo de teste, nunca no código de produção:
  ```rust
  #![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing))]
  ```

### 5.3 Erros

- **`thiserror`** nas crates de domínio/protocolo/engine/store: enums `#[non_exhaustive]`, variante
  `Io { #[source] source }`, mensagens acionáveis, sem detalhes de UI.
- **`anyhow`** apenas em `main`/borda da UI, sempre com `.context("listando {path}")`.
  `anyhow::Error` nunca aparece em assinatura pública de lib.
- Classifique todo erro de transferência em: `Transient`, `Auth`, `Permission`, `Tls`, `LocalIo`,
  `Protocol`, `Conflict`, `Cancelled`. A classificação decide retry (ver `docs/ARCHITECTURE.md` §9).
- Não use `String` como erro. Não engula erro com `let _ =`; se for intencional, comente o porquê.

### 5.4 Panics e `unsafe`

- `panic = "abort"` no release. Instale panic hook que grava o panic no log e encerra limpo.
- `unsafe` é dívida explícita: `#![deny(unsafe_code)]` em todas as crates. Se inevitável,
  `#[expect(unsafe_code, reason = "...")]` no módulo, um bloco `unsafe` por operação com
  `// SAFETY:` provando as pré-condições, e o módulo entra na lista do job Miri.
- Prefira `windows-sys`/`std::fs` a reimplementar FFI.

### 5.5 Concorrência e async

- Runtime: `tokio` multi-thread, `worker_threads = clamp(cores/2, 2, 8)`.
- Bloqueante (hash, compressão, `std::fs` pesado) vai para `spawn_blocking`.
- Canais **sempre limitados**: comandos `mpsc(64)`, progresso `mpsc(256)` ou `watch`.
  `unbounded_channel` é proibido.
- Concorrência limitada por `Semaphore`; cancelamento por `CancellationToken` em árvore;
  shutdown aguarda `TaskTracker` com timeout.
- Buffers de transferência: 256 KiB reutilizados, alocados uma vez por worker. Zero alocação
  por chunk no hot path.
- `tokio::time::pause()` em testes de backoff; nunca `sleep` real em teste.

### 5.6 Observabilidade

- `tracing` na lib; `tracing-subscriber` + `tracing-appender` só no binário.
- Um span por operação: `#[instrument(skip_all, fields(op, host, path, bytes))]`.
- Arquivo em `%LOCALAPPDATA%\FileRSK\logs`, rotação diária, retenção 7 dias, `NonBlocking`.
- Nunca logar `PASS`, tokens, conteúdo de arquivo ou credenciais. Redija no tipo (`secrecy`),
  não com regex no texto.
- Nível padrão `info`; `debug` por módulo via config; `trace` nunca em release por padrão.

### 5.7 Estilo

- Identificadores e comentários em **inglês** (ou português consistente no domínio). Commits em
  **pt-BR** com escopo obrigatório. Documentação em **português**.
- **i18n obrigatório (`pt-BR` e `en`):** toda string visível na UI (botões, modais, menus de
  contexto, fila, barra de status, validações e erros) deve usar `i18n::tr(lang, pt, en)` (ou
  `match lang`) a partir de `crates/ui/src/i18n.rs`. Nunca introduza texto novo em um único idioma.
- Comentário explica **por que**, não o que o código óbvio já diz. Sem código comentado.
- Funções pequenas, nomes específicos (`resume_offset`, não `offset`), newtypes para IDs
  (`ItemId`, `SiteId`, `SessionId`) para impedir troca acidental.
- Prefira `&str`/`&[u8]` e `Arc<str>` a `String` clonada; meça antes de otimizar.

---

## 6. UI (egui/eframe)

- Stack: `eframe` + `egui` + `egui_extras` (tabela virtualizada) + `rfd` (diálogos nativos).
- **Design system obrigatório**: nenhuma cor, espaçamento ou raio hardcoded em widget; use os
  tokens de `crates/ui/src/theme.rs` (definidos em `docs/ARCHITECTURE.md` §8.2).
- Layout: painel duplo, barra de conexão, fila inferior colapsável, barra de status, painel de log.
- Tabela: `TableBuilder::body.rows` (ou equivalente) — nunca `for entry in entries` por frame.
- Estado de diretório imutável por frame: `Arc<Vec<Entry>>` + `Vec<u32>` de índices visíveis;
  seleção por `BTreeSet<u32>`. Não clone o modelo a cada frame.
- Drag-and-drop: payload tipado (`DragFiles`), drop zones por painel e por pasta; DnD do SO de
  entrada via `raw.dropped_files`; saída via crate `drag` (OLE no Windows).
- Progresso: snapshot a 10 Hz; `ctx.request_repaint()` somente quando há evento novo.
- Acessibilidade: AccessKit ligado; widgets customizados recebem `Response::widget_info`.
- Teclado: atalhos essenciais (`F2` renomear inline, `F5` atualizar, `Tab`, `Enter`, `Delete` com
  confirmação, `Ctrl+X`/`Ctrl+V`, `Ctrl+Z`, `Ctrl+P`, `Ctrl+S`, busca rápida por digitação)
  sempre funcionais; `handle_shortcuts` é bloqueado quando há modal aberto (`has_open_modal`).
- Janela e preferências: a janela principal abre centralizada (`centered: true`) e o painel local
  inicia na Área de Trabalho do usuário (`default_local_dir`). Tema (`dark`/`light` com transição
  suave em ~180 ms via `Theme::at`, sem branco puro estourado), idioma (`pt`/`en`) e
  `ignored_version` persistem em `%LOCALAPPDATA%\FileRSK\prefs.ini` (compatível com o `[INI]`
  do instalador Inno Setup).
- Modais e popups: abrem centralizados com `.pivot(Align2::CENTER_CENTER).default_pos(...)` —
  **nunca** use `.anchor(...)` fixo, para o usuário poder arrastar qualquer modal livremente.
  Botões secundários (`Fechar`/`Cancelar`) em modais usam `widgets::outline_button`.
- Atualizações: verificação assíncrona e silenciosa no startup em `crates/app/src/updater.rs`
  (`HEAD /releases/latest` com `rustls`), exibindo faixa discreta no topo sem auto-update
  silencioso.
- Tema e ícones: Phosphor via `egui-phosphor` (subset); sem gradientes, sombras pesadas ou
  animações longas; tipografia Segoe UI Variable via provider do sistema.
- Empacotamento e versão: `FileDescription = "FileRSK"` em `crates/filersk/build.rs` (nome
  limpo no Gerenciador de Tarefas), ícone embutido via `winresource`, instalador per-user em
  `installer/filersk.iss`, e versão do workspace (`Cargo.toml` + `README.md` + `filersk.iss`)
  incrementada a cada release com tag `v*`.
- Identidade visual: `id.visual/` guarda os originais; `assets/` guarda os derivados embutidos
  (`icon.ico`, `icon-256.rgba`, `logo-512x256.rgba`). Nunca carregue ícone de disco em runtime:
  use `crates/ui/src/assets.rs` (`include_bytes!`). Trocar o logo exige regenerar `assets/`
  (script no `README.md`) e manter os testes de tamanho do módulo `assets` verdes.

---

## 7. Segurança

- Credenciais: `keyring-core` + `windows-native-keyring-store` (Credential Manager). O SQLite
  guarda apenas `credential_ref`. `secrecy`/`zeroize` para segredos em RAM.
- TLS: `rustls` + `rustls-platform-verifier` (store do Windows). Validação de hostname e cadeia
  **sempre** ligada. Modo inseguro só por site, explícito, com aviso visual permanente.
- FTPS: `AUTH TLS` → `PBSZ 0` → `PROT P`; reuso de sessão TLS na conexão de dados (exigido por
  vsftpd/FileZilla Server). Um `ClientConfig` por conexão de controle.
- Nomes remotos são **não confiáveis**: ao salvar localmente, rejeite `..`, caminho absoluto,
  drive letter, `:`, nomes reservados (`CON`, `PRN`, `AUX`, `NUL`, `COM1`…), pontos/espaços finais
  e caracteres de controle. Trate colisão case-insensitive e caminho > 260 chars (`\\?\`).
- Rejeite CR/LF/NUL em caminhos e credenciais (command injection no protocolo).
- PASV: use o IP do peer de controle por padrão; o IP retornado no `227` só com workaround
  explícito de NAT.
- Symlinks remotos não são seguidos para fora do diretório de destino.
- `cargo-deny`: allowlist de licenças, `openssl` banido (usar rustls), advisories em deny.

---

## 8. Testes

| Camada | O que cobre | Ferramenta |
|---|---|---|
| Unit | parser de resposta, `LIST` Unix/DOS, `MLSD`, sanitização de path, política de conflito, backoff | `#[test]`, fixtures |
| Property | parser nunca entra em panic; round-trip de path; limites de linha | `proptest` |
| Integração | login, listagem, upload/download, resume, cancelamento, timeout, FTPS | `libunftp` + `rcgen` local |
| Store | migrações, recuperação após crash simulado, fencing de `attempt_id` | `rusqlite` em `tempdir` |
| UI | lógica de `DirModel`, sort/filter/seleção, ações de teclado | `egui_kittest` (quando estável) |
| Manual | checklist de release em VM Windows limpa | roteiro em `docs/` |

Regras:

- Todo bug corrigido ganha teste de regressão que falha antes e passa depois.
- Teste determinístico: sem relógio real, sem rede externa, sem ordem de execução implícita.
- Não teste wiring, getter, default incidental ou "não lançou erro". Teste comportamento observável.
- Fixtures de servidores reais (vsftpd, FileZilla Server, IIS) versionadas em `tests/fixtures/`.

---

## 9. Performance

- Meça antes de otimizar; registre o número no PR (`cargo bench`, `cargo bloat`, contagem de RSS).
- Hot paths: cópia de bytes de transferência, parse de listagem, render de tabela, progresso.
- Proibido no hot path: `format!` por chunk, `clone()` de `Vec<Entry>`, alocação por linha visível,
  `String` para comparar nome, syscall por arquivo em loop quando dá para agrupar.
- `format!` de tamanho/data acontece **uma vez** na listagem, não por frame.
- Regressão de budget bloqueia merge: binário, RSS ocioso, startup, frame com 100k itens.

---

## 10. Git e revisão

- Commits convencionais com escopo e mensagem em **pt-BR**, imperativo, < 100 chars:
  `feat(fila): adiciona retomada de upload`, `fix(ui): corrige seleção com Shift`.
- Um commit = uma mudança lógica. Sem misturar reformatação com comportamento.
- Nunca commitar: `target/`, `*.part`, banco local, logs, credenciais, `.env`.
- PR descreve: problema, decisão, trade-off, comandos de verificação e resultado.
- Não faça commit/push sem pedido explícito do usuário.

---

## 11. Definition of Done

Uma tarefa só termina quando **todos** forem verdadeiros:

- [ ] Comportamento pedido implementado de ponta a ponta (sem stub, mock ou TODO).
- [ ] Teste que cobre o comportamento (novo ou existente atualizado).
- [ ] `just fmt`, `just lint`, `just test`, `just deny` verdes — comandos e resultados citados na resposta.
- [ ] Nenhum budget de performance regredido (ou regressão justificada e aprovada).
- [ ] Documentação atualizada quando o comportamento visível mudou (`README.md`, `docs/ARCHITECTURE.md`).
- [ ] Sem segredo em log/DB; caminhos remotos sanitizados; TLS verificado.
- [ ] Sem warning novo; sem dependência nova sem justificativa.
- [ ] Resposta termina com a linha exigida (abaixo).

---

## 12. Protocolo para agentes de IA

**Antes de editar**

1. Leia `AGENTS.md` e `docs/ARCHITECTURE.md`; inspecione o código real (não presuma).
2. Identifique crates afetadas e o contrato `Command`/`Event` tocado.
3. Para 3+ passos, crie `todo` com itens verificáveis.
4. Se a mudança for estrutural (novo crate, nova dependência, novo estado, novo protocolo),
   proponha um ADR em `docs/ARCHITECTURE.md` antes de codar.

**Durante**

5. Faça a menor mudança que resolve o problema. Sem refactor de carona, sem "melhorias" vizinhas.
6. Não altere arquivos não relacionados. Mudança inesperada no repo é do usuário: adapte-se.
7. Não rode checks entre edições; termine a leva de edições primeiro.

**Depois**

8. Rode o check mais barato que cobre a mudança; depois `just ci` quando aplicável.
9. Reporte **exatamente** os comandos rodados e o resultado. Não afirme verificação que não rodou;
   marque inferência como `[INFERENCE]`.
10. Atualize docs apenas quando o comportamento documentado mudou. Sem changelog de sessão.
11. **Toda saída de agente termina com a linha exata:**

```
Entregue conforme agents e archicture
```

**Proibido**: inventar saída de comando, declarar "pronto" sem verificação, instalar dependência
sem necessidade, usar `unwrap` para "resolver" erro, silenciar falha de teste, reduzir escopo sem
aprovação explícita.

---

## 13. Checklist rápido (copie no PR)

```
[ ] li AGENTS.md e docs/ARCHITECTURE.md
[ ] mudança mínima, sem refactor de carona
[ ] core headless preservado; UI sem I/O bloqueante
[ ] tabela virtualizada; progresso a 10 Hz
[ ] erros tipados; sem unwrap/expect/panic
[ ] credenciais no keyring; nada sensível em log
[ ] teste de comportamento + regressão se bug
[ ] just fmt && just lint && just test && just deny
[ ] budgets medidos (se hot path)
[ ] docs atualizados (se comportamento visível)
[ ] resposta termina com "Entregue conforme agents e archicture"
```

---

## 14. Referências de pesquisa

- Rust 2024 / edition guide — https://doc.rust-lang.org/edition-guide/rust-2024/
- rustfmt configurações — https://github.com/rust-lang/rustfmt/blob/main/Configurations.md
- Clippy lint index — https://rust-lang.github.io/rust-clippy/master/index.html
- Cargo profiles — https://doc.rust-lang.org/cargo/reference/profiles.html
- nextest (sem doctests) — https://nexte.st/docs/ ; https://github.com/nextest-rs/nextest/issues/16
- cargo-deny — https://embarkstudios.github.io/cargo-deny/
- suppaftp — https://docs.rs/suppaftp/ ; session reuse: https://github.com/veeso/suppaftp/issues/93
- RFC 3659 (MLSD/SIZE/REST) — https://www.rfc-editor.org/rfc/rfc3659
- RFC 4217 (FTPS) — https://www.rfc-editor.org/rfc/rfc4217
- vsftpd.conf (`require_ssl_reuse`, timeouts) — https://man.archlinux.org/man/vsftpd.conf.5
- egui — https://github.com/emilk/egui ; AccessKit — https://github.com/emilk/egui/blob/main/docs/accessibility.md
- egui 100k-row benchmark — https://github.com/GoldStrikeArch/rust-gui-desktop-ecosystem-state
- tokio `CancellationToken`/`TaskTracker` — https://docs.rs/tokio-util
- Windows long paths — https://learn.microsoft.com/windows/win32/fileio/maximum-file-path-limitation
