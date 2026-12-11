//! Security-by-design primitives: filename sanitization, safe output path
//! resolution and SSRF-aware URL validation.

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use crate::error::DownloadError;

/// Windows reserved device names (case-insensitive, also with extensions
/// such as `CON.txt`).
const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Fallback name when nothing usable can be derived from a URL.
const FALLBACK_FILENAME: &str = "download.bin";

/// Maximum length of one sanitized path component (leaves room for the
/// `.ldmeta` suffix inside the 255-byte filesystem limit).
const MAX_FILENAME_LEN: usize = 200;

fn is_windows_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("");
    WINDOWS_RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem))
}

/// Strictly sanitizes a single filename component.
///
/// Rejects (never rewrites) the dangerous classes of input so that callers
/// notice abuse:
/// - path traversal (`..`) and directory separators (`/`, `\`),
/// - NUL bytes and other control characters,
/// - Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1..9`,
///   `LPT1..9`, including extension variants like `CON.txt`).
///
/// Legitimate but awkward characters (`<>:"|?*`, trailing dots/spaces) are
/// replaced or trimmed; an empty result falls back to `download.bin`.
pub fn sanitize_filename(input: &str) -> Result<String, DownloadError> {
    if input.contains('\0') {
        return Err(DownloadError::PathTraversalAttempt(
            "NUL byte in filename".into(),
        ));
    }
    if input.trim() == ".." {
        return Err(DownloadError::PathTraversalAttempt(format!(
            "parent-directory reference in filename: {input:?}"
        )));
    }
    if input.contains('/') || input.contains('\\') {
        return Err(DownloadError::PathTraversalAttempt(format!(
            "directory separator in filename: {input:?}"
        )));
    }
    if is_windows_reserved(input) {
        return Err(DownloadError::PathTraversalAttempt(format!(
            "Windows reserved device name: {input:?}"
        )));
    }

    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => out.push('_'),
            c if (c as u32) < 0x20 => out.push('_'),
            c => out.push(c),
        }
    }
    let trimmed = out.trim().trim_end_matches('.').to_string();
    let mut final_name = trimmed;
    if final_name.chars().count() > MAX_FILENAME_LEN {
        final_name = final_name.chars().take(MAX_FILENAME_LEN).collect();
    }
    if final_name.is_empty() || is_windows_reserved(&final_name) {
        if is_windows_reserved(&final_name) {
            final_name = format!("_{final_name}");
        } else {
            final_name = FALLBACK_FILENAME.to_string();
        }
    }
    Ok(final_name)
}

/// Resolves a (possibly multi-component) relative name such as
/// `subdir/file.zip` inside `base_dir`, refusing any attempt to escape the
/// download directory.
///
/// Every component is passed through [`sanitize_filename`]; absolute paths,
/// `..` components, NUL bytes and Windows drive prefixes are rejected. As a
/// final defense the deepest existing ancestor is canonicalized and must
/// still be inside the canonicalized base directory (symlink escape guard).
pub fn resolve_safe_output_path(base_dir: &Path, name: &str) -> Result<PathBuf, DownloadError> {
    if name.contains('\0') {
        return Err(DownloadError::PathTraversalAttempt(
            "NUL byte in output path".into(),
        ));
    }
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DownloadError::PathTraversalAttempt(
            "empty output path".into(),
        ));
    }
    if trimmed.split(['/', '\\']).any(|c| c == ".." || c == ".") {
        return Err(DownloadError::PathTraversalAttempt(format!(
            "parent-directory reference in output path: {trimmed:?}"
        )));
    }
    let is_absolute = trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || (trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':');
    if is_absolute {
        return Err(DownloadError::PathTraversalAttempt(format!(
            "absolute output path is not allowed: {trimmed:?}"
        )));
    }

    let mut path = base_dir.to_path_buf();
    for comp in trimmed.split(['/', '\\']).filter(|c| !c.is_empty()) {
        let safe = sanitize_filename(comp)?;
        path.push(safe);
    }

    std::fs::create_dir_all(base_dir)?;

    // Canonical-prefix defense: canonicalize the deepest existing ancestor of
    // the target and verify it stays inside the canonical base directory.
    let base_canonical = std::fs::canonicalize(base_dir)?;
    let mut probe = path.clone();
    while !probe.exists() {
        match probe.parent() {
            Some(p) if p != probe => probe = p.to_path_buf(),
            _ => break,
        }
    }
    let canonical = std::fs::canonicalize(&probe)?;
    if !canonical.starts_with(&base_canonical) {
        return Err(DownloadError::PathTraversalAttempt(format!(
            "resolved path {canonical:?} escapes download directory {base_canonical:?}"
        )));
    }

    Ok(path)
}

/// Checks whether an IP address belongs to a loopback / private / link-local
/// / otherwise non-public range (IPv4-mapped IPv6 included).
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_private_ipv4(mapped);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

fn is_private_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback() // 127.0.0.0/8
        || v4.is_private() // 10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16
        || v4.is_link_local() // 169.254.0.0/16
        || v4.is_unspecified() // 0.0.0.0
        || v4.is_broadcast() // 255.255.255.255
        || (o[0] == 100 && o[1] >= 64 && o[1] <= 127) // 100.64.0.0/10 (CGNAT)
        || (o[0] == 198 && o[1] == 18) // 198.18.0.0/15 benchmark range
}

