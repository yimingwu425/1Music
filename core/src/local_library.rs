use crate::models::{
    format_play_time, format_size, LocalAudioInspection, LyricBundle, Platform, Quality,
    QualityInfo, Track,
};
use crate::storage::Storage;
use crate::sync_util::RwLockExt;
use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

const AUDIO_EXTENSIONS: &[&str] = &["flac", "mp3", "m4a", "wav", "ogg", "aac", "opus"];
const MAX_SCAN_DEPTH: usize = 6;
const MAX_SCAN_FILES: usize = 2000;

#[derive(Debug, Clone)]
struct LocalEntry {
    track: Track,
    path: PathBuf,
    lyrics: LyricBundle,
}

#[derive(Debug, Default)]
struct LocalIndex {
    entries: HashMap<String, LocalEntry>,
    ordered_ids: Vec<String>,
}

pub struct LocalLibrary {
    storage: Arc<Storage>,
    index: RwLock<LocalIndex>,
}

impl LocalLibrary {
    pub fn new(storage: Arc<Storage>) -> Arc<Self> {
        Arc::new(Self {
            storage,
            index: RwLock::new(LocalIndex::default()),
        })
    }

    pub fn invalidate(&self) {
        let mut guard = self.index.write_or_recover();
        guard.entries.clear();
        guard.ordered_ids.clear();
    }

    pub fn scan(&self) -> Vec<Track> {
        let dir = PathBuf::from(crate::storage::expand_tilde(
            &self.storage.get_settings().download_dir,
        ));
        let mut files = Vec::new();
        collect_audio_files(&dir, 0, &mut files);
        files.sort_by(|a, b| {
            let ma = a.metadata().and_then(|m| m.modified()).ok();
            let mb = b.metadata().and_then(|m| m.modified()).ok();
            mb.cmp(&ma).then_with(|| a.cmp(b))
        });

        let mut map = HashMap::with_capacity(files.len());
        let mut order = Vec::with_capacity(files.len());
        let mut tracks = Vec::with_capacity(files.len());

        for path in files {
            if let Some(entry) = parse_local_file(&path) {
                order.push(entry.track.id.clone());
                tracks.push(entry.track.clone());
                map.insert(entry.track.id.clone(), entry);
            }
        }

        let mut guard = self.index.write_or_recover();
        guard.entries = map;
        guard.ordered_ids = order;
        tracks
    }

    pub fn list_tracks(&self) -> Vec<Track> {
        let guard = self.index.read_or_recover();
        if guard.ordered_ids.is_empty() {
            drop(guard);
            return self.scan();
        }
        guard
            .ordered_ids
            .iter()
            .filter_map(|id| guard.entries.get(id).map(|e| e.track.clone()))
            .collect()
    }

    pub fn get_path(&self, id: &str) -> Option<PathBuf> {
        let found = self
            .index
            .read_or_recover()
            .entries
            .get(id)
            .map(|e| e.path.clone());
        if found.is_some() {
            return found;
        }
        if self.index.read_or_recover().ordered_ids.is_empty() {
            let _ = self.scan();
            return self
                .index
                .read_or_recover()
                .entries
                .get(id)
                .map(|e| e.path.clone());
        }
        None
    }

    pub fn get_lyrics(&self, id: &str) -> Option<LyricBundle> {
        self.index
            .read_or_recover()
            .entries
            .get(id)
            .map(|e| e.lyrics.clone())
            .filter(|l| !l.lyric.trim().is_empty())
    }

