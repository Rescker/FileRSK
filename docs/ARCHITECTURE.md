# ARCHITECTURE.md — FileRSK

> Documento canônico de arquitetura. Toda mudança estrutural (novo crate, dependência, estado,
> protocolo ou decisão de UI) exige um **ADR** neste arquivo, seguindo o template do §17.
> Regras de processo e estilo ficam em [`../AGENTS.md`](../AGENTS.md).

**Status:** proposta inicial (greenfield) · **Última revisão:** 2026-12-03 · **Alvo:** Windows 10/11 x64

---

## 1. Visão

FileRSK é um cliente **FTP/FTPS** desktop com painel duplo, fila de transferências persistente e
interface moderna e clean. O objetivo não é clonar FileZilla em número de abas e plugins: é entregar
o fluxo diário de transferência — conectar, navegar, enfileirar, transferir, retomar, resolver
conflito — com **menos memória, menos startup e menos cliques**.

### 1.1 Princípios

1. **Core headless e testável.** Protocolo, fila e persistência não conhecem a UI.
2. **A UI é um adaptador.** Envia `Command`, consome `Event`; nunca toca socket ou banco.
3. **Uma conexão de controle, um dono.** Ator por conexão; sem `Mutex` compartilhado em socket.
4. **Navegar nunca espera transferir.** Sessão de navegação reservada + pool de transferência.
5. **Capacidade detectada, não presumida.** `FEAT`/`MLSD`/`REST`/TLS reuse com fallback explícito.
6. **Persistência antes da rede.** Intenção durável antes de abrir dados; crash não perde fila.
7. **Virtualização e amortização.** Tabela só renderiza o visível; formatação e ordenação fora do frame.
8. **Sem segredo em claro.** Credencial só no cofre do SO; log redigido por tipo.

### 1.2 Metas e não-metas

| Meta | Valor | Não-meta (por ora) |
|---|---:|---|
| Binário release | ≤ 12 MiB (limite 20) | < 5 MiB (sacrificaria robustez) |
| RSS ocioso | ≤ 80 MB (limite 120) | < 30 MB |
| Startup | ≤ 300 ms (limite 500) | instantâneo |
| Listagem 100k itens | ≤ 150 MB, frame ≤ 8 ms | milhões de itens |
| Conexões simultâneas | 10 globais (configurável) | centenas |
| Protocolos | FTP, FTPS explícito/implícito | SFTP/S3/WebDAV no MVP |

---

## 2. Decisões de stack (resumo)

Versões são **referência de dez/2026**; confirme no crates.io antes de pinar (ver ADR-010).

| Camada | Escolha | Versão ref. | Motivo | Alternativas rejeitadas |
|---|---|---|---|---|
| UI | `egui` + `eframe` + `egui_extras` | 0.38.0 | tabela virtualizada e DnD nativos, binário ~10 MiB, sem WebView | iced (tabela manual), Slint (licença/DSL), Tauri (WebView, ~480 MB pico) |
| Runtime | `tokio` multi-thread | 1.54.1 | IO async maduro, cancelamento, timers | async-std (menos ecossistema), threads puras (cancelamento difícil) |
| FTP/FTPS | `suppaftp` (`tokio-rustls-ring` + `deprecated`) | 13.1.0 | único cliente FTP mantido; MLSD/REST/EPSV/FTPS | `ftp`/`async-ftp`/`ftp-client` (abandonados) |
| TLS | `rustls` + `rustls-platform-verifier` | 0.23.48 / 0.7.1 | session reuse (exigido por vsftpd), store do Windows, sem OpenSSL | native-tls (sem reuse), OpenSSL (DLL/FFI) |
| Fila | `rusqlite` (`bundled`) + WAL | 0.43.0 | escrita sequencial, writer único, sem camada async | `sqlx` (overhead async desnecessário) |
| Credenciais | `keyring` (`windows-native`) | 3.6.3 | Credential Manager nativo; a API all-in-one com feature restrita não arrasta stores de Linux | `keyring-core` + store separado (mais peças para o mesmo resultado) |
| Segredos em RAM | `secrecy` + `zeroize` | 0.10 / 1.9 | `Debug` redigido, wipe no drop | `String` pura |
| Erros | `thiserror` (lib) + `anyhow` (bin) | 2 / 1 | erro tipado no domínio, contexto na borda | `anyhow` em tudo |
| Log | `tracing` + `tracing-subscriber` + `tracing-appender` | 0.1 / 0.3 | spans estruturados, rotação | `log` + `env_logger` |
| Dialogs | `rfd` | 0.18.0 | nativo Windows, `set_parent` para z-order | dialog customizado |
| Ícones | `egui-phosphor` (subset) | 0.15 | glifos Phosphor, recorte em compilação (~KB) | PNGs por ícone, Lucide sem crate |
| DnD saída | `drag` | 2.1 | OLE no Windows | sem suporte |
| Ícones de arquivo | `file_icon_provider` | 1 | ícone nativo via shell | mapa fixo por extensão |
| Ordenação | `natord` | 1.0 | ordem natural (`file2` < `file10`) | `str::cmp` |
| Testes FTP | fixtures de listagem + `libunftp` (v1) | — | parser testado sem rede; servidor local entra nos testes de integração | mock de socket frágil |

**Regra de dependência:** nenhuma crate de UI é dependência de `domain`/`protocol`/`engine`/`store`.
`cargo deny check` barra `openssl` e licenças fora da allowlist.

---

### 2.1 Alvo de compilação

O workspace compila em **`x86_64-pc-windows-gnu`** com MinGW-w64 (WinLibs UCRT), sem Visual
Studio Build Tools e sem privilégio de administrador. `rusqlite` com `bundled` compila SQLite via
`cc`, portanto `gcc.exe` e `ar.exe` precisam estar no PATH. O código não tem dependência de alvo;
trocar para `x86_64-pc-windows-msvc` é só mudar `rust-toolchain.toml` (e ter o toolchain MSVC).

## 3. Workspace

```
filersk/
├─ Cargo.toml                 # workspace, lints, profiles
├─ rust-toolchain.toml        # stable pinada
├─ rustfmt.toml
├─ deny.toml
├─ .cargo/config.toml         # build.warnings = "deny"
├─ justfile
├─ crates/
│  ├─ domain/                 # tipos, IDs, políticas, comparação — zero IO
│  ├─ protocol/               # FTP/FTPS: parser, comandos, TLS, proxy, listing
│  ├─ engine/                 # sessões, scheduler, workers, progresso
│  ├─ store/                  # SQLite: sites, fila, attempts, migrações
│  ├─ app/                    # AppCore, Command/Event, config, ciclo de vida
│  ├─ ui/                     # egui: painéis, tabela, tema, i18n, atalhos
│  └─ filersk/                # binário: wiring, logging, single-instance
├─ tests/                     # integração + fixtures de servidores reais
├─ benches/                   # criterion (parser, sanitizer, scheduler)
├─ docs/                      # roteiro manual, ADRs futuros
└─ assets/                    # ícones, fontes, manifestos
```

