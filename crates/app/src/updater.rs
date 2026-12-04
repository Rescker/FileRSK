//! Verificação discreta de atualizações via redirect de `releases/latest` no GitHub.

use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::debug;

const RELEASE_HOST: &str = "github.com";
const RELEASE_PORT: u16 = 443;
const RELEASE_PATH: &str = "/Rescker/FileRSK/releases/latest";
const RELEASE_TAG_PREFIX: &str = "https://github.com/Rescker/FileRSK/releases/tag/";
const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

/// Consulta a última release pública no GitHub sem bloquear o núcleo.
///
/// Retorna `Some((versão, url))` somente se houver versão mais recente que `current_version`.
pub async fn check_latest_release(current_version: &str) -> Option<(String, String)> {
    let result = tokio::time::timeout(CHECK_TIMEOUT, fetch_latest_location()).await;
    let headers = match result {
        Ok(Ok(headers)) => headers,
        Ok(Err(error)) => {
            debug!(error, "verificação de atualização ignorada");
            return None;
        }
        Err(_) => {
            debug!("timeout na verificação de atualização");
            return None;
        }
    };

    let (version, url) = extract_location_tag(&headers)?;
    is_newer(&version, current_version).then_some((version, url))
}

async fn fetch_latest_location() -> Result<String, &'static str> {
    let config = rustls::ClientConfig::builder()
        .with_platform_verifier()
        .map_err(|_| "falha ao carregar store TLS")?
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));
    let tcp = TcpStream::connect((RELEASE_HOST, RELEASE_PORT))
        .await
        .map_err(|_| "falha ao conectar ao GitHub")?;
    let server_name = ServerName::try_from(RELEASE_HOST).map_err(|_| "hostname inválido")?;
    let mut tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|_| "falha no handshake TLS")?;

    let request = format!(
        "HEAD {RELEASE_PATH} HTTP/1.1\r\nHost: {RELEASE_HOST}\r\nUser-Agent: FileRSK\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(request.as_bytes())
        .await
        .map_err(|_| "falha ao enviar requisição")?;

    let mut buffer = [0_u8; 4096];
    let mut total = 0usize;
    while total < buffer.len() {
        let Some(slice) = buffer.get_mut(total..) else {
            break;
        };
        let read = tls.read(slice).await.map_err(|_| "falha ao ler resposta")?;
        if read == 0 {
            break;
        }
        total += read;
        if let Some(filled) = buffer.get(..total)
            && filled.windows(4).any(|w| w == b"\r\n\r\n")
        {
            break;
        }
    }

    let raw = buffer.get(..total).unwrap_or(&[]);
    Ok(String::from_utf8_lossy(raw).into_owned())
}

fn extract_location_tag(headers: &str) -> Option<(String, String)> {
    for line in headers.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case("location") {
            continue;
        }
        let url = value.trim();
        let tag = url.strip_prefix(RELEASE_TAG_PREFIX)?;
        let version = tag.trim().trim_start_matches(['v', 'V']);
        if parse_semver(version).is_some() {
            return Some((version.to_owned(), installer_download_url(version)));
        }
    }
    None
}

fn installer_download_url(version: &str) -> String {
    format!(
        "https://github.com/Rescker/FileRSK/releases/download/v{version}/FileRSK-Setup-{version}.exe"
    )
}

fn is_newer(remote: &str, current: &str) -> bool {
    let (Some(remote), Some(current)) = (parse_semver(remote), parse_semver(current)) else {
        return false;
    };
    remote > current
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next()?.parse().ok()?;
    let patch: u64 = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer("1.0.4", "1.0.3"));
        assert!(is_newer("v1.1.0", "1.0.9"));
        assert!(is_newer("2.0.0", "1.9.9"));
        assert!(!is_newer("1.0.3", "1.0.3"));
        assert!(!is_newer("1.0.2", "1.0.3"));
    }

    #[test]
    fn extracts_tag_from_redirect_headers() {
        let headers = "HTTP/1.1 302 Found\r\nServer: GitHub.com\r\nLocation: https://github.com/Rescker/FileRSK/releases/tag/v1.0.4\r\n\r\n";
        let extracted = extract_location_tag(headers);
        assert_eq!(
            extracted,
            Some((
                "1.0.4".to_owned(),
                "https://github.com/Rescker/FileRSK/releases/download/v1.0.4/FileRSK-Setup-1.0.4.exe"
                    .to_owned()
            ))
        );
    }

    #[test]
    fn ignores_non_tag_redirect() {
        let headers =
            "HTTP/1.1 302 Found\r\nLocation: https://github.com/Rescker/FileRSK/releases\r\n\r\n";
        assert_eq!(extract_location_tag(headers), None);
    }
}
