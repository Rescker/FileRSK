//! Caminhos e entradas de diretório.

use std::fmt;
use std::sync::Arc;

/// Caminho absoluto no servidor, sempre começando por `/` e sem `.`/`..`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RemotePath(Arc<str>);

impl RemotePath {
    /// Caminho da raiz do servidor.
    #[must_use]
    pub fn root() -> Self {
        Self(Arc::from("/"))
    }

    /// Valida e normaliza um caminho vindo de configuração ou do usuário.
    ///
    /// Rejeita CR/LF/NUL (injeção de comando no protocolo) e segmentos `..`.
    pub fn parse(input: &str) -> crate::Result<Self> {
        use crate::error::DomainError;

        if input.contains(['\r', '\n', '\0']) {
            return Err(DomainError::InvalidRemotePath {
                reason: "caractere de controle",
            });
        }

        let mut segments: Vec<&str> = Vec::new();
        for segment in input.split('/') {
            match segment {
                "" | "." => {}
                ".." => {
                    segments.pop();
                }
                other => segments.push(other),
            }
        }

        let mut normalized = String::with_capacity(input.len() + 1);
        for segment in segments {
            normalized.push('/');
            normalized.push_str(segment);
        }
        if normalized.is_empty() {
            normalized.push('/');
        }
        Ok(Self(Arc::from(normalized)))
    }

    /// Concatena um nome de arquivo ou diretório a este caminho.
    pub fn join(&self, name: &str) -> crate::Result<Self> {
        use crate::error::DomainError;

        if name.is_empty() || name.contains('/') || name.contains(['\r', '\n', '\0']) {
            return Err(DomainError::InvalidRemotePath {
                reason: "nome inválido",
            });
        }
        let base = self.as_str().trim_end_matches('/');
        Self::parse(&format!("{base}/{name}"))
    }

    /// Caminho pai; a raiz é seu próprio pai.
    #[must_use]
    pub fn parent(&self) -> Self {
        let path = self.as_str();
        if path == "/" {
            return Self::root();
        }
        match path.rfind('/') {
            Some(0) | None => Self::root(),
            Some(idx) => Self(Arc::from(&path[..idx])),
        }
    }

    /// Nome do último segmento; vazio na raiz.
    #[must_use]
    pub fn file_name(&self) -> &str {
        let path = self.as_str();
        if path == "/" {
            return "";
        }
        path.rsplit('/').next().unwrap_or("")
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_root(&self) -> bool {
        self.as_str() == "/"
    }

    /// Segmentos do caminho, da raiz para baixo.
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        self.as_str().split('/').filter(|s| !s.is_empty())
    }
}

impl fmt::Display for RemotePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for RemotePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RemotePath({})", self.0)
    }
}

/// Tipo de entrada em uma listagem.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EntryKind {
    Directory,
    File,
    Symlink,
    Other,
}

impl EntryKind {
    #[must_use]
    pub const fn is_dir(self) -> bool {
        matches!(self, Self::Directory)
    }
}

/// Uma linha de diretório, já formatada para exibição.
///
/// `size_text` e `date_text` são calculados uma vez na listagem; a UI nunca formata
/// por frame.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: Arc<str>,
    pub path: RemotePath,
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<i64>,
    pub permissions: Option<u32>,
    pub size_text: Arc<str>,
    pub date_text: Arc<str>,
    pub kind_text: Arc<str>,
}

impl Entry {
    /// Monta a entrada formatando tamanho, data e tipo uma única vez.
    #[must_use]
    pub fn new(
        name: Arc<str>,
        path: RemotePath,
        kind: EntryKind,
        size: u64,
        modified: Option<i64>,
    ) -> Self {
        let size_text: Arc<str> = if kind.is_dir() {
            Arc::from("")
        } else {
            Arc::from(format_size(size))
        };
        let date_text: Arc<str> = Arc::from(format_timestamp(modified));
        let kind_text: Arc<str> = Arc::from(match kind {
            EntryKind::Directory => "Pasta",
            EntryKind::File => extension_label(&name),
            EntryKind::Symlink => "Link",
            EntryKind::Other => "Outro",
        });
        Self {
            name,
            path,
            kind,
            size,
            modified,
            permissions: None,
            size_text,
            date_text,
            kind_text,
        }
    }

    #[must_use]
    pub fn is_dir(&self) -> bool {
        self.kind.is_dir()
    }
}