```mermaid
flowchart TD
    domain["domain<br/>tipos · IDs · políticas"]
    protocol["protocol<br/>FTP/FTPS · parser · TLS"]
    store["store<br/>SQLite · fila · migrações"]
    engine["engine<br/>sessões · scheduler · workers"]
    app["app<br/>AppCore · Command/Event"]
    ui["ui<br/>egui · tema · tabelas"]
    bin["filersk<br/>binário"]

    domain --> protocol
    domain --> store
    protocol --> engine
    store --> engine
    engine --> app
    store --> app
    app --> ui
    app --> bin
    ui --> bin
```

Regras:

- `domain` não importa nenhuma outra crate do workspace.
- `protocol` não importa `store`, `app` ou `ui`.
- `engine` não importa `app` ou `ui`; recebe dependências por trait/parâmetro.
- `ui` não importa `protocol`/`engine` diretamente: fala só com `app`.
- Sem ciclos. `cargo deny` + revisão garantem.

---

## 4. Modelo de execução

```mermaid
flowchart LR
    UI["UI thread<br/>egui · 60 fps"] -- "Command (mpsc 1024)" --> Core["AppCore<br/>supervisor"]
    Core -- "Event (broadcast 1024)" --> UI
    Core -- "ProgressSnapshot (watch, 10 Hz)" --> UI
    Core --> Sched["QueueSupervisor<br/>prioridade · slots · retry"]
    Sched --> Sem["Semaphore por site<br/>global/direção"]
    Sem --> W1["TransferWorker 1<br/>tokio task"]
    Sem --> WN["TransferWorker N<br/>tokio task"]
    W1 -- "contadores atômicos" --> Hub["ProgressHub"]
    Hub -- "snapshot 10 Hz" --> Core
    Core --> DB[("SQLite writer<br/>thread única · WAL")]
    W1 -- "persist intent/result" --> DB
    Core --> Log["tracing appender<br/>%LOCALAPPDATA%"]
```

- **UI thread**: apenas `egui::update`, sem I/O. Recebe eventos e chama `request_repaint`.
- **Runtime tokio**: 2–8 workers; cada conexão de controle é um ator com mailbox `mpsc(64)`.
- **Writer SQLite**: thread dedicada com uma conexão; group commit (~50 ms/64 eventos).
- **Blocking pool**: hash, compressão e `std::fs` pesado via `spawn_blocking`.
- **Shutdown**: `CancellationToken` raiz → cancela árvore → `TaskTracker` aguarda ≤ 10 s → fecha banco.

### 4.1 Contratos

```rust
pub enum Command {
    Connect(SiteId),
    Disconnect(SessionId),
    Navigate { pane: Pane, path: RemotePath },
    ListDir { session: SessionId, path: RemotePath, generation: u64 },
    CreateDir(RemotePath),
    CreateFile(RemotePath),
    Rename { from: RemotePath, to: RemotePath },
    MoveRemote { items: Vec<RemotePath>, target_dir: RemotePath },
    DeleteRemote { items: Vec<(RemotePath, bool)> },
    Chmod { path: RemotePath, mode: u32 },

    Enqueue(EnqueueRequest),
    PauseItem(ItemId),
    ResumeItem(ItemId),
    CancelItem(ItemId),
    RetryItem(ItemId),
    RemoveItem(ItemId),
    SetPriority { items: Vec<ItemId>, priority: Priority },
    SetQueueRunning(bool),
    SetConcurrency(ConcurrencyLimits),
    SetBandwidthLimit { direction: Direction, bps: Option<u64> },

    ResolveConflict { item: ItemId, decision: ConflictDecision, apply_to_all: bool },
    LoadSites,
    SaveSite { site: Site, password: Option<String> },
    DeleteSite(SiteId),
    LoadRecents,
    ClearRecents,
    Shutdown,
}

pub enum Event {
    Session(SessionEvent),
    Listing { generation: u64, path: RemotePath, entries: Arc<Vec<Entry>> },
    Transfer(TransferEvent),
    Progress(Arc<ProgressSnapshot>),
    Queue(QueueEvent),
    Conflict(ConflictPrompt),
    Log(LogLine),
    AppError(AppError),
    Sites(Vec<Site>),
    Recents(Vec<RecentConnection>),
}
```

Implementação atual: `mpsc::unbounded_channel` para comandos (UI nunca bloqueia), `mpsc(1024)`
para eventos do engine e `std::sync::mpsc` para o núcleo → UI. Migrar para `mpsc(1024)` +
`try_send` com descarte de progresso é refinamento de v1, quando houver carga real.

- `mpsc::channel<Command>(1024)`: UI → core; se cheio, a UI aguarda sem travar a pintura.
- `broadcast::channel<Event>(1024)`: eventos discretos; consumidor atrasado recebe `Lagged` e relê snapshot.
- `watch::channel<Arc<ProgressSnapshot>>`: sempre o último valor; sem fila crescendo.
- `oneshot`: respostas pontuais (ex.: resultado de `ListDir`).

---

## 5. Sessões e conexões

`SessionManager` mantém, por site:

- 1 `browser_session` lazy (listar/navegar);
- `idle_transfer_sessions: Vec<SessionHandle>` reutilizáveis (TTL 30–60 s);
- `active_transfers`, `effective_max_connections`;
- cache de capacidades (`FEAT`) com TTL.

Regras:

1. `site.max_connections` é o total do site; a sessão de navegação reserva 1. Com limite 1, a
   transferência empresta a sessão de navegação e a UI avisa que navegar ficará bloqueado.
2. `acquire_transfer()` espera em `Notify`; item sem slot fica `WaitingSlot` (não consome worker).
3. `release_transfer(handle, healthy)`: mantém ocioso se saudável e dentro do TTL; senão fecha.
4. Sequência de conexão:
   `TCP → proxy → TLS (implícito ou AUTH TLS) → login → FEAT → OPTS UTF8 ON → TYPE I →
   PBSZ 0/PROT P → CWD`.
5. `421 Too many connections`: reduz `effective_max_connections` para `max(1, active-1)`,
   cooldown 30–60 s, recomposição gradual. Não consome o orçamento normal de retry.
6. Reconexão: invalida sessão, cria nova, reautentica, restaura `CWD`/`TYPE`/TLS, retoma via `REST`.
   Falha de autenticação ou certificado **não** reconecta em loop.
7. Keep-alive: `NOOP` a cada 30–60 s apenas em conexão ociosa; falha → descarta e recria.
8. Toda operação tem timeout explícito (`tokio::time::timeout`); `suppaftp` não tem read/write timeout.