    pub fn read_cover(&self, id: &str) -> Option<(Vec<u8>, String)> {
        let path = self.get_path(id)?;
        let tagged = Probe::open(&path).ok()?.read().ok()?;
        let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
        let pic = tag.pictures().first()?;
        let mime = pic
            .mime_type()
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| "image/jpeg".to_string());
        Some((pic.data().to_vec(), mime))
    }

    pub fn inspect_audio(&self, id: &str) -> Option<LocalAudioInspection> {
        let path = self.get_path(id)?;
        let track = self
            .index
            .read_or_recover()
            .entries
            .get(id)
            .map(|e| e.track.clone());
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("audio")
            .to_ascii_uppercase();
        let file_size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

        let mut format = ext;
        let mut duration_secs = track.as_ref().map(|t| t.duration_secs).unwrap_or(0.0);
        let mut sample_rate_hz = None;
        let mut bit_depth = None;
        let mut channels = None;
        let mut overall_bitrate_kbps = None;
        let mut audio_bitrate_kbps = None;
        let mut has_cover = false;
        let mut cover_mime = None;
        let mut lyric_lines = 0usize;
        let mut title = track.as_ref().map(|t| t.name.clone()).unwrap_or_default();
        let mut artist = track.as_ref().map(|t| t.singer.clone()).unwrap_or_default();
        let mut album = track
            .as_ref()
            .map(|t| t.album_name.clone())
            .unwrap_or_default();

        if let Ok(probe) = Probe::open(&path) {
            if let Some(ft) = probe.file_type() {
                format = format!("{ft:?}").to_ascii_uppercase();
            }
            if let Ok(tagged) = probe.read() {
                let props = tagged.properties();
                let dur = props.duration().as_secs_f64();
                if dur > 0.0 {
                    duration_secs = dur;
                }
                sample_rate_hz = props.sample_rate();
                bit_depth = props.bit_depth();
                channels = props.channels();
                overall_bitrate_kbps = props.overall_bitrate();
                audio_bitrate_kbps = props.audio_bitrate();

                if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                    if let Some(t) = tag.title().filter(|s| !s.trim().is_empty()) {
                        title = t.into_owned();
                    }
                    if let Some(a) = tag.artist().filter(|s| !s.trim().is_empty()) {
                        artist = a.into_owned();
                    }
                    if let Some(al) = tag.album().filter(|s| !s.trim().is_empty()) {
                        album = al.into_owned();
                    }
                    if let Some(pic) = tag.pictures().first() {
                        has_cover = true;
                        cover_mime = pic.mime_type().map(|m| m.as_str().to_string());
                    }
                    if let Some(lrc) = tag.get_string(&ItemKey::Lyrics) {
                        lyric_lines = lrc.lines().map(str::trim).filter(|l| !l.is_empty()).count();
                    }
                }
            }
        }

        Some(LocalAudioInspection {
            id: id.to_string(),
            file_name,
            format,
            file_size_bytes,
            duration_secs,
            sample_rate_hz,
            bit_depth,
            channels,
            overall_bitrate_kbps,
            audio_bitrate_kbps,
            has_cover,
            cover_mime,
            has_embedded_lyrics: lyric_lines > 0,
            lyric_lines,
            title,
            artist,
            album,
        })
    }
}

pub fn is_safe_local_audio_path(path: &Path, root: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    if !AUDIO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) {
        return false;
    }
    let Ok(canon_root) = std::fs::canonicalize(root) else {
        return false;
    };
    let Ok(canon_file) = std::fs::canonicalize(path) else {
        return false;
    };
    canon_file.is_file() && canon_file.starts_with(&canon_root)
}

fn collect_audio_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_SCAN_FILES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            collect_audio_files(&path, depth + 1, out);
        } else if ft.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if AUDIO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()) {
                    out.push(path);
                }
            }
        }
    }
}

fn parse_local_file(path: &Path) -> Option<LocalEntry> {
    let canonical = path.to_string_lossy().to_string();
    let hash = hex::encode(Sha256::digest(canonical.as_bytes()));
    let id = format!("local_{}", &hash[..16]);

    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string();
    let (fallback_artist, fallback_title) = match stem.split_once(" - ") {
        Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
        None => ("Local Library".to_string(), stem),
    };

    let mut title = fallback_title;
    let mut artist = fallback_artist;
    let mut album = String::new();
    let mut duration_secs = 0.0;
    let mut lyric_text = String::new();
    let mut has_cover = false;

    if let Ok(probe) = Probe::open(path) {
        if let Ok(tagged) = probe.read() {
            duration_secs = tagged.properties().duration().as_secs_f64();
            if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
                if let Some(t) = tag.title().filter(|s| !s.trim().is_empty()) {
                    title = t.into_owned();
                }
                if let Some(a) = tag.artist().filter(|s| !s.trim().is_empty()) {
                    artist = a.into_owned();
                }
                if let Some(al) = tag.album().filter(|s| !s.trim().is_empty()) {
                    album = al.into_owned();
                }
                if let Some(lrc) = tag.get_string(&ItemKey::Lyrics) {
                    lyric_text = lrc.to_string();
                }
                has_cover = !tag.pictures().is_empty();
            }
        }
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let quality = match ext.as_str() {
        "flac" | "wav" => Quality::Flac,
        _ => Quality::Mp3320k,
    };

    let pic_url = if has_cover {
        Some(format!("/api/local/cover/{id}"))
    } else {
        None
    };

    let track = Track {
        id: id.clone(),
        source: Platform::Local,
        songmid: id,
        name: title,
        singer: artist,
        album_name: album,
        album_id: String::new(),
        interval: format_play_time(duration_secs),
        duration_secs,
        pic_url,
        qualities: vec![QualityInfo {
            quality,
            size: (file_size > 0).then(|| format_size(file_size)),
            hash: None,
        }],
        hash: None,
        copyright_id: None,
        str_media_mid: None,
        song_id: None,
        lrc_url: None,
        local_path: Some(canonical),
        plugin_id: None,
    };

    Some(LocalEntry {
        track,
        path: path.to_path_buf(),
        lyrics: LyricBundle {
            lyric: lyric_text,
            ..Default::default()
        },
    })
}

pub fn content_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        _ => "application/octet-stream",
    }
}

/// Serve a local audio file with full HTTP byte-range support (for seeking in WKWebView/HTMLAudio).
pub async fn serve_local_audio_file(path: &Path, req_headers: &HeaderMap) -> Response {
    serve_local_audio_file_with_method(path, &axum::http::Method::GET, req_headers).await
}

