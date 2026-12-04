//! Parsing de listagem: MLSD (RFC 3659) com fallback para LIST Unix e DOS.
//!
//! O formato de `LIST` não é especificado por RFC; o parser aqui é best-effort e nunca
//! entra em panic. MLSD é sempre preferido quando o servidor anuncia `MLST` no `FEAT`.

use std::sync::Arc;

use filersk_domain::{Entry, EntryKind, RemotePath};

/// Formato detectado da listagem.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListingFormat {
    Mlsd,
    UnixList,
    DosList,
}

/// Converte linhas de `MLSD` em entradas.
#[must_use]
pub fn parse_mlsd(lines: &[String], dir: &RemotePath) -> Vec<Entry> {
    lines
        .iter()
        .filter_map(|line| parse_mlsd_line(line, dir))
        .collect()
}

/// Converte linhas de `LIST` detectando o dialeto por linha.
#[must_use]
pub fn parse_list(lines: &[String], dir: &RemotePath) -> Vec<Entry> {
    lines
        .iter()
        .filter_map(|line| {
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                return None;
            }
            if looks_like_dos(trimmed) {
                parse_dos_line(trimmed, dir)
            } else {
                parse_unix_line(trimmed, dir)
            }
        })
        .collect()
}

/// Detecta o formato predominante de um bloco de linhas.
#[must_use]
pub fn detect_format(lines: &[String]) -> ListingFormat {
    for line in lines.iter().take(20) {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains("type=") && trimmed.contains(';') {
            return ListingFormat::Mlsd;
        }
        if looks_like_dos(trimmed) {
            return ListingFormat::DosList;
        }
        if !trimmed.starts_with("total ") {
            return ListingFormat::UnixList;
        }
    }
    ListingFormat::UnixList
}

/// Converte `YYYYMMDDHHMMSS` (UTC) em timestamp Unix.
#[must_use]
pub fn parse_mlsx_time(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.len() < 14 {
        return None;
    }
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: i64 = value.get(4..6)?.parse().ok()?;
    let day: i64 = value.get(6..8)?.parse().ok()?;
    let hour: i64 = value.get(8..10)?.parse().ok()?;
    let minute: i64 = value.get(10..12)?.parse().ok()?;
    let second: i64 = value.get(12..14)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let days = days_from_civil(year, month as u32, day as u32);
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Dias desde 1970-01-01 para uma data civil (algoritmo de Howard Hinnant).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_mlsd_line(line: &str, dir: &RemotePath) -> Option<Entry> {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    let (facts, name) = trimmed.split_once(' ')?;
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }

    let mut kind = EntryKind::File;
    let mut size = 0_u64;
    let mut modified = None;
    let mut permissions = None;

    for fact in facts.split(';') {
        let fact = fact.trim();
        if fact.is_empty() {
            continue;
        }
        let (key, value) = fact.split_once('=')?;
        match key.to_ascii_lowercase().as_str() {
            "type" => {
                kind = match value.to_ascii_lowercase().as_str() {
                    "dir" | "cdir" | "pdir" => EntryKind::Directory,
                    "file" => EntryKind::File,
                    "os.unix=slink" | "os.unix=symlink" | "link" => EntryKind::Symlink,
                    _ => EntryKind::Other,
                };
            }
            "size" => size = value.parse().unwrap_or(0),
            "modify" => modified = parse_mlsx_time(value),
            "unix.mode" => permissions = u32::from_str_radix(value.trim(), 8).ok(),
            _ => {}
        }
    }

    let path = dir.join(name).ok()?;
    let mut entry = Entry::new(Arc::from(name), path, kind, size, modified);
    entry.permissions = permissions;
    Some(entry)
}

fn looks_like_dos(line: &str) -> bool {
    // "12/03/2026  14:22       <DIR>          pasta"
    let bytes = line.as_bytes();
    bytes.len() > 18 && bytes.get(2) == Some(&b'/') && bytes.get(5) == Some(&b'/')
}