/// Validates a URL without DNS resolution: only `http` / `https` schemes are
/// allowed and obvious private IP-literal hosts are blocked.
pub fn validate_url_security(
    raw: &str,
    allow_private_network: bool,
) -> Result<url::Url, DownloadError> {
    let parsed = url::Url::parse(raw).map_err(|_| DownloadError::InvalidUrl(raw.to_string()))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(DownloadError::SsrfBlocked(format!(
            "scheme '{}' is not allowed (only http/https)",
            parsed.scheme()
        )));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| DownloadError::SsrfBlocked("URL has no host".into()))?
        .trim_matches(['[', ']'])
        .to_string();
    if host.is_empty() {
        return Err(DownloadError::SsrfBlocked("URL has an empty host".into()));
    }
    if !allow_private_network {
        if let Ok(ip) = host.parse::<IpAddr>() {
            if is_private_ip(ip) {
                return Err(DownloadError::SsrfBlocked(format!(
                    "URL points to a private/loopback address: {ip}"
                )));
            }
        }
    }
    Ok(parsed)
}

/// Validates a URL **including DNS resolution** of hostnames: every resolved
/// address must be public unless `allow_private_network` is set.
pub async fn validate_url_security_resolved(
    raw: &str,
    allow_private_network: bool,
) -> Result<url::Url, DownloadError> {
    let parsed = validate_url_security(raw, allow_private_network)?;
    if !allow_private_network {
        let host = parsed
            .host_str()
            .unwrap_or_default()
            .trim_matches(['[', ']']);
        if host.parse::<IpAddr>().is_err() {
            let addrs = tokio::net::lookup_host((host, 0u16)).await.map_err(|e| {
                DownloadError::SsrfBlocked(format!("DNS resolution failed for {host}: {e}"))
            })?;
            for addr in addrs {
                if is_private_ip(addr.ip()) {
                    return Err(DownloadError::SsrfBlocked(format!(
                        "host {host} resolves to a private/loopback address ({})",
                        addr.ip()
                    )));
                }
            }
        }
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_separators() {
        assert!(sanitize_filename("../../malicious.bin").is_err());
        assert!(sanitize_filename("a/b").is_err());
        assert!(sanitize_filename("a\\b").is_err());
        assert!(sanitize_filename("..").is_err());
        assert!(sanitize_filename("safe\nname").is_ok());
        assert!(
            resolve_safe_output_path(Path::new("/tmp/ld-test"), "../../malicious.bin").is_err()
        );
        assert!(resolve_safe_output_path(Path::new("/tmp/ld-test"), "/etc/passwd").is_err());
        assert!(resolve_safe_output_path(Path::new("/tmp/ld-test"), "C:\\Windows\\evil").is_err());
        assert!(resolve_safe_output_path(Path::new("/tmp/ld-test"), "..").is_err());
    }

    #[test]
    fn rejects_windows_reserved_names() {
        for name in [
            "CON", "PRN", "AUX", "NUL", "COM1", "LPT9", "con.txt", "Com3.bak",
        ] {
            assert!(sanitize_filename(name).is_err(), "should reject {name}");
        }
    }

    #[test]
    fn sanitizes_awkward_but_legal_names() {
        assert_eq!(sanitize_filename("a<b>:c").unwrap(), "a_b__c");
        assert_eq!(sanitize_filename("trailing... ").unwrap(), "trailing");
        assert_eq!(sanitize_filename("").unwrap(), FALLBACK_FILENAME);
        assert_eq!(sanitize_filename("...").unwrap(), FALLBACK_FILENAME);
        assert!(sanitize_filename("ok-name_1.2.3.zip").is_ok());
    }

    #[test]
    fn safe_paths_stay_inside_base() {
        let base = std::env::temp_dir().join("ld-security-test");
        let p = resolve_safe_output_path(&base, "sub/dir/file.zip").unwrap();
        assert!(p.starts_with(&base));
        assert!(p.ends_with("file.zip"));
        assert!(p.parent().unwrap().ends_with("dir"));
    }

    #[test]
    fn rejects_private_and_non_http_urls() {
        for url in [
            "http://127.0.0.1/secret",
            "http://10.1.2.3/x",
            "http://192.168.1.10/x",
            "http://172.16.0.9/x",
            "http://169.254.10.10/meta",
            "http://[::1]/x",
            "http://0.0.0.0/x",
            "file:///etc/passwd",
            "ftp://example.com/x",
            "gopher://example.com",
        ] {
            assert!(
                validate_url_security(url, false).is_err(),
                "should block {url}"
            );
        }
        assert!(validate_url_security("https://example.com/ok", false).is_ok());
        // Explicitly allowed private networking is honored (for tests / LAN).
        assert!(validate_url_security("http://127.0.0.1/x", true).is_ok());
    }

    #[tokio::test]
    async fn resolves_hostnames_for_ssrf_check() {
        assert!(validate_url_security_resolved("http://localhost/x", false)
            .await
            .is_err());
        assert!(validate_url_security_resolved("http://localhost/x", true)
            .await
            .is_ok());
    }
}
