use crate::models::FailureCode;
use reqwest::Client;
use std::time::Duration;

const MIN_FULL_TRACK_BYTES: u64 = 200_000;

#[derive(Debug, Clone)]
pub struct VerifiedUrl {
    pub content_type: Option<String>,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct VerifyError {
    pub kind: FailureCode,
    pub http_status: Option<u16>,
    pub detail: String,
}

fn parse_total_size(content_range: Option<&str>, content_length: Option<&str>) -> Option<u64> {
    if let Some(cr) = content_range {
        if let Some((_, total)) = cr.rsplit_once('/') {
            if let Ok(n) = total.trim().parse::<u64>() {
                return Some(n);
            }
        }
    }
    content_length.and_then(|cl| cl.trim().parse::<u64>().ok())
}

fn looks_like_audio_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    // FLAC
    if bytes.starts_with(b"fLaC") {
        return true;
    }
    // MP3 ID3 tag
    if bytes.starts_with(b"ID3") {
        return true;
    }
    // MP3 / ADTS frame sync (0xFF followed by 0xE0..0xFF)
    if bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        return true;
    }
    // OGG
    if bytes.starts_with(b"OggS") {
        return true;
    }
    // WAV / RIFF
    if bytes.starts_with(b"RIFF") {
        return true;
    }
    // M4A / MP4 ISO BMFF (`....ftyp`)
    if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        return true;
    }
    // Reject obvious HTML/JSON/XML text payloads
    let trimmed = bytes
        .iter()
        .copied()
        .skip_while(|b| b.is_ascii_whitespace())
        .take(16)
        .collect::<Vec<u8>>();
    !(trimmed.starts_with(b"<") || trimmed.starts_with(b"{") || trimmed.starts_with(b"["))
}

pub async fn verify_audio_url(
    client: &Client,
    url: &str,
    expected_duration_secs: f64,
) -> Result<VerifiedUrl, VerifyError> {
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(5))
        .header("Range", "bytes=0-4095")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        )
        .send()
        .await
        .map_err(|e| {
            let kind = if e.is_timeout() {
                FailureCode::NetworkTimeout
            } else {
                FailureCode::AllSourcesFailed
            };
            tracing::debug!(error = %e, kind = ?kind, "audio URL probe transport failed");
            VerifyError {
                kind,
                http_status: None,
                detail: e.to_string(),
            }
        })?;

    let status = resp.status();
    let code = status.as_u16();
    if code != 200 && code != 206 {
        let kind = match code {
            403 | 451 => FailureCode::CopyrightRestricted,
            408 | 504 => FailureCode::NetworkTimeout,
            _ => FailureCode::AllSourcesFailed,
        };
        tracing::debug!(http_status = code, kind = ?kind, "audio URL probe non-OK status");
        return Err(VerifyError {
            kind,
            http_status: Some(code),
            detail: format!("HTTP {code}"),
        });
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase());

    if let Some(ref ct) = content_type {
        if ct.starts_with("text/")
            || ct.contains("application/json")
            || ct.contains("application/xml")
            || ct.contains("text/html")
        {
            tracing::debug!(http_status = code, content_type = %ct, "audio URL probe rejected non-audio MIME");
            return Err(VerifyError {
                kind: FailureCode::AllSourcesFailed,
                http_status: Some(code),
                detail: format!("non-audio MIME: {ct}"),
            });
        }
    }

    let content_range = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let content_length = resp
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let total_bytes = parse_total_size(content_range.as_deref(), content_length.as_deref());

    let bytes = resp.bytes().await.map_err(|e| VerifyError {
        kind: FailureCode::NetworkTimeout,
        http_status: Some(code),
        detail: format!("failed reading probe bytes: {e}"),
    })?;

    if bytes.is_empty() {
        return Err(VerifyError {
            kind: FailureCode::AllSourcesFailed,
            http_status: Some(code),
            detail: "empty audio stream".into(),
        });
    }

    if !looks_like_audio_bytes(&bytes) {
        tracing::debug!(
            http_status = code,
            "audio URL probe rejected non-audio header bytes"
        );
        return Err(VerifyError {
            kind: FailureCode::AllSourcesFailed,
            http_status: Some(code),
            detail: "response body is not valid audio bytes".into(),
        });
    }

    let effective_total = total_bytes.unwrap_or(bytes.len() as u64);
    let expect_full_song = expected_duration_secs <= 0.0 || expected_duration_secs >= 60.0;
    if expect_full_song && effective_total > 0 && effective_total < MIN_FULL_TRACK_BYTES {
        tracing::debug!(
            effective_total,
            expected_duration_secs,
            "audio URL probe rejected small preview stub"
        );
        return Err(VerifyError {
            kind: FailureCode::PreviewOnlyRejected,
            http_status: Some(code),
            detail: format!("rejected small preview stub ({effective_total} bytes)"),
        });
    }

    Ok(VerifiedUrl {
        content_type,
        total_bytes,
    })
}