---

## 6. Protocolo FTP/FTPS

### 6.1 Parser e listagem

- Resposta: código de 3 dígitos, multiline `123-` até `123 `; limite de linha e timeout.
- **MLSD primeiro** (fatos `type`, `size`, `modify`, `perm`, `unique`); fallback `LIST` (Unix/DOS)
  e `NLST`. O parser de `LIST` é best-effort e vive em `protocol::listing` com fixtures.
- Rejeitar CR/LF/NUL em caminho/credencial (command injection).
- `SIZE` só é confiável em `TYPE I`; sempre enviar `TYPE I` antes. `SIZE 550` não significa
  "inexistente".
- `MDTM` é UTC; `LIST` costuma ser hora local → aplicar `time_offset` do site e comparar com
  tolerância (2 s FAT, 60 s precisão de minuto). Tamanho é o sinal forte.

### 6.2 Conexão de dados

- **EPSV primeiro** (IPv6/NAT), `PASV` como fallback; sem fallback automático no `suppaftp`,
  implementar no `protocol`.
- PASV: usar o IP do peer de controle por padrão; `set_passive_nat_workaround(true)` só por site.
- Ativo (`PORT`/`EPRT`) apenas como fallback manual, com timeout e `ActivePeerCheck`.
- FTPS: `AUTH TLS` → `PBSZ 0` → `PROT P`; handshake na conexão de dados com **reuso de sessão**.
  Um `ClientConfig` rustls **por conexão de controle** (cache é indexado por server name; pool
  compartilhado pode retomar sessão errada e receber `425`).
- TLS 1.3: tickets podem expirar; se `425 session not resumed`, tentar TLS 1.2 e/ou reconectar o
  controle antes da transferência.
- Sempre chamar `TransferStream::finish().await` (o drop async não envia `close_notify`).

### 6.3 Transferência e retomada

- Download: escrever em `.part`, `REST offset` + `RETR`, renomear ao final.
- Upload: `REST offset` + `STOR` no temporário remoto; `RNFR`/`RNTO` no final (atômico).
  Se `REST` não for anunciado em `FEAT`, **não retomar**: reiniciar (REST ignorado trunca).
- `REST` precisa ser o último comando antes de `RETR`/`STOR`; qualquer comando no meio pode
  invalidar o offset.
- ASCII (`TYPE A`) **nunca retoma**: offset de bytes na rede ≠ arquivo local.
- Cancelamento: token → fecha data socket → descarta a conexão de controle (mais confiável que
  `ABOR`, que muitos servidores ignoram). O `.part` permanece para retomada.
- Upload atômico preserva o arquivo antigo até o rename.

### 6.4 Códigos de resposta

| Código | Ação |
|---|---|
| `125`/`150` | transferência iniciando; seguir lendo/escrevendo |
| `226`/`250` | concluída; `finish()` |
| `421` | serviço fechando; reconectar, reduzir concorrência |
| `425` | dados não abriram; tentar EPSV/PASV, checar NAT/firewall/session reuse |
| `426` | transferência abortada; retomar com `REST` se suportado, senão reiniciar |
| `450`/`451`/`452` | transitório; retry com backoff |
| `530` | autenticação; falhar, pedir credencial, sem loop |
| `550`/`553` | permissão/arquivo; falhar com erro acionável |
| `500`/`502` | comando não suportado; fallback (MLSD→LIST, SIZE→MLSD) |

### 6.5 Robustez de rede

- Timeouts: connect ≤ 15 s, resposta de comando ≤ 30 s, idle de dados ≤ 60 s, transferência sem
  progresso ≤ 60 s.
- `TCP_NODELAY` na conexão de controle; buffer de socket 256 KiB quando o SO permitir.
- `NOOP` não faz pipelining: o canal de controle é serializado.
- Proxy (v1): HTTP CONNECT e SOCKS5 via stream customizado (`connect_with_stream`).

### 6.6 Operações de arquivo

| Operação | Comando | Regras |
|---|---|---|
| criar diretório | `MKD` | caminho normalizado; erro `550` é acionável |
| remover diretório | `RMD` | só vazio; confirmação explícita |
| remover arquivo | `DELE` | confirmação; nunca em lote sem "aplicar a todos" |
| renomear/mover | `RNFR`/`RNTO` | destino não pode existir (ou sobrescrever conforme política) |
| atributos | `SITE CHMOD` (v1) | mostrar octal; validar 0–7777 |
| timestamps | `MFMT` (v1) | opcional; falha não aborta a transferência |

Toda operação destrutiva (delete, overwrite, rename com destino existente) passa por confirmação
ou política explícita; nunca há "delete silencioso" disparado por duplo clique.

---

## 7. Fila de transferência

### 7.1 Máquina de estados

```mermaid
stateDiagram-v2
    [*] --> Queued: enqueue
    Queued --> WaitingSlot: sem slot
    WaitingSlot --> Checking: slot livre
    Queued --> Checking: slot livre
    Checking --> AwaitingDecision: conflito + Ask
    AwaitingDecision --> Running: overwrite/resume/rename
    AwaitingDecision --> Skipped: skip
    Checking --> Running: ok ou política automática
    Running --> Pausing: pause
    Pausing --> Paused: offset persistido
    Paused --> Queued: resume
    Running --> RetryWait: erro transitório
    RetryWait --> Queued: backoff
    Running --> Cancelling: cancel
    Cancelling --> Cancelled
    Running --> Completed: verificado
    Running --> Failed: permanente
    Queued --> Paused: pause
    Queued --> Cancelled: cancel
    Paused --> Cancelled: cancel
    Completed --> Queued: retry explícito
    Failed --> Queued: retry explícito
    Cancelled --> Queued: retry explícito
```

### 7.2 Invariantes

1. `Running` ⇒ exatamente um `attempt_id` ativo; resultado de worker antigo é rejeitado por fencing
   (`WHERE state='running' AND attempt_id=?`).
2. Estado terminal é absorvente; retry explícito sempre cria **nova** tentativa e zera `bytes_done`.
3. `bytes_done` é monotônico dentro da tentativa.
4. `Completed` exige verificação de tamanho e, em upload, rename concluído.
5. Estado é persistido **antes** do evento correspondente.
6. Nenhum item terminal segura slot ou sessão.
7. Pausa preserva `resume_offset`; retomada revalida tamanho/mtime de origem e destino.
8. Cancelamento é idempotente.
9. Limites global/direção/site nunca são excedidos.
10. `TYPE A` ⇒ `resume_offset = 0`.

### 7.3 Persistência

