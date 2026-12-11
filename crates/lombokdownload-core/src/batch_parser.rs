//! Batch download list parsing: `.txt` (one URL per line) and `.csv`
//! (RFC 4180 with the standard header `url,filename,subdir,sha256,connections`).

use serde::Serialize;

use crate::error::DownloadError;

/// One entry of a parsed batch file.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct BatchEntry {
    /// Absolute target URL (only `http` / `https`).
    pub url: String,
    /// Optional explicit file name override (sanitized later by the engine).
    pub filename: Option<String>,
    /// Optional subdirectory inside the output directory.
    pub subdir: Option<String>,
    /// Optional expected SHA-256 digest (64 lowercase/uppercase hex chars).
    pub sha256: Option<String>,
    /// Optional per-file segment count override (1..=32).
    pub connections: Option<usize>,
    /// 1-based line number in the source batch file (for error reporting).
    pub line_number: usize,
}

fn validate_basic_url(s: &str, line: usize) -> Result<(), DownloadError> {
    match url::Url::parse(s) {
        Ok(u) if u.scheme() == "http" || u.scheme() == "https" => Ok(()),
        Ok(u) => Err(DownloadError::BatchParseError {
            line,
            message: format!("unsupported scheme '{}' (only http/https)", u.scheme()),
        }),
        Err(e) => Err(DownloadError::BatchParseError {
            line,
            message: format!("invalid url ({e})"),
        }),
    }
}

fn validate_sha256(s: &str, line: usize) -> Result<(), DownloadError> {
    let ok = s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        Ok(())
    } else {
        Err(DownloadError::BatchParseError {
            line,
            message: format!(
                "sha256 must be exactly 64 hex characters, got {len} chars",
                len = s.len()
            ),
        })
    }
}

/// Parses a `.txt` batch: one URL per line; blank lines and lines starting
/// with `#` are ignored. Syntax errors carry the 1-based line number.
pub fn parse_txt_batch(content: &str) -> Result<Vec<BatchEntry>, DownloadError> {
    let mut out = Vec::new();
    for (idx, raw) in content.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        validate_basic_url(line, line_no)?;
        out.push(BatchEntry {
            url: line.to_string(),
            filename: None,
            subdir: None,
            sha256: None,
            connections: None,
            line_number: line_no,
        });
    }
    Ok(out)
}

