use crate::models::FailureCode;
use futures_util::StreamExt;
use reqwest::Client;
use std::time::Duration;

const MAX_PROBE_BYTES: usize = 4096;
const MIN_FULL_TRACK_BYTES: u64 = 200_000;
const MIN_LONG_TRACK_NON_FLAC_BYTES: u64 = 520_000;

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

fn parse_total_size(
    status_code: u16,
    content_range: Option<&str>,
    content_length: Option<&str>,
) -> Option<u64> {
    if let Some(cr) = content_range {
        if let Some((_, total)) = cr.rsplit_once('/') {
            if let Ok(n) = total.trim().parse::<u64>() {
                return Some(n);
            }
        }
    }
    // For 206 Partial Content without a numeric `/total` in Content-Range,
    // Content-Length reflects only the 4KB range slice, not the full file size.
    if status_code == 206 {
        return None;
    }
    content_length.and_then(|cl| cl.trim().parse::<u64>().ok())
}

pub(crate) fn sniff_audio_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() < 4 {
        return None;
    }
    // FLAC
    if bytes.starts_with(b"fLaC") {
        return Some("audio/flac");
    }
    // MP3 ID3 tag
    if bytes.starts_with(b"ID3") {
        return Some("audio/mpeg");
    }
    // MP3 / ADTS frame sync (0xFF followed by 0xE0..0xFF)
    if bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        return Some("audio/mpeg");
    }
    // M4A / MP4 ISO BMFF (`....ftyp`)
    if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        return Some("audio/mp4");
    }
    // OGG
    if bytes.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    // WAV / RIFF
    if bytes.starts_with(b"RIFF") {
        return Some("audio/wav");
    }
    // WebM / Matroska EBML
    if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some("audio/webm");
    }
    None
}

fn looks_like_audio_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    if sniff_audio_mime(bytes).is_some() {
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

fn infer_referer(url: &str) -> Option<&'static str> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host.ends_with("music.126.net") || host.ends_with("163.com") {
        Some("https://music.163.com/")
    } else if host.ends_with("qqmusic.qq.com")
        || host.ends_with("tc.qq.com")
        || host.ends_with("y.qq.com")
    {
        Some("https://y.qq.com/")
    } else if host.ends_with("kuwo.cn") {
        Some("https://www.kuwo.cn/")
    } else if host.ends_with("kugou.com") {
        Some("https://www.kugou.com/")
    } else if host.ends_with("migu.cn") {
        Some("https://music.migu.cn/")
    } else if host.ends_with("bilivideo.com") || host.ends_with("bilibili.com") {
        Some("https://www.bilibili.com/")
    } else {
        None
    }
}

pub async fn verify_audio_url(
    client: &Client,
    url: &str,
    expected_duration_secs: f64,
) -> Result<VerifiedUrl, VerifyError> {
    let mut req = client
        .get(url)
        .timeout(Duration::from_secs(5))
        .header("Range", "bytes=0-4095")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        );
    if let Some(referer) = infer_referer(url) {
        req = req.header("Referer", referer);
    }

    let resp = req.send().await.map_err(|e| {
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

    let upstream_content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase());

    // Only reject explicitly text/JSON/XML/HTML responses before inspecting magic bytes;
    // working CDNs sometimes label audio streams as application/octet-stream or
    // application/x-www-form-urlencoded.
    if let Some(ref ct) = upstream_content_type {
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
    let total_bytes = parse_total_size(code, content_range.as_deref(), content_length.as_deref());

    // Read at most 4096 bytes from the response stream so 200 OK full-file CDNs never
    // download megabytes during probing.
    let mut bytes = Vec::with_capacity(MAX_PROBE_BYTES);
    let mut hit_eof = false;
    {
        let mut stream = resp.bytes_stream();
        while bytes.len() < MAX_PROBE_BYTES {
            match stream.next().await {
                Some(Ok(chunk)) => {
                    let remain = MAX_PROBE_BYTES - bytes.len();
                    let take = chunk.len().min(remain);
                    bytes.extend_from_slice(&chunk[..take]);
                }
                Some(Err(e)) => {
                    if bytes.is_empty() {
                        return Err(VerifyError {
                            kind: FailureCode::NetworkTimeout,
                            http_status: Some(code),
                            detail: format!("failed reading probe bytes: {e}"),
                        });
                    }
                    break;
                }
                None => {
                    hit_eof = true;
                    break;
                }
            }
        }
    }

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

    let sniffed_mime = sniff_audio_mime(&bytes);
    let content_type = match (&upstream_content_type, sniffed_mime) {
        (Some(ct), _) if ct.starts_with("audio/") => Some(ct.clone()),
        (_, Some(sniffed)) => Some(sniffed.to_string()),
        (other, None) => other.clone(),
    };

    let effective_total = total_bytes.or_else(|| hit_eof.then_some(bytes.len() as u64));
    let is_flac = content_type
        .as_deref()
        .map(|ct| ct.contains("flac"))
        .unwrap_or(false)
        || sniffed_mime == Some("audio/flac");
    let min_required_bytes = if expected_duration_secs >= 90.0 && !is_flac {
        MIN_LONG_TRACK_NON_FLAC_BYTES
    } else if expected_duration_secs <= 0.0 || expected_duration_secs >= 60.0 {
        MIN_FULL_TRACK_BYTES
    } else {
        0
    };

    if let Some(total) = effective_total {
        if min_required_bytes > 0 && total > 0 && total < min_required_bytes {
            tracing::debug!(
                effective_total = total,
                min_required_bytes,
                expected_duration_secs,
                "audio URL probe rejected small preview stub"
            );
            return Err(VerifyError {
                kind: FailureCode::PreviewOnlyRejected,
                http_status: Some(code),
                detail: format!("rejected small preview stub ({total} bytes)"),
            });
        }
    }

    Ok(VerifiedUrl {
        content_type,
        total_bytes,
    })
}