SQLite local em `%LOCALAPPDATA%\FileRSK\queue.db`; WAL nunca em share de rede.

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;       -- transições duráveis
PRAGMA busy_timeout = 5000;
PRAGMA foreign_keys = ON;
PRAGMA wal_autocheckpoint = 1000;
```

| Tabela | Papel | Campos-chave |
|---|---|---|
| `sites` | perfis de conexão | `id`, `protocol`, `host`, `port`, `username`, `credential_ref`, `max_connections`, `time_offset_sec` |
| `queue_items` | intenção de transferência | `id`, `seq`, `site_id`, `direction`, `local_path`, `remote_path`, `size_bytes`, `source_mtime`, `state`, `priority`, `attempt`, `attempt_id`, `bytes_done`, `resume_offset`, `temp_path`, `error_class`, `version` |
| `transfer_attempts` | histórico/fencing | `id`, `item_id`, `attempt_no`, `session_id`, `bytes_start/end`, `outcome`, `error_class` |
| `queue_events` | auditoria/outbox | `item_id`, `attempt_id`, `kind`, `payload_json`, `created_at` |
| `queue_meta` | contadores | `next_seq`, `schema_version` |

- IDs: `SiteId`/`ItemId`/`AttemptId`/`BatchId` em **UUIDv7** (newtypes); `SessionId` efêmero.
  Ordem da fila é `seq` (reordenável), nunca UUID.
- Escrita: uma thread, uma conexão, **group commit** (até 50 ms/64 eventos, um fsync).
- Progresso de todas as transferências entra na mesma transação (~1 fsync/s).
- Migração: `PRAGMA user_version` + backup `VACUUM INTO` antes; migração em transação.
- Single instance: lock file no `data_dir`; segunda instância avisa e encerra.

### 7.4 Recuperação após crash

| Estado persistido | Ação no startup |
|---|---|
| `Queued`, `WaitingSlot`, `RetryWait` | permanece; scheduler reavalia |
| `Checking`, `Running`, `Pausing` | volta para `Queued`; `attempt_id` órfão é descartado |
| `Paused` | permanece pausado com `resume_offset` |
| `Cancelling` | vira `Cancelled` |
| `Completed`/`Failed`/`Skipped` | permanece terminal |

Ao retomar, revalidar origem (tamanho/mtime) e destino; divergência → reiniciar ou falhar conforme
política, nunca "continuar cego".

### 7.5 Conflitos

Decisões: `Ask`, `Overwrite`, `OverwriteIfNewer`, `OverwriteIfDifferentSize`,
`OverwriteIfDifferentSizeOrNewer`, `Resume`, `Rename`, `Skip`. Política por direção, por site e
override por item; `apply_to_all` dentro do batch. Comparação por tamanho + data; checksum é v2.

---

## 8. UI

### 8.1 Layout

```
┌──────────────────────────────────────────────────────────────────────────┐
│ [logo] FileRSK   Host [____________] User [_______] [Conectar]      ⚙    │
├───────────────────────────────┬──────────────────────────────────────────┤
│ LOCAL  C:\Users\...     [↑][⟳]│ REMOTO  /var/www        [↑][⟳]  [TLS]    │
│ ┌───────────────────────────┐ │ ┌──────────────────────────────────────┐ │
│ │ Nome        Tam.   Data   │ │ │ Nome          Tam.    Data           │ │
│ │ ..                        │ │ │ ..                                   │ │
│ │ pasta/                    │ │ │ public_html/                         │ │
│ │ arquivo.zip 12,4 MB 03/12 │ │ │ index.php    2,1 kB  01/12           │ │
│ └───────────────────────────┘ │ └──────────────────────────────────────┘ │
├───────────────────────────────┴──────────────────────────────────────────┤
│ Fila · 3 ativas · 12 na fila · 4,2 MB/s ↑ · 1,1 MB/s ↓   [⏸] [✕] [▾]    │
│ arquivo.zip → /var/www   ████████░░ 78%   3,2 MB/s   00:04              │
├──────────────────────────────────────────────────────────────────────────┤
│ ● Conectado · FTPS · Binário · 2/10 conexões · 12 itens · [Log]          │
└──────────────────────────────────────────────────────────────────────────┘
```

### 8.2 Design system

Tokens em `crates/ui/src/theme.rs`; widgets não usam literais.

| Token | Claro | Escuro | Uso |
|---|---|---|---|
| `bg.app` | `#EEF1F5` | `#0B0E13` | fundo da janela |
| `bg.panel` | `#FFFFFF` | `#12161D` | painéis e cartões |
| `bg.elevated` | `#F7F9FC` | `#171C25` | janelas, menus, cabeçalho |
| `bg.hover` | `#E8EDF4` | `#1B222C` | hover de linha |
| `bg.selected` | `#D7E6FF` | `#1E3A5F` | seleção |
| `border` | `#DDE3EB` | `#232A35` | divisórias 1 px |
| `fg.primary` | `#1B1F24` | `#E6EAF2` | texto |
| `fg.muted` | `#5E6A7A` | `#8B95A5` | secundário |
| `accent` | `#2563EB` | `#4C8DFF` | ação primária, progresso |
| `success` | `#12805C` | `#3DDC97` | concluído, TLS |
| `warning` | `#B45309` | `#F5A524` | conflito/pausa |
| `error` | `#C0362C` | `#FF6B6B` | falha |

- Grade de 4 px; espaçamentos 4/8/12/16/24; raio 10 px em cartões e 6 px em controles;
  borda 1 px. Tabela com faixa alternada (`bg.stripe`) e seleção de linha inteira.
- Tipografia: Segoe UI Variable (Windows), fallback do provider de fontes do sistema; base
  13 px, título 15 px, mono 12 px para log. Altura de linha da tabela: 28 px.
- Ícones Phosphor (`egui-phosphor`, subset compilado) centralizados pela fonte; sem emoji na UI.
- Sem gradientes, sem sombra pesada, animação ≤ 120 ms. Tema segue o SO, com override manual.

### 8.3 Modelo de diretório

```rust
pub struct Entry {
    pub name: Arc<str>,
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub is_dir: bool,
    pub size_text: Arc<str>,   // formatado uma vez
    pub date_text: Arc<str>,
    pub kind_text: Arc<str>,
}

pub trait DirRow {
    fn name(&self) -> &str;
    fn is_dir(&self) -> bool;
    fn size(&self) -> u64;
    fn modified(&self) -> Option<i64>;
    fn size_text(&self) -> &str;
    fn date_text(&self) -> &str;
}

pub struct DirModel<E> {
    entries: Vec<E>,                // trocado inteiro quando o listing chega
    view: Vec<u32>,                 // índices filtrados/ordenados (posição da tabela)
    positions: Vec<u32>,            // índice de origem → posição na visão
    selection: BTreeSet<u32>,       // índices de origem: sobrevive a ordenar/filtrar
    anchor: Option<u32>,
    cursor: Option<u32>,
    sort: SortKey,
    ascending: bool,
    filter: String,
}
```