fn parse_dos_line(line: &str, dir: &RemotePath) -> Option<Entry> {
    let mut parts = line.split_whitespace();
    let date = parts.next()?;
    let time = parts.next()?;
    // Alguns servidores usam 12 h com "AM"/"PM" entre a hora e o tamanho.
    let mut size_or_dir = parts.next()?;
    if size_or_dir.eq_ignore_ascii_case("AM") || size_or_dir.eq_ignore_ascii_case("PM") {
        let is_pm = size_or_dir.eq_ignore_ascii_case("PM");
        size_or_dir = parts.next()?;
        let _ = is_pm;
    }
    let name = parts.collect::<Vec<_>>().join(" ");
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }

    let is_dir = size_or_dir.eq_ignore_ascii_case("<DIR>");
    let size = if is_dir {
        0
    } else {
        size_or_dir.parse().unwrap_or(0)
    };
    let modified = parse_dos_datetime(date, time);
    let path = dir.join(&name).ok()?;
    Some(Entry::new(
        Arc::from(name.as_str()),
        path,
        if is_dir {
            EntryKind::Directory
        } else {
            EntryKind::File
        },
        size,
        modified,
    ))
}

fn parse_dos_datetime(date: &str, time: &str) -> Option<i64> {
    let mut date_parts = date.split('/');
    let day: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let year: i64 = date_parts.next()?.parse().ok()?;
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    if year < 1970 || !(1..=12).contains(&month) {
        return None;
    }
    Some(days_from_civil(year, month as u32, day as u32) * 86_400 + hour * 3600 + minute * 60)
}

fn parse_unix_line(line: &str, dir: &RemotePath) -> Option<Entry> {
    // drwxr-xr-x 2 user group 4096 Dec 03 14:22 nome com espaço
    let mut parts = line.split_whitespace();
    let perms = parts.next()?;
    if perms.len() < 10 {
        return None;
    }
    let _links = parts.next()?;
    let _owner = parts.next()?;
    let _group = parts.next()?;
    let size_text = parts.next()?;
    let month_text = parts.next()?;
    let day_text = parts.next()?;
    let year_or_time = parts.next()?;
    let raw_name = parts.collect::<Vec<_>>().join(" ");
    // Em links simbólicos o LIST mostra "nome -> destino"; o destino não faz parte do nome.
    let name = raw_name
        .split_once(" -> ")
        .map_or(raw_name.as_str(), |(name, _)| name)
        .to_owned();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }

    let kind = match perms.chars().next()? {
        'd' => EntryKind::Directory,
        'l' => EntryKind::Symlink,
        '-' => EntryKind::File,
        _ => EntryKind::Other,
    };
    let size = if kind.is_dir() {
        0
    } else {
        size_text.parse().unwrap_or(0)
    };

    let mut entry = Entry::new(
        Arc::from(name.as_str()),
        dir.join(&name).ok()?,
        kind,
        size,
        parse_unix_datetime(month_text, day_text, year_or_time),
    );
    if perms.len() >= 10 {
        entry.permissions = parse_permissions(perms);
    }
    Some(entry)
}

fn parse_permissions(perms: &str) -> Option<u32> {
    if perms.len() < 10 {
        return None;
    }
    let mut mode = 0_u32;
    for (idx, ch) in perms.chars().skip(1).take(9).enumerate() {
        if ch != '-' {
            mode |= 1 << (8 - idx);
        }
    }
    Some(mode)
}

fn parse_unix_datetime(month: &str, day: &str, year_or_time: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let month_idx = MONTHS.iter().position(|m| m.eq_ignore_ascii_case(month))? as u32 + 1;
    let day: u32 = day.parse().ok()?;

    let (year, hour, minute) = if let Some((h, m)) = year_or_time.split_once(':') {
        // Sem ano: assume o ano corrente (melhor esforço; MLSD é preferível).
        let h: i64 = h.parse().ok()?;
        let m: i64 = m.parse().ok()?;
        (current_year_estimate(), h, m)
    } else {
        (year_or_time.parse().ok()?, 0, 0)
    };

    Some(days_from_civil(year, month_idx, day) * 86_400 + hour * 3600 + minute * 60)
}

