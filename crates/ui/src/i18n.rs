//! Internacionalização (pt-BR / en) e persistência de preferências da UI.

use std::path::{Path, PathBuf};

/// Idioma suportado pela interface.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lang {
    #[default]
    PtBr,
    En,
}

impl Lang {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::PtBr => "pt",
            Self::En => "en",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("en") {
            Self::En
        } else {
            Self::PtBr
        }
    }
}

/// Seleciona o texto no idioma ativo.
#[must_use]
pub const fn tr<'a>(lang: Lang, pt: &'a str, en: &'a str) -> &'a str {
    match lang {
        Lang::PtBr => pt,
        Lang::En => en,
    }
}

/// Preferências persistidas do usuário (`%LOCALAPPDATA%\FileRSK\prefs.ini`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UiPrefs {
    pub dark: bool,
    pub lang: Lang,
    pub ignored_version: Option<String>,
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            dark: true,
            lang: Lang::PtBr,
            ignored_version: None,
        }
    }
}

/// Caminho padrão do arquivo de preferências.
#[must_use]
pub fn prefs_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("FileRSK").join("prefs.ini")
}

/// Lê preferências de um arquivo INI simples (`[ui]\ntheme=...\nlang=...`).
#[must_use]
pub fn parse_prefs(content: &str) -> UiPrefs {
    let mut prefs = UiPrefs::default();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('[') || trimmed.starts_with(';') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        match key.trim() {
            "theme" => prefs.dark = !value.trim().eq_ignore_ascii_case("light"),
            "lang" => prefs.lang = Lang::parse(value),
            "ignored_version" => {
                let ver = value.trim();
                if !ver.is_empty() {
                    prefs.ignored_version = Some(ver.to_owned());
                }
            }
            _ => {}
        }
    }
    prefs
}

/// Serializa preferências no formato INI compatível com o instalador Inno Setup.
#[must_use]
pub fn format_prefs(prefs: &UiPrefs) -> String {
    let theme = if prefs.dark { "dark" } else { "light" };
    let mut out = format!("[ui]\ntheme={theme}\nlang={}\n", prefs.lang.code());
    if let Some(version) = &prefs.ignored_version {
        out.push_str("ignored_version=");
        out.push_str(version);
        out.push('\n');
    }
    out
}

/// Carrega preferências do disco, usando padrões seguros em caso de ausência.
#[must_use]
pub fn load_prefs() -> UiPrefs {
    load_prefs_from(&prefs_path())
}

fn load_prefs_from(path: &Path) -> UiPrefs {
    std::fs::read_to_string(path).map_or_else(|_| UiPrefs::default(), |text| parse_prefs(&text))
}

/// Salva preferências no disco.
pub fn save_prefs(prefs: &UiPrefs) {
    let path = prefs_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, format_prefs(prefs));
}

/// Resolve a Área de Trabalho do usuário para abrir o painel local por padrão.
#[must_use]
pub fn default_local_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from);
    if let Some(profile) = home {
        let desktop = profile.join("Desktop");
        if desktop.is_dir() {
            return desktop;
        }
        let onedrive_desktop = profile.join("OneDrive").join("Desktop");
        if onedrive_desktop.is_dir() {
            return onedrive_desktop;
        }
        if profile.is_dir() {
            return profile;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_roundtrip_preserves_theme_and_lang() {
        let prefs = UiPrefs {
            dark: false,
            lang: Lang::En,
            ignored_version: Some("1.0.4".to_owned()),
        };
        let encoded = format_prefs(&prefs);
        assert_eq!(parse_prefs(&encoded), prefs);
    }

    #[test]
    fn parse_prefs_handles_installer_partial_ini() {
        let parsed = parse_prefs("[ui]\nlang=en\n");
        assert!(parsed.dark);
        assert_eq!(parsed.lang, Lang::En);
    }
}