- `view` é reconstruído no evento de listing/filtro/sort, **não** por frame.
- Tabela usa `TableBuilder::body.rows`; só linhas visíveis viram widgets.
- Colunas: Nome, Tamanho, Modificado. Cabeçalho clicável ordena (clique alterna direção);
  pastas primeiro; ordenação natural.
- Seleção: clique, Ctrl+clique (alterna), Shift+clique (intervalo pela visão), Ctrl+A;
  âncora e cursor preservados; setas, Home/End e PageUp/PageDown navegam.
- Ícones de pasta/arquivo desenhados com `painter` (sem dependência de shell no MVP).

### 8.4 Interação

- Duplo clique: entra em pasta / transfere arquivo. Enter idem, no painel ativo (`Tab` alterna).
- Menu de contexto da linha: abrir/transferir, copiar nome/caminho, selecionar tudo, atualizar.
- Filtro por nome em cada painel, case-insensitive e sem alocar por item.
- Seleção de linha inteira com faixa alternada; rodapé mostra itens, selecionados e bytes.
- DnD interno: payload `DragFiles { paths, direction }`; drop em pasta move/transfere; drop no
  vazio usa o diretório atual. DnD do SO de entrada via `raw.dropped_files`; saída via `drag`.
- Fila: arrastar para reordenar; prioridade por menu de contexto; pausar/retomar/cancelar por item;
  divisória arrastável, com teto de 55% da altura para nunca cobrir o painel duplo.
- Rodapé de cada painel mostra o total de itens e, havendo seleção, o tamanho selecionado;
  a contagem de selecionados fica só na barra de status.
- Senha: campo mascarado com botão de olho (mostrar/ocultar) dentro do formulário de conexão.
- Botões de ícone têm contorno cinza permanente; hover/clique mudam fundo e contorno, sem halo
  colorido. O seletor de pasta é owned pela janela principal (`rfd::FileDialog::set_parent`),
  então abre à frente do app.
- Diálogo de conflito: origem/destino lado a lado, tamanho/data, ações e "aplicar a todos".
- Status bar: conexão, TLS, conexões usadas/limite, itens na fila, velocidades agregadas e
  seleção do painel ativo; botão oculta/reexibe o painel da fila.
- Log: janela com filtro por nível, limpar e rolagem fixa no fim.
- Conexões recentes: menu no topo e atalhos no painel remoto vazio; religar preenche o formulário
  e usa a credencial do perfil salvo quando existir.

### 8.5 Atalhos essenciais

Implementados no MVP atual (funcionam fora de campos de texto):

| Tecla | Ação | Tecla | Ação |
|---|---|---|---|
| `Tab` | alternar painel ativo | `Enter` | abrir pasta / transferir arquivo |
| `F2` | renomear item inline | `F5` | atualizar painel ativo |
| `Del` | excluir item(ns) com confirmação | `Esc` | limpar seleção / cancelar arraste |
| `Ctrl+A` | selecionar tudo no painel | `Ctrl+S` | salvar site atual |
| `Ctrl+X` / `Ctrl+V` | recortar e colar itens | `Ctrl+Z` | desfazer mover/renomear |
| `Ctrl+P` | pausar/retomar fila | `↑` / `↓` | mover cursor |
| `Shift+↑/↓` | estender seleção | `Home` / `End` | primeiro / último |
| `PageUp/PageDown` | página acima/abaixo | duplo clique | abrir/transferir |
| arrastar e soltar | mover entre pastas ou transferir | digitar letras | busca rápida na listagem |

Atalhos planejados para o v1 (abas, sincronização) continuam no roadmap;
nenhum deles deve aparecer na UI antes de existir o comando correspondente.

### 8.6 Acessibilidade e i18n

- AccessKit ligado no `eframe`; todo widget customizado fornece `widget_info` (role, label, value).
- Foco visível; navegação por teclado em tabela, fila e diálogos; contraste ≥ 4,5:1.
- Strings pt-BR em `crates/ui/src/i18n`; nenhuma string de UI literal em widget. Estrutura pronta
  para segundo idioma, sem framework pesado no MVP.

### 8.7 Painel local (Windows)

- Drives enumerados via `GetLogicalDrives` (sem polling); UNC (`\\server\share`) suportado.
- `read_dir` uma vez por navegação; nunca por frame. Atributos hidden/system respeitados com
  toggle "mostrar ocultos"; junctions/symlinks exibidos como link e não seguidos por padrão.
- Caminhos > 260 chars: operar com prefixo `\\?\`, exibir com `dunce` (caminho "bonito").
- OneDrive/placeholders: abrir sob demanda; erro de hidratação vira mensagem, não panic.
- Excluir local vai para a Lixeira no v1 (`trash` crate); no MVP, confirmação + `remove_file`.
- Drag do Explorer para o painel remoto inicia upload; drop no painel local move/copia.

---

## 9. Erros, retry e concorrência

### 9.1 Classificação

| Classe | Exemplos | Ação |
|---|---|---|
| `Transient` | timeout, reset, `425`, `426`, `450`–`452` | `RetryWait`, backoff exponencial + jitter |
| `ConnectionsExhausted` | `421` | reduz concorrência, cooldown 30–60 s, retry |
| `Auth` | `530` | `Failed`, pedir credencial, sem loop |
| `Permission` | `550`, `553` | `Failed`, erro acionável |
| `Tls` | certificado/hostname | `Failed`, modo inseguro só explícito |
| `LocalIo` | `ENOSPC`, permissão | `Failed`/pausa, sem retry automático |
| `SourceChanged` | tamanho/mtime divergente | reiniciar ou falhar conforme política |
| `Cancelled` | token | `Cancelled`, limpar temp conforme política |

Backoff: 1, 2, 4, 8… teto 60 s, jitter ±20%, 5 tentativas (configurável). `421` tem orçamento
separado.

### 9.2 Canais e limites

| Uso | Tipo | Regra |
|---|---|---|
| UI → core | `mpsc(1024)` | `send().await`; nunca bloquear pintura |
| core → UI | `broadcast(1024)` | `Lagged` → reler snapshot |
| progresso | `watch(Arc<Snapshot>)` | sempre o último |
| comandos por ator | `mpsc(64)` | backpressure natural |
| concorrência | `Semaphore` | global, por direção, por site |
| shutdown | `CancellationToken` + `TaskTracker` | timeout 10 s |

Proibido: `unbounded_channel`, evento por chunk, `Mutex` em socket, `block_on` na UI.

---

## 10. Segurança

| Ameaça | Mitigação |
|---|---|
| Credencial em disco/log | `keyring` (Credential Manager); `credential_ref` no SQLite; `secrecy`/`zeroize`; log redigido por tipo |
| MITM em FTPS | `rustls` + `rustls-platform-verifier`; hostname/cadeia sempre; insecure só por site com aviso |
| Data connection hijack | session reuse TLS; um `ClientConfig` por controle; validar `425` |
| FTP bounce / NAT | PASV usa IP do peer de controle; workaround de NAT explícito |
| Nome remoto malicioso | sanitização: `..`, absoluto, drive, `:`, reservados, pontos/espaços finais, controle; colisão case-insensitive; `\\?\` |
| Command injection | rejeitar CR/LF/NUL em caminho/credencial |
| Symlink escape | não seguir link para fora do destino |
| Dependência comprometida | `cargo-deny` (advisories, licenças, sources), lockfile versionado, ações CI pinadas por SHA |
| Update adulterado | assinatura de código + checksums; sem auto-update silencioso no MVP |
| Vazamento em crash | panic hook sem dumps com segredo; sem telemetria por padrão |

---

## 11. Observabilidade

- Logs: `%LOCALAPPDATA%\FileRSK\logs\filersk.YYYY-MM-DD.log`, rotação diária, retenção 7 dias.
- Níveis: `error`/`warn`/`info` padrão; `debug` por módulo via config; `trace` nunca por padrão.
- Span por operação: `op`, `site_id`, `session_id`, `item_id`, `attempt_id`, `bytes`, `duration_ms`.
- Nunca logar: `PASS`, token, conteúdo de arquivo, caminho completo de credencial.
- UI: painel de log em memória (ring buffer 5k linhas) + "abrir arquivo".
- Sem telemetria. Diagnóstico é local e exportável pelo usuário (zip de logs + config redigida).

---

## 12. Testes

| Camada | Cobertura | Ferramenta |
|---|---|---|
| Unit | parser de resposta, `LIST` Unix/DOS, `MLSD`, sanitização, conflito, backoff | `#[test]`, fixtures |
| Property | parser nunca panic; round-trip de path; limites | `proptest` |
| Integração | login, listagem, upload/download, resume, cancel, timeout, FTPS, session reuse | `libunftp` + `rcgen` |
| Store | migração, recuperação de crash, fencing, group commit | `rusqlite` + `tempdir` |
| UI | `DirModel` (sort/filter/seleção), atalhos, ações | `egui_kittest` |
| Manual | checklist em VM Windows limpa | `docs/release-checklist.md` |