/// Serve a local audio file for GET or HEAD without reading body bytes on HEAD.
pub async fn serve_local_audio_file_with_method(
    path: &Path,
    method: &axum::http::Method,
    req_headers: &HeaderMap,
) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return (StatusCode::NOT_FOUND, "local audio file not found").into_response();
    };
    let Ok(meta) = file.metadata().await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "stat error").into_response();
    };
    let total_len = meta.len();
    let content_type = content_type_for_path(path);
    let is_head = *method == axum::http::Method::HEAD;

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));

    if let Some(range_val) = req_headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        let Some((start, end)) = parse_byte_range(range_val, total_len) else {
            if let Ok(hv) = HeaderValue::from_str(&format!("bytes */{total_len}")) {
                headers.insert(header::CONTENT_RANGE, hv);
            }
            return (StatusCode::RANGE_NOT_SATISFIABLE, headers, Body::empty()).into_response();
        };
        let chunk_len = end - start + 1;
        if let Ok(hv) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total_len}")) {
            headers.insert(header::CONTENT_RANGE, hv);
        }
        if let Ok(hv) = HeaderValue::from_str(&chunk_len.to_string()) {
            headers.insert(header::CONTENT_LENGTH, hv);
        }
        if is_head {
            return (StatusCode::PARTIAL_CONTENT, headers, Body::empty()).into_response();
        }
        if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
            if let Ok(hv) = HeaderValue::from_str(&format!("bytes */{total_len}")) {
                headers.insert(header::CONTENT_RANGE, hv);
            }
            return (StatusCode::RANGE_NOT_SATISFIABLE, headers, Body::empty()).into_response();
        }
        let limited = file.take(chunk_len);
        let stream = futures_util::stream::unfold(limited, |mut f| async move {
            let mut buf = vec![0u8; 64 * 1024];
            match f.read(&mut buf).await {
                Ok(0) => None,
                Ok(n) => {
                    buf.truncate(n);
                    Some((Ok::<Vec<u8>, std::io::Error>(buf), f))
                }
                Err(e) => Some((Err(e), f)),
            }
        });
        return (
            StatusCode::PARTIAL_CONTENT,
            headers,
            Body::from_stream(stream),
        )
            .into_response();
    }

    if let Ok(hv) = HeaderValue::from_str(&total_len.to_string()) {
        headers.insert(header::CONTENT_LENGTH, hv);
    }
    if is_head {
        return (StatusCode::OK, headers, Body::empty()).into_response();
    }

    let stream = futures_util::stream::unfold(file, |mut f| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match f.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<Vec<u8>, std::io::Error>(buf), f))
            }
            Err(e) => Some((Err(e), f)),
        }
    });
    (StatusCode::OK, headers, Body::from_stream(stream)).into_response()
}

fn parse_byte_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = header_val.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (s, e) = first.split_once('-')?;
    let s = s.trim();
    let e = e.trim();
    if s.is_empty() {
        let suffix: u64 = e.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = s.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if e.is_empty() {
        total - 1
    } else {
        e.parse::<u64>().ok()?.min(total - 1)
    };
    (start <= end).then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scans_audio_files_and_serves_byte_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let audio_dir = dir.path().join("music");
        std::fs::create_dir_all(&audio_dir).unwrap();
        let audio_path = audio_dir.join("Artist - Song Title.mp3");
        let payload = b"0123456789abcdefghijklmnopqrstuvwxyz";
        std::fs::write(&audio_path, payload).unwrap();
        // Non-audio file should be ignored
        std::fs::write(audio_dir.join("notes.txt"), b"ignore me").unwrap();

        let db_path = dir.path().join("test.db");
        let storage = Arc::new(Storage::open(&db_path, audio_dir).unwrap());
        let lib = LocalLibrary::new(storage);
        let tracks = lib.scan();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].source, Platform::Local);
        assert_eq!(tracks[0].singer, "Artist");
        assert_eq!(tracks[0].name, "Song Title");

        // Full response (200 OK)
        let full_resp = serve_local_audio_file(&audio_path, &HeaderMap::new()).await;
        assert_eq!(full_resp.status(), StatusCode::OK);
        assert_eq!(
            full_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "audio/mpeg"
        );
        let full_bytes = axum::body::to_bytes(full_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&full_bytes[..], payload);

        // Partial range response (206 Partial Content)
        let mut req_headers = HeaderMap::new();
        req_headers.insert(header::RANGE, HeaderValue::from_static("bytes=10-19"));
        let partial_resp = serve_local_audio_file(&audio_path, &req_headers).await;
        assert_eq!(partial_resp.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            partial_resp.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 10-19/36"
        );
        let partial_bytes = axum::body::to_bytes(partial_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&partial_bytes[..], b"abcdefghij");

        // Unsatisfiable range returns 416 with Content-Range: bytes */<total>
        let mut bad_headers = HeaderMap::new();
        bad_headers.insert(header::RANGE, HeaderValue::from_static("bytes=999-1000"));
        let bad_resp = serve_local_audio_file(&audio_path, &bad_headers).await;
        assert_eq!(bad_resp.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(
            bad_resp.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes */36"
        );
    }
}