/// Formata bytes em unidade legível, com vírgula decimal (pt-BR).
#[must_use]
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let text = format!("{value:.1}");
    let unit_label = UNITS.get(unit).copied().unwrap_or("B");
    format!("{} {}", text.replace('.', ","), unit_label)
}

/// Formata timestamp Unix (segundos) como `DD/MM/AAAA HH:MM` no fuso horário local.
#[must_use]
pub fn format_timestamp(seconds: Option<i64>) -> String {
    let Some(seconds) = seconds else {
        return String::new();
    };
    let offset = jiff::Timestamp::from_second(seconds).map_or(0, |ts| {
        i64::from(jiff::tz::TimeZone::system().to_offset(ts).seconds())
    });
    format_timestamp_with_offset(Some(seconds), offset)
}

/// Formata timestamp Unix (segundos) como `DD/MM/AAAA HH:MM` aplicando um deslocamento fixo em segundos.
#[must_use]
pub fn format_timestamp_with_offset(seconds: Option<i64>, offset_seconds: i64) -> String {
    let Some(seconds) = seconds else {
        return String::new();
    };
    let adjusted = seconds.saturating_add(offset_seconds);
    let days = adjusted.div_euclid(86_400);
    let secs_of_day = adjusted.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    format!("{day:02}/{month:02}/{year:04} {hour:02}:{minute:02}")
}

/// Converte dias desde 1970-01-01 em (ano, mês, dia) — algoritmo de Howard Hinnant.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn extension_label(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    match ext.to_ascii_lowercase().as_str() {
        "txt" | "md" | "log" | "ini" | "cfg" => "Texto",
        "rs" | "c" | "h" | "cpp" | "py" | "js" | "ts" | "php" | "cs" | "java" | "go" => "Código",
        "json" | "toml" | "yaml" | "yml" | "xml" => "Config",
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "svg" | "ico" => "Imagem",
        "mp3" | "wav" | "flac" | "ogg" => "Áudio",
        "mp4" | "mkv" | "avi" | "mov" | "webm" => "Vídeo",
        "exe" | "msi" | "dll" => "Executável",
        "html" | "htm" | "css" => "Web",
        _ => "Arquivo",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_normalizes() {
        assert_eq!(RemotePath::parse("").expect("válido").as_str(), "/");
        assert_eq!(
            RemotePath::parse("//a//b/").expect("válido").as_str(),
            "/a/b"
        );
        assert_eq!(
            RemotePath::parse("/a/./b/../c").expect("válido").as_str(),
            "/a/c"
        );
        assert_eq!(RemotePath::parse("../../x").expect("válido").as_str(), "/x");
    }

    #[test]
    fn parse_rejects_control_chars() {
        assert!(RemotePath::parse("/a\nb").is_err());
        assert!(RemotePath::parse("/a\rb").is_err());
        assert!(RemotePath::parse("/a\0b").is_err());
    }

    #[test]
    fn join_and_parent() {
        let base = RemotePath::parse("/var/www").expect("válido");
        assert_eq!(
            base.join("index.php").expect("válido").as_str(),
            "/var/www/index.php"
        );
        assert_eq!(base.parent().as_str(), "/var");
        assert_eq!(RemotePath::root().parent().as_str(), "/");
        assert!(base.join("../x").is_err());
        assert!(base.join("a/b").is_err());
    }

    #[test]
    fn file_name_works() {
        assert_eq!(
            RemotePath::parse("/a/b/c.txt").expect("válido").file_name(),
            "c.txt"
        );
        assert_eq!(RemotePath::root().file_name(), "");
    }

    #[test]
    fn size_formatting_is_pt_br() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(1536), "1,5 KB");
        assert_eq!(format_size(12_582_912), "12,0 MB");
    }

    #[test]
    fn timestamp_formatting() {
        assert_eq!(format_timestamp_with_offset(Some(0), 0), "01/01/1970 00:00");
        assert_eq!(format_timestamp_with_offset(None, 0), "");
        assert_eq!(format_timestamp(None), "");
        // 2026-12-03T14:22:00Z
        assert_eq!(
            format_timestamp_with_offset(Some(1_796_307_720), 0),
            "03/12/2026 14:22"
        );
        // 2026-12-04T01:11:00Z em BRT (-03:00 = -10800 s) -> 03/12/2026 22:11
        assert_eq!(
            format_timestamp_with_offset(Some(1_796_346_660), -10_800),
            "03/12/2026 22:11"
        );
    }
}