Determinismo: `tokio::time::pause()` para backoff; sem rede externa; fixtures versionadas de
vsftpd/FileZilla Server/IIS. Bug corrigido = teste de regressão.

---

## 13. Performance

| Orçamento | Alvo | Como medir |
|---|---:|---|
| `.exe` release | ≤ 12 MiB | `cargo build --release` + `ls` |
| RSS ocioso | ≤ 80 MB | Task Manager / `Get-Process` após 60 s |
| RSS 100k itens | ≤ 150 MB | harness com diretório sintético |
| Startup | ≤ 300 ms | evento `App::started` no log |
| Frame 100k | ≤ 8 ms | `egui` frame time / profiling |
| Throughput | ≥ 80% do `lftp` no mesmo link | benchmark local com `libunftp` |
| CPU ocioso | < 1% | Task Manager |

Hot paths e regras:

- Transferência: buffer 256 KiB reutilizado; `read`/`write_all` direto; sem `format!` por chunk.
- Listagem: parse uma vez; `Arc<Vec<Entry>>`; formatação de tamanho/data no parse.
- UI: `view` pré-computado; nenhum `clone` de `entries` por frame; nenhum widget offscreen.
- Progresso: contadores atômicos; snapshot 10 Hz; UI não faz polling.
- Benchmarks: `criterion` para parser/sanitizer; perfil de memória com `dhat` quando necessário.
- Nunca otimizar sem número antes/depois. Regressão de budget bloqueia merge.

---

## 14. Distribuição