fn current_year_estimate() -> i64 {
    // `LIST` sem ano só aparece para arquivos recentes; usamos o relógio do sistema.
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs() / 86_400).unwrap_or(0)
        });
    civil_year_from_days(days)
}

fn civil_year_from_days(days: i64) -> i64 {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        yoe + era * 400 + 1
    } else {
        yoe + era * 400
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> RemotePath {
        RemotePath::parse("/var/www").expect("válido")
    }

    #[test]
    fn mlsd_parses_dirs_and_files() {
        let lines = vec![
            "type=dir;modify=20261203142200;perm=el;size=4096; .".to_string(),
            "type=file;size=1536;modify=20261201120000; index.php".to_string(),
            "type=file;size=0;modify=20261130101010; relatório final.pdf".to_string(),
        ];
        let entries = parse_mlsd(&lines, &dir());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name.as_ref(), "index.php");
        assert_eq!(entries[0].size, 1536);
        assert_eq!(entries[0].path.as_str(), "/var/www/index.php");
        assert_eq!(entries[1].name.as_ref(), "relatório final.pdf");
        assert_eq!(entries[1].size_text.as_ref(), "0 B");
    }

    #[test]
    fn mlsd_marks_directories() {
        let lines = vec!["type=dir;modify=20261203142200; sub".to_string()];
        let entries = parse_mlsd(&lines, &dir());
        assert_eq!(entries.len(), 1);
        assert!(entries[0].is_dir());
        assert_eq!(entries[0].size_text.as_ref(), "");
    }

    #[test]
    fn unix_list_parses() {
        let lines = vec![
            "drwxr-xr-x 2 user group 4096 Dec 03 14:22 pasta".to_string(),
            "-rw-r--r-- 1 user group 1536 Dec 01 12:00 arquivo.txt".to_string(),
            "lrwxrwxrwx 1 user group 11 Dec 01 2025 link -> /etc".to_string(),
        ];
        let entries = parse_list(&lines, &dir());
        assert_eq!(entries.len(), 3);
        assert!(entries[0].is_dir());
        assert_eq!(entries[1].size, 1536);
        assert_eq!(entries[1].kind, EntryKind::File);
        assert_eq!(entries[2].kind, EntryKind::Symlink);
        assert_eq!(entries[1].permissions, Some(0o644));
    }

    #[test]
    fn dos_list_parses() {
        let lines = vec![
            "12/03/2026  02:22 PM       <DIR>          pasta".to_string(),
            "12/01/2026  12:00 PM             1536 arquivo.txt".to_string(),
        ];
        let entries = parse_list(&lines, &dir());
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir());
        assert_eq!(entries[1].size, 1536);
    }

    #[test]
    fn parser_never_panics_on_garbage() {
        let junk = vec![
            String::new(),
            "total 12".into(),
            "garbage".into(),
            "type=file".into(),
            ";;;;".into(),
            "\u{0}\u{1}".into(),
        ];
        let _ = parse_list(&junk, &dir());
        let _ = parse_mlsd(&junk, &dir());
    }

    #[test]
    fn format_detection() {
        assert_eq!(
            detect_format(&["type=file;size=1; a".into()]),
            ListingFormat::Mlsd
        );
        assert_eq!(
            detect_format(&["12/03/2026  02:22 PM       <DIR>   x".into()]),
            ListingFormat::DosList
        );
        assert_eq!(
            detect_format(&["-rw-r--r-- 1 u g 1 Dec 03 2025 x".into()]),
            ListingFormat::UnixList
        );
    }

    #[test]
    fn mlsd_time_is_utc_epoch() {
        assert_eq!(parse_mlsx_time("19700101000000"), Some(0));
        assert_eq!(parse_mlsx_time("20261203142200"), Some(1_796_307_720));
        assert_eq!(parse_mlsx_time("lixo"), None);
    }
}