/// Parses a `.csv` batch following RFC 4180 (quoted fields, escaped quotes).
///
/// The header must contain a `url` column; `filename`, `subdir`, `sha256`
/// and `connections` are optional (column order is not significant).
pub fn parse_csv_batch(content: &str) -> Result<Vec<BatchEntry>, DownloadError> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(false)
        .from_reader(content.as_bytes());

    let headers = reader
        .headers()
        .map_err(|e| DownloadError::BatchParseError {
            line: 1,
            message: format!("invalid csv header: {e}"),
        })?;
    let url_idx = headers
        .iter()
        .position(|h| h.trim().eq_ignore_ascii_case("url"))
        .ok_or_else(|| DownloadError::BatchParseError {
            line: 1,
            message: "csv header must contain a 'url' column".into(),
        })?;
    let col_idx = |name: &str| -> Option<usize> {
        headers
            .iter()
            .position(|h| h.trim().eq_ignore_ascii_case(name))
    };
    let filename_idx = col_idx("filename");
    let subdir_idx = col_idx("subdir");
    let sha_idx = col_idx("sha256");
    let conn_idx = col_idx("connections");

    let mut out = Vec::new();
    for (i, rec) in reader.into_records().enumerate() {
        let line_no = i + 2; // header is line 1
        let rec = rec.map_err(|e| DownloadError::BatchParseError {
            line: line_no,
            message: format!("invalid csv record: {e}"),
        })?;
        let field = |idx: Option<usize>| -> Option<String> {
            idx.and_then(|ix| rec.get(ix))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let url = rec
            .get(url_idx)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| DownloadError::BatchParseError {
                line: line_no,
                message: "missing required 'url' value".into(),
            })?;
        validate_basic_url(url, line_no)?;

        let sha256 = field(sha_idx);
        if let Some(s) = &sha256 {
            validate_sha256(s, line_no)?;
        }

        let connections = match field(conn_idx) {
            Some(v) => Some(
                v.parse::<usize>()
                    .map_err(|_| DownloadError::BatchParseError {
                        line: line_no,
                        message: format!("connections must be an integer, got {v:?}"),
                    })?,
            ),
            None => None,
        };
        if let Some(c) = connections {
            if !(1..=crate::config::SEGMENTS_PER_FILE_LIMIT).contains(&c) {
                return Err(DownloadError::BatchParseError {
                    line: line_no,
                    message: format!(
                        "connections must be in 1..={}, got {c}",
                        crate::config::SEGMENTS_PER_FILE_LIMIT
                    ),
                });
            }
        }

        out.push(BatchEntry {
            url: url.to_string(),
            filename: field(filename_idx),
            subdir: field(subdir_idx),
            sha256,
            connections,
            line_number: line_no,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn txt_ignores_blank_and_comment_lines() {
        let content = "\n# comment\nhttps://a.com/f1.zip\n\nhttps://b.com/f2.zip\n   \n# another\n";
        let entries = parse_txt_batch(content).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].url, "https://a.com/f1.zip");
        assert_eq!(entries[0].line_number, 3);
        assert_eq!(entries[1].line_number, 5);
    }

    #[test]
    fn txt_reports_offending_line_number() {
        let content = "https://ok.com/a\nnotaurl\n";
        let err = parse_txt_batch(content).unwrap_err();
        match err {
            DownloadError::BatchParseError { line, .. } => assert_eq!(line, 2),
            other => panic!("unexpected error: {other}"),
        }
        let err2 = parse_txt_batch("ftp://x.com/f").unwrap_err();
        assert!(matches!(
            err2,
            DownloadError::BatchParseError { line: 1, .. }
        ));
    }

    #[test]
    fn csv_full_header_and_quoted_fields() {
        let content = concat!(
            "url,filename,subdir,sha256,connections\n",
            "\"https://a.com/x.zip\",\"a, with comma.zip\",\"docs\",,\n",
            "https://b.com/y.bin,,,\"ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789\",4\n",
        );
        let entries = parse_csv_batch(content).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].filename.as_deref(), Some("a, with comma.zip"));
        assert_eq!(entries[0].subdir.as_deref(), Some("docs"));
        assert_eq!(entries[0].connections, None);
        assert_eq!(entries[1].connections, Some(4));
        assert!(entries[1].sha256.is_some());
        assert_eq!(entries[1].line_number, 3);
    }

    #[test]
    fn csv_optional_columns_and_any_order() {
        let content = "connections,url\n8,https://c.com/z.iso\n";
        let entries = parse_csv_batch(content).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].connections, Some(8));
    }

    #[test]
    fn csv_missing_url_column_fails() {
        let content = "filename\nx.zip\n";
        let err = parse_csv_batch(content).unwrap_err();
        assert!(matches!(
            err,
            DownloadError::BatchParseError { line: 1, .. }
        ));
    }

    #[test]
    fn csv_invalid_connections_and_sha_reported() {
        let content = "url,connections\nhttps://a.com/x,9\nhttps://b.com/y,abc\n";
        let err = parse_csv_batch(content).unwrap_err();
        assert!(matches!(
            err,
            DownloadError::BatchParseError { line: 3, .. }
        ));

        let content2 = "url,sha256\nhttps://a.com/x,deadbeef\n";
        let err2 = parse_csv_batch(content2).unwrap_err();
        assert!(matches!(
            err2,
            DownloadError::BatchParseError { line: 2, .. }
        ));

        let content3 = "url,connections\nhttps://a.com/x,0\n";
        let err3 = parse_csv_batch(content3).unwrap_err();
        assert!(matches!(
            err3,
            DownloadError::BatchParseError { line: 2, .. }
        ));
    }
}