```toml
[profile.release]
opt-level = "s"
lto = "thin"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

- **Instalador**: Inno Setup (per-user, sem admin) ou WiX/MSI para enterprise; **zip portátil**
  como alternativa. Sem serviço, sem driver, sem MSIX no MVP.
- **Assinatura**: certificado OV/EV ou Azure Artifact Signing; `signtool` no pipeline. Sem
  assinatura, SmartScreen bloqueia — não é opcional para distribuição pública.
- **Update**: manifesto `winget` como canal primário; `self_update` (com checksums/assinatura)
  apenas em v1, nunca silencioso.
- **Não usar UPX**: heurística de antivírus e quebra de assinatura.
- **SBOM** CycloneDX + `cargo-about` no release; licenças verificadas por `cargo deny`.
- Instalador inclui: exe, licença, README, ícones; desinstalação remove dados só com confirmação.

---

## 15. Roadmap

### MVP — "usável todo dia"

- Painel duplo, árvore lazy, breadcrumb, campo de caminho; abas simples.
- FTP, FTPS explícito, TLS verificado, EPSV/PASV, UTF-8, `FEAT`/`MLSD`/`LIST`.
- Upload/download de arquivo e diretório recursivo; fila persistente; pausa/cancelamento;
  resume de download; conflito básico (perguntar/sobrescrever/pular/renomear).
- Operações de arquivo: criar/renomear/excluir local e remoto, atualizar painel, confirmação
  para ações destrutivas.
- Limite global de conexões; retry básico; reconexão; log em memória.
- Site Manager + quickconnect (últimas 10); senha no Credential Manager.
- Ordenação, filtro rápido, seleção múltipla, atalhos essenciais, status bar.

### v1 — "paridade percebida"

- Sync browsing; comparação de diretórios por tamanho/data; filtros salvos.
- Prioridades, reordenação, limites por direção/site; abas Failed/Successful.
- Upload atômico e retomável; retry classificado; `421` adaptativo; keep-alive.
- FTPS implícito; CA custom; proxy HTTP CONNECT/SOCKS5; IPv6.
- chmod, timestamps, edição remota com watcher; bookmarks; import/export de sites.
- Temas claro/escuro, densidade, acessibilidade completa, i18n estrutural.

### v2 — "diferenciais"

- SFTP (`russh` + `russh-sftp`), host key TOFU/known_hosts.
- Checksum (`HASH`/`XMD5`), downloads segmentados, FXP, sync de pastas com preview.
- Busca remota, CLI/headless, notificações/tray/taskbar, master password, modo portátil.
- Auto-update assinado; telemetria opt-in (se houver).

---

## 16. Riscos e questões abertas

| Risco | Impacto | Mitigação |
|---|---|---|
| API do egui muda entre minors | retrabalho de UI | pin exato; ADR antes de upgrade; testes de `DirModel` isolam lógica |
| `suppaftp` 13.x muda API | build quebra | pin `~13.1`; camada `protocol` isola chamadas |
| FTPS session reuse falha em servidor X | transferência não abre | TLS 1.2, reconectar controle, log de `FEAT`/código; teste com vsftpd/FileZilla Server |
| Parser `LIST` divergente | nomes/tamanhos errados | MLSD preferencial; fixtures; exibir nome bruto em falha |
| `panic = "abort"` derruba tudo | perda de fila | proibir unwrap; fila persistida; panic hook |
| Binário > 20 MiB | contraria "leve" | `opt-level="s"`, LTO, strip, `cargo bloat`; considerar glow se necessário |
| WebView ausente (Tauri) | — | evitado por egui |
| SmartScreen/antivírus | instalação bloqueada | assinatura; sem UPX; build reprodutível |
| Long paths/UNC/OneDrive | falha de I/O | `dunce` para exibir, `\\?\` para operar; testes em VM |
| Keyring indisponível (portátil) | sem credencial salva | fallback "perguntar sempre", nunca texto claro |
| Servidor limita conexões | erros 421 | orçamento adaptativo; UI mostra limite efetivo |

**Questões abertas:** backend de render (wgpu vs glow) após medir; i18n com `rust-i18n` vs solução
caseira; auto-update no v1 ou v2; SFTP antes ou depois de proxy.

---

## 17. ADRs

Template:

```markdown
### ADR-NNN — Título
- **Status:** proposto | aceito | substituído por ADR-XXX
- **Data:** AAAA-MM-DD
- **Contexto:** o problema e as forças em jogo.
- **Decisão:** o que foi escolhido.
- **Consequências:** ganhos, custos, riscos e o que fica fora.
- **Alternativas:** o que foi considerado e por que perdeu.
```

| ADR | Decisão | Status |
|---|---|---|
| ADR-001 | UI em `egui`/`eframe` (não iced/Slint/Tauri) | aceito |
| ADR-002 | FTP/FTPS via `suppaftp` + rustls | aceito |
| ADR-003 | Core headless com `Command`/`Event` | aceito |
| ADR-004 | Fila em SQLite (rusqlite, writer único, WAL) | aceito |
| ADR-005 | Credenciais no Windows Credential Manager | aceito |
| ADR-006 | SFTP adiado para v2 | aceito |
| ADR-007 | Runtime tokio multi-thread + ator por conexão | aceito |
| ADR-008 | Virtualização obrigatória de tabelas | aceito |
| ADR-009 | `panic = "abort"` + proibição de unwrap | aceito |
| ADR-010 | Pin de versões e revisão trimestral | aceito |
| ADR-011 | Alvo `x86_64-pc-windows-gnu` (MinGW) no desenvolvimento | aceito |
| ADR-012 | Commits em pt-BR com escopo obrigatório (commitlint) | aceito |
| ADR-013 | `keyring` 3.6 com feature `windows-native` em vez de `keyring-core` | aceito |
| ADR-014 | Conexões recentes em SQLite (schema v2) e modelo de seleção por índice de origem | aceito |
| ADR-015 | Ícones Phosphor via `egui-phosphor` com subset em compilação | aceito |
| ADR-016 | Ícone nativo no `.exe` via `winresource` e instalador per-user com Inno Setup | aceito |

---

### ADR-011 — Alvo GNU no desenvolvimento
- **Status:** aceito (2026-12-03)
- **Contexto:** a máquina de desenvolvimento não tem Visual Studio Build Tools nem admin para
  instalar o workload C++; o alvo MSVC falha no link (`link.exe` do Git Bash é interceptado).
- **Decisão:** fixar `stable-x86_64-pc-windows-gnu` em `rust-toolchain.toml` e usar MinGW-w64
  (WinLibs UCRT) para `cc`/`ar`.
- **Consequências:** build e testes funcionam sem admin; binário depende de
  `libgcc_s_seh-1.dll`/`libwinpthread-1.dll` (podem ser linkados estaticamente no release) e o
  alvo não é o mesmo do CI (`windows-latest` usa MSVC). Nenhum código é específico de alvo.
- **Alternativas:** MSVC (bloqueado por permissões), instalar VS Build Tools manualmente (fora do
  escopo da sessão).

### ADR-012 — Commits em português com escopo
- **Status:** aceito (2026-12-03)
- **Contexto:** o time escreve em pt-BR; histórico em inglês cria atrito.
- **Decisão:** Conventional Commits com `tipo(escopo): mensagem` em pt-BR, cabeçalho < 100
  caracteres, validado por `commitlint` + hook `commit-msg`.
- **Consequências:** `just commits` e o hook exigem `npm install`; mensagens de merge e reverts
  manuais precisam respeitar o formato.
- **Alternativas:** conventional commits em inglês (rejeitado), sem validação (rejeitado).

### ADR-013 — `keyring` com feature `windows-native`
- **Status:** aceito (2026-12-03)
- **Contexto:** `keyring-core` + `windows-native-keyring-store` exige duas dependências e
  inicialização explícita do store; `keyring` 3.6 com `windows-native` usa o Credential Manager
  diretamente.
- **Decisão:** `keyring = { version = "3.6", features = ["windows-native"] }`.
- **Consequências:** API simples (`Entry::new`/`set_password`/`get_password`); ao portar para
  Linux/macOS será necessário trocar a feature, não o código.
- **Alternativas:** `keyring-core` (mais peças), senha em arquivo (rejeitado).

### ADR-014 — Conexões recentes e seleção múltipla
- **Status:** aceito (2026-12-03)
- **Contexto:** a UI não guardava conexões usadas e a seleção de arquivos era limitada a uma
  linha por clique; ordenar/filtrar perdia a seleção. Salvar o mesmo perfil duas vezes criava
  duplicatas no Site Manager.
- **Decisão:**
  - Schema v2 com `recent_connections` (chave natural host/porta/protocolo/usuário, `site_id`,
    contador de uso e último uso). Nenhum segredo: a senha continua no Credential Manager,
    indexada pelo `SiteId` do perfil salvo.
  - `DirModel<E>` compartilhado pelos dois painéis; a seleção guarda **índices de origem** e a
    visão guarda a ordem filtrada/ordenada, então seleção, âncora e cursor sobrevivem a sort e
    filtro. Shift+clique opera pela ordem da visão.
  - Salvar um perfil com mesmo host/porta/protocolo/usuário reaproveita o `SiteId` existente.
- **Consequências:** migração automática de bancos v1; recentes são metadados e a religação sem
  credencial salva pede a senha; o modelo de diretório vira unidade testável (`dirview`).
- **Alternativas:** guardar senha junto do recente (rejeitado por segurança); derivar recentes de
  `sites.updated_at` (não cobre conexões não salvas); seleção por posição da tabela (perde no sort).

### ADR-015 — Ícones Phosphor com subset em compilação
- **Status:** aceito (2026-12-03)
- **Contexto:** glifos de texto ("↑", "⟳", "…") ficavam desalinhados no centro dos botões e sem
  consistência visual; a arquitetura já previa Phosphor (MIT).
- **Decisão:** `egui-phosphor` 0.15 com `default-features = false` e
  `features = ["regular", "subset"]`. O macro `subset!` recorta em tempo de compilação apenas os
  glifos usados (`crates/ui/src/icons.rs`), em vez de embutir os ~490 KB da fonte inteira.
- **Consequências:** ícones vetoriais nítidos e alinhados; a fonte crua é registrada **sem**
  `FontTweak`, porque o `y_offset_factor: 0.1` do helper desloca os glifos ~1,5 px para baixo.
  A lista de ícones fica centralizada em um arquivo; trocar de biblioteca é mudar só esse arquivo.
- **Alternativas:** PNGs por ícone (sem escala, mais peso), Lucide sem crate mantida (sem subset
  pronto), continuar com glifos de texto (desalinhados).

### ADR-016 — Ícone no `.exe` (`winresource`) e instalador Inno Setup
- **Status:** aceito (2026-12-03)
- **Contexto:** o ícone da janela era carregado em tempo de execução, deixando `filersk.exe`
  sem ícone próprio no Explorer, Menu Iniciar e busca do Windows; faltava empacotamento
  com instalador e desinstalador.
- **Decisão:** usar `winresource` como `[build-dependency]` em `crates/filersk` para embutir
  `assets/icon.ico` e metadados de versão no recurso Windows do `.exe`, e distribuir com
  script Inno Setup (`installer/filersk.iss`) em modo per-user (`%LOCALAPPDATA%\Programs\FileRSK`)
  sem exigir administrador.
- **Consequências:** o `.exe` exibe o logotipo nativamente em todo o Windows; o instalador cria
  atalho no Menu Iniciar (indexado pela busca do Windows) e desinstalador nativo (`unins000.exe`)
  com remoção opcional dos dados locais.
- **Alternativas:** MSI/WiX (mais complexo para MVP), apenas zip portátil (sem atalho nem
  desinstalador).

### ADR-017 — Suporte a SFTP via `russh` + `russh-sftp`
- **Status:** aceito (2026-12-04)
- **Contexto:** o usuário solicitou suporte ao protocolo SFTP (SSH File Transfer Protocol, porta 22),
  originalmente previsto para v2 no escopo do produto.
- **Decisão:** adotar `russh` (`default-features = false, features = ["ring", "rsa", "flate2"]`) +
  `russh-sftp`, integrando-o como variante `Inner::Sftp` dentro de `FtpSession` em
  `crates/protocol`, e adicionando `Protocol::Sftp` em `crates/domain`.
- **Consequências:** implementação 100% Rust puro com backend criptográfico `ring` (já presente no
  `Cargo.lock`, sem `aws-lc-rs`, sem OpenSSL e sem `libssh2` em C), compatível com
  `x86_64-pc-windows-gnu` e `deny.toml`. `engine`, `store` e `app` operam SFTP de forma
  transparente sem duplicar fila ou scheduler.
- **Alternativas:** `ssh2` (depende de `libssh2` em C + OpenSSL, incompatível com a política sem
  OpenSSL), `openssh-sftp-client` (exige binário `ssh.exe` externo por sessão).

## 18. Apêndice — `Cargo.toml` de referência

Versões efetivamente resolvidas em 2026-12-03. O `Cargo.lock` é a fonte de verdade; este bloco
existe para justificar escolhas, não para ser copiado cegamente.

```toml
[workspace]
resolver = "3"
members = ["crates/domain", "crates/protocol", "crates/store", "crates/engine", "crates/app", "crates/ui", "crates/filersk"]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.85"
license = "MIT OR Apache-2.0"

