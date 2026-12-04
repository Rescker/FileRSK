//! Ponto de entrada do FileRSK.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use filersk_app::AppPaths;
use filersk_ui::FileRskApp;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

fn main() -> eframe::Result {
    let paths = AppPaths::resolve();
    let _guard = init_logging(&paths);

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        data = %paths.data_dir.display(),
        "FileRSK iniciando"
    );

    let _lock = match acquire_lock(&paths.data_dir) {
        Ok(lock) => lock,
        Err(error) => {
            tracing::warn!(%error, "outra instância em execução");
            // Sem console (`windows_subsystem`), um erro silencioso parece "o exe não abre".
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("FileRSK")
                .set_description(
                    "O FileRSK já está aberto.\n\nSe não houver janela visível, encerre \
                     o processo filersk.exe no Gerenciador de Tarefas e tente novamente.",
                )
                .show();
            return Ok(());
        }
    };

    let options = eframe::NativeOptions {
        centered: true,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([960.0, 600.0])
            .with_title(concat!("FileRSK v", env!("CARGO_PKG_VERSION")))
            .with_icon(filersk_ui::assets::window_icon()),
        ..Default::default()
    };

    let result = eframe::run_native(
        "FileRSK",
        options,
        Box::new(|cc| Ok(Box::new(FileRskApp::new(cc)))),
    );

    if let Err(error) = &result {
        tracing::error!(%error, "falha ao encerrar a interface");
    }
    result
}

/// Instala log em arquivo (rotação diária) e no terminal em modo debug.
fn init_logging(paths: &AppPaths) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    if std::fs::create_dir_all(&paths.log_dir).is_err() {
        return None;
    }

    let file_appender = tracing_appender::rolling::daily(&paths.log_dir, "filersk.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,filersk=debug"));

    if cfg!(debug_assertions) {
        tracing_subscriber::registry()
            .with(filter)
            .with(tracing_subscriber::fmt::layer().with_ansi(false))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(non_blocking)
                    .with_ansi(false),
            )
            .init();
    } else {
        tracing_subscriber::registry()
            .with(filter)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(non_blocking)
                    .with_ansi(false),
            )
            .init();
    }

    Some(guard)
}

/// Garante instância única com um lock de SO.
///
/// Abre o arquivo com `share_mode(0)` (FILE_SHARE_NONE): se outro processo o mantém aberto, a
/// abertura falha com `ERROR_SHARING_VIOLATION`. Como o Windows libera o handle quando o
/// processo morre, um encerramento abrupto **não** deixa lock órfão — ao contrário de
/// `create_new`, que quebrava o app após um `taskkill /F`.
fn acquire_lock(data_dir: &std::path::Path) -> std::io::Result<LockFile> {
    std::fs::create_dir_all(data_dir)?;
    let path: PathBuf = data_dir.join("filersk.lock");
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(false);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    let file = opts.open(&path)?;
    Ok(LockFile { path, _file: file })
}

struct LockFile {
    path: PathBuf,
    /// Mantém o handle aberto enquanto a aplicação vive; é o que sustenta o lock.
    _file: std::fs::File,
}

impl Drop for LockFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
