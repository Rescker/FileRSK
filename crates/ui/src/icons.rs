//! Ícones Phosphor (MIT), expostos por nome semântico.
//!
//! A crate `egui-phosphor` embute a fonte e, com a feature `subset`, recorta em tempo de
//! compilação apenas os glifos listados abaixo — o binário ganha alguns KB em vez dos ~490 KB
//! da fonte completa. Trocar de biblioteca é uma mudança deste arquivo.

egui_phosphor::subset! {
    pub mod icons {
        use regular::{
            ARROW_LEFT, ARROW_RIGHT, ARROWS_CLOCKWISE, CARET_DOWN, CARET_RIGHT,
            CLOCK_COUNTER_CLOCKWISE, COPY, EYE, EYE_SLASH, FILE, FILE_PLUS, FOLDER, FOLDER_OPEN,
            FOLDER_PLUS, GEAR, HARD_DRIVES, HOUSE, MINUS, MOON, PAUSE, PLAY, SCROLL, SQUARE, SUN,
            TRASH, X,
        };
    }
}

pub use icons::regular::{
    ARROW_LEFT, ARROW_RIGHT, ARROWS_CLOCKWISE, CARET_DOWN, CARET_RIGHT, CLOCK_COUNTER_CLOCKWISE,
    COPY, EYE, EYE_SLASH, FILE, FILE_PLUS, FOLDER, FOLDER_OPEN, FOLDER_PLUS, GEAR, HARD_DRIVES,
    HOUSE, MINUS, MOON, PAUSE, PLAY, SCROLL, SQUARE, SUN, TRASH, X,
};

/// Instala a fonte de ícones no contexto. Chamar uma única vez, no startup.
///
/// Usa a fonte crua do subset, **sem** `FontTweak`: o `y_offset_factor: 0.1` do helper
/// `add_to_fonts` empurra os glifos ~1,5 px para baixo e os desalinha do centro dos botões.
pub fn install(ctx: &eframe::egui::Context) {
    use eframe::egui::{FontData, FontDefinitions, FontFamily};
    use std::sync::Arc;

    let mut fonts = FontDefinitions::default();
    let data = FontData::from_static(&icons::regular::FONT);
    fonts
        .font_data
        .insert("filersk-icons".to_owned(), Arc::new(data));
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        // Depois da fonte de texto: só caracteres que ela não cobre (os ícones) caem aqui.
        let at = family.len().min(1);
        family.insert(at, "filersk-icons".to_owned());
    }
    ctx.set_fonts(fonts);
}

/// Cache assíncrono de ícones nativos do sistema operacional por extensão/arquivo.
///
/// A extração via `file_icon_provider` roda em uma thread dedicada em background para nunca
/// bloquear a thread de pintura da UI.
pub struct FileIconCache {
    textures: std::collections::HashMap<String, Option<eframe::egui::TextureHandle>>,
    pending: std::collections::HashSet<String>,
    req_tx: std::sync::mpsc::SyncSender<IconRequest>,
    res_rx: std::sync::mpsc::Receiver<(String, Option<eframe::egui::ColorImage>)>,
}

struct IconRequest {
    key: String,
    ext: String,
    local_path: Option<std::path::PathBuf>,
}

impl FileIconCache {
    /// Cria o cache e inicia a thread de extração de ícones em segundo plano.
    pub fn new() -> Self {
        let (req_tx, req_rx) = std::sync::mpsc::sync_channel::<IconRequest>(128);
        let (res_tx, res_rx) = std::sync::mpsc::channel();
        let temp_dir = std::env::temp_dir().join("filersk-ext-icons");

        let _ = std::thread::Builder::new()
            .name("filersk-file-icons".to_owned())
            .spawn(move || {
                let _ = std::fs::create_dir_all(&temp_dir);
                while let Ok(req) = req_rx.recv() {
                    let image = extract_icon(&temp_dir, &req.ext, req.local_path.as_deref());
                    if res_tx.send((req.key, image)).is_err() {
                        break;
                    }
                }
            });

        Self {
            textures: std::collections::HashMap::new(),
            pending: std::collections::HashSet::new(),
            req_tx,
            res_rx,
        }
    }

    /// Drena ícones prontos da thread de background e registra as texturas no `egui`.
    pub fn poll(&mut self, ctx: &eframe::egui::Context) {
        let mut updated = false;
        while let Ok((key, image)) = self.res_rx.try_recv() {
            self.pending.remove(&key);
            let tex = image.map(|img| {
                ctx.load_texture(
                    format!("file-icon:{key}"),
                    img,
                    eframe::egui::TextureOptions::LINEAR,
                )
            });
            self.textures.insert(key, tex);
            updated = true;
        }
        if updated {
            ctx.request_repaint();
        }
    }

    /// Retorna o `TextureId` do ícone nativo para `name` (ou agenda carregamento em background).
    pub fn icon_for(
        &mut self,
        name: &str,
        local_dir: Option<&std::path::Path>,
    ) -> Option<eframe::egui::TextureId> {
        let ext = sanitized_extension(name)?;
        let per_file = matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url");
        let (key, local_path) = match (per_file, local_dir) {
            (true, Some(dir)) => {
                let path = dir.join(name);
                (format!("path:{}", path.display()), Some(path))
            }
            _ => (format!("ext:{ext}"), local_dir.map(|dir| dir.join(name))),
        };

        if let Some(entry) = self.textures.get(&key) {
            return entry.as_ref().map(eframe::egui::TextureHandle::id);
        }
        if !self.pending.contains(&key)
            && self
                .req_tx
                .try_send(IconRequest {
                    key: key.clone(),
                    ext,
                    local_path,
                })
                .is_ok()
        {
            self.pending.insert(key);
        }
        None
    }
}

impl Default for FileIconCache {
    fn default() -> Self {
        Self::new()
    }
}

fn sanitized_extension(name: &str) -> Option<String> {
    let ext = std::path::Path::new(name).extension()?.to_str()?;
    let lower = ext.trim().to_ascii_lowercase();
    if lower.is_empty()
        || lower.len() > 16
        || !lower
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '+')
    {
        return None;
    }
    Some(lower)
}

fn extract_icon(
    temp_dir: &std::path::Path,
    ext: &str,
    local_path: Option<&std::path::Path>,
) -> Option<eframe::egui::ColorImage> {
    let target = if let Some(path) = local_path
        && path.exists()
    {
        path.to_path_buf()
    } else {
        let sample = temp_dir.join(format!("sample.{ext}"));
        if !sample.exists() {
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&sample);
        }
        sample
    };

    let icon = file_icon_provider::get_file_icon(&target, 32).ok()?;
    if icon.width == 0 || icon.height == 0 {
        return None;
    }
    Some(eframe::egui::ColorImage::from_rgba_unmultiplied(
        [icon.width as usize, icon.height as usize],
        &icon.pixels,
    ))
}

#[cfg(test)]
mod tests {
    use super::sanitized_extension;

    #[test]
    fn sanitized_extension_normalizes_and_rejects_unsafe() {
        assert_eq!(sanitized_extension("app.JAR").as_deref(), Some("jar"));
        assert_eq!(sanitized_extension("config.yml").as_deref(), Some("yml"));
        assert_eq!(sanitized_extension("README"), None);
        assert_eq!(sanitized_extension("bad.a/b"), None);
    }
}
