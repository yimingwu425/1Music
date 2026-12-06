use crate::models::{
    format_play_time, format_size, LyricBundle, Platform, Quality, QualityInfo, Track,
};
use crate::platforms::decode_html_entities;
use base64::Engine;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Client;
use serde_json::Value;

pub async fn search(
    client: &Client,
    query: &str,
    page: u32,
    limit: u32,
) -> Result<Vec<Track>, String> {
    let encoded = utf8_percent_encode(query, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "http://songsearch.kugou.com/song_search_v2?platform=AndroidFilter&iscorrection=1&keyword={encoded}&hifiquality=0&pagesize={limit}&PrivilegeFilter=0&page={page}"
    );
    let json: Value = client
        .get(&url)
        .header("User-Agent", "Mozilla/5.0")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let lists = match json.pointer("/data/lists").and_then(|v| v.as_array()) {
        Some(arr) => arr,
        None => return Ok(Vec::new()),
    };

    let mut tracks = Vec::with_capacity(lists.len());
    for item in lists {
        let file_hash = item
            .get("FileHash")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if file_hash.is_empty() {
            continue;
        }
        let mut qualities = Vec::new();
        let res_size = item
            .get("ResFileSize")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if res_size > 0 {
            qualities.push(QualityInfo {
                quality: Quality::Flac24Bit,
                size: Some(format_size(res_size)),
                hash: item
                    .get("ResFileHash")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            });
        }
        let sq_size = item.get("SQFileSize").and_then(|v| v.as_u64()).unwrap_or(0);
        if sq_size > 0 {
            qualities.push(QualityInfo {
                quality: Quality::Flac,
                size: Some(format_size(sq_size)),
                hash: item
                    .get("SQFileHash")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            });
        }
        let hq_size = item.get("HQFileSize").and_then(|v| v.as_u64()).unwrap_or(0);
        if hq_size > 0 {
            qualities.push(QualityInfo {
                quality: Quality::Mp3320k,
                size: Some(format_size(hq_size)),
                hash: item
                    .get("HQFileHash")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            });
        }
        let std_size = item.get("FileSize").and_then(|v| v.as_u64()).unwrap_or(0);
        if std_size > 0 || qualities.is_empty() {
            qualities.push(QualityInfo {
                quality: Quality::Mp3128k,
                size: if std_size > 0 {
                    Some(format_size(std_size))
                } else {
                    None
                },
                hash: Some(file_hash.clone()),
            });
        }

        let singer = item
            .get("Singers")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(|n| n.as_str()))
                    .collect::<Vec<_>>()
                    .join("、")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                item.get("SingerName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            });

        let ori_name = item
            .get("OriSongName")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let suffix = item.get("Suffix").and_then(|v| v.as_str()).unwrap_or("");
        let full_name = if suffix.is_empty() {
            ori_name.to_string()
        } else {
            format!("{ori_name} {suffix}")
        };

        let dur = item.get("Duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let songmid = item
            .get("Audioid")
            .and_then(|v| {
                v.as_i64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_str().map(|s| s.to_string()))
            })
            .unwrap_or_else(|| file_hash.clone());
        let pic = item
            .get("Image")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.replace("{size}", "400"));

        tracks.push(Track {
            id: format!("kg_{file_hash}"),
            source: Platform::Kg,
            songmid,
            name: decode_html_entities(&full_name),
            singer: decode_html_entities(&singer),
            album_name: decode_html_entities(
                item.get("AlbumName").and_then(|v| v.as_str()).unwrap_or(""),
            ),
            album_id: item
                .get("AlbumID")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            interval: format_play_time(dur),
            duration_secs: dur,
            pic_url: pic,
            qualities,
            hash: Some(file_hash),
            copyright_id: None,
            str_media_mid: None,
            song_id: None,
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        });
    }
    Ok(tracks)
}

pub async fn fetch_lyric(client: &Client, track: &Track) -> Result<LyricBundle, String> {
    let hash = track.hash.as_deref().unwrap_or(&track.songmid);
    let timelength = (track.duration_secs * 1000.0) as u64;
    let kw = utf8_percent_encode(&track.name, NON_ALPHANUMERIC).to_string();
    let search_url = format!(
        "http://lyrics.kugou.com/search?ver=1&man=yes&client=pc&keyword={kw}&hash={hash}&timelength={timelength}&lrctxt=1"
    );
    let search_json: Value = client
        .get(&search_url)
        .header("KG-RC", "1")
        .header("User-Agent", "KuGou2012-9020-ExpandSearchManager")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;

    let cand = match search_json
        .get("candidates")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
    {
        Some(c) => c,
        None => return Ok(LyricBundle::default()),
    };
    let id = cand.get("id").and_then(|v| v.as_str()).unwrap_or_default();
    let accesskey = cand
        .get("accesskey")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if id.is_empty() || accesskey.is_empty() {
        return Ok(LyricBundle::default());
    }

    let dl_url = format!(
        "http://lyrics.kugou.com/download?ver=1&client=pc&id={id}&accesskey={accesskey}&fmt=lrc&charset=utf8"
    );
    let dl_json: Value = client
        .get(&dl_url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let content_b64 = dl_json
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content_b64)
        .unwrap_or_default();
    let lyric = String::from_utf8_lossy(&bytes).to_string();
    Ok(LyricBundle {
        lyric,
        ..Default::default()
    })
}