[workspace.dependencies]
tokio = { version = "1.54", features = ["rt-multi-thread", "macros", "net", "io-util", "fs", "sync", "time", "signal"] }
tokio-util = { version = "0.7", features = ["rt"] }
tokio-rustls = { version = "0.26", default-features = false, features = ["ring", "tls12", "logging"] }
suppaftp = { version = "13.1", default-features = false, features = ["tokio-rustls-ring"] }
rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12", "logging"] }
rustls-platform-verifier = "0.7"
rusqlite = { version = "0.43", features = ["bundled"] }
keyring = { version = "3.6", features = ["windows-native"] }
thiserror = "2"
uuid = { version = "1.29", features = ["v7", "v4"] }
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter", "fmt"] }
tracing-appender = "0.2"
eframe = { version = "0.38", default-features = false, features = ["glow", "default_fonts"] }
egui = "0.38"
egui_extras = "0.38"
rfd = "0.18"
natord = "1.0"
egui-phosphor = { version = "0.15", default-features = false, features = ["regular", "subset"] }
parking_lot = "0.12"

[profile.release]
opt-level = "s"
lto = "thin"
codegen-units = 1
panic = "abort"
strip = "symbols"
```

Notas de API que custaram tempo e não devem ser redescobertas:

- `suppaftp` 13 expõe `AsyncFtpStream` e `AsyncRustlsFtpStream`, ambos `ImplAsyncFtpStream<T>`.
  Operações são genéricas em `T: TokioTlsStream`, então FTP e FTPS compartilham a mesma função.
- `FileType` vive em `suppaftp::types`, não na raiz.
- FTPS implícito só existe com a feature `deprecated` (`connect_secure_implicit`).
- `TransferStream::finish()` é obrigatório: o drop assíncrono não envia `close_notify`.
- `egui` 0.38 substituiu `TopBottomPanel`/`SidePanel` por `egui::Panel::top/bottom/left/right`, e
  `eframe::App` passou a exigir `fn ui(&mut self, ui: &mut Ui, frame: &mut Frame)`.
- `Context::style_mut` virou `all_styles_mut` / `style_mut_of(theme, ..)`.
- `rustls-platform-verifier` 0.7 usa `BuilderVerifierExt::with_platform_verifier()`, não um
  `Builder` público.

## 19. Referências

- RFC 959 (FTP), RFC 3659 (MLSD/SIZE/REST), RFC 4217 (FTPS), RFC 2640 (UTF-8)
- suppaftp: https://docs.rs/suppaftp/ · session reuse: https://github.com/veeso/suppaftp/issues/93
- vsftpd.conf: https://man.archlinux.org/man/vsftpd.conf.5
- egui: https://github.com/emilk/egui · benchmark 100k: https://github.com/GoldStrikeArch/rust-gui-desktop-ecosystem-state
- tokio-util: https://docs.rs/tokio-util
- rusqlite/WAL: https://www.sqlite.org/wal.html
- Windows long paths: https://learn.microsoft.com/windows/win32/fileio/maximum-file-path-limitation
- Windows Credential Manager: https://learn.microsoft.com/windows/win32/secauthn/credential-manager
- rustls-platform-verifier: https://github.com/rustls/rustls-platform-verifier
