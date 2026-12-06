use crate::models::{
    format_play_time, format_size, now_millis, LyricBundle, Platform, Quality, QualityInfo, Track,
};
use md5::{Digest, Md5};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Client;
use serde_json::Value;

const DEVICE_ID: &str = "963B7AA0D21511ED807EE5846EC87D20";
const SIGN_SALT: &str = "6cdc72a439cef99a3418d2a78aa28c73yyapp2d16148780a1dcc7408e06336b98cfd50";

pub async fn search(
    client: &Client,
    query: &str,
    page: u32,
    limit: u32,
) -> Result<Vec<Track>, String> {
    let ts = now_millis().to_string();
    let sign_raw = format!("{query}{SIGN_SALT}{DEVICE_ID}{ts}");
    let sign = hex::encode(Md5::digest(sign_raw.as_bytes()));

    let encoded_text = utf8_percent_encode(query, NON_ALPHANUMERIC).to_string();
    let url = format!(
        "https://jadeite.migu.cn/music_search/v3/search/searchAll?isCorrect=0&isCopyright=1&searchSwitch=%7B%22song%22%3A1%2C%22album%22%3A0%2C%22singer%22%3A0%2C%22tagSong%22%3A1%2C%22mvSong%22%3A0%2C%22bestShow%22%3A1%2C%22songlist%22%3A0%2C%22lyricSong%22%3A0%7D&pageSize={}&text={}&pageNo={}&sort=0&sid=USS",
        limit.clamp(1, 50),
        encoded_text,
        page.max(1)
    );

    let resp = client
        .get(&url)
        .header("uiVersion", "A_music_3.6.1")
        .header("deviceId", DEVICE_ID)
        .header("timestamp", &ts)
        .header("sign", &sign)
        .header("channel", "0146921")
        .header(
            "User-Agent",
            "Mozilla/5.0 (Linux; U; Android 11.0.0; zh-cn; MI 11 Build/OPR1.170623.032) AppleWebKit/534.30 (KHTML, like Gecko) Version/4.0 Mobile Safari/534.30",
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let groups = val
        .pointer("/songResultData/resultList")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut tracks = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for group in groups {
        let Some(items) = group.as_array() else {
            continue;
        };
        for item in items {
            let copyright_id = item
                .get("copyrightId")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let song_id = item
                .get("songId")
                .and_then(|v| v.as_str())
                .unwrap_or(&copyright_id)
                .to_string();
            if copyright_id.is_empty() || !seen.insert(copyright_id.clone()) {
                continue;
            }
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let singer = item
                .get("singerList")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|s| s.get("name").and_then(|n| n.as_str()))
                        .collect::<Vec<_>>()
                        .join("、")
                })
                .unwrap_or_default();
            let album_name = item
                .get("album")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let album_id = item
                .get("albumId")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let duration_secs = item.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let pic_url = item
                .get("img3")
                .or_else(|| item.get("img2"))
                .or_else(|| item.get("img1"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| {
                    if s.starts_with("http") {
                        s.replace("http://", "https://")
                    } else {
                        format!("https://d.musicapp.migu.cn{s}")
                    }
                });
            let lrc_url = item
                .get("lyricUrl")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());

            let mut qualities = Vec::new();
            if let Some(formats) = item.get("audioFormats").and_then(|v| v.as_array()) {
                for fmt in formats {
                    let format_type = fmt
                        .get("formatType")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let size = fmt
                        .get("asize")
                        .or_else(|| fmt.get("isize"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let q = match format_type {
                        "ZQ24" => Some(Quality::Flac24Bit),
                        "SQ" => Some(Quality::Flac),
                        "HQ" => Some(Quality::Mp3320k),
                        "PQ" => Some(Quality::Mp3128k),
                        _ => None,
                    };
                    if let Some(quality) = q {
                        if !qualities.iter().any(|x: &QualityInfo| x.quality == quality) {
                            qualities.push(QualityInfo {
                                quality,
                                size: (size > 0).then(|| format_size(size)),
                                hash: None,
                            });
                        }
                    }
                }
            }
            if qualities.is_empty() {
                qualities.push(QualityInfo {
                    quality: Quality::Mp3128k,
                    size: None,
                    hash: None,
                });
            }

            tracks.push(Track {
                id: format!("mg_{copyright_id}"),
                source: Platform::Mg,
                songmid: song_id.clone(),
                name,
                singer,
                album_name,
                album_id,
                interval: format_play_time(duration_secs),
                duration_secs,
                pic_url,
                qualities,
                hash: None,
                copyright_id: Some(copyright_id),
                str_media_mid: None,
                song_id: Some(song_id),
                lrc_url,
                local_path: None,
                plugin_id: None,
            });
        }
    }

    Ok(tracks)
}

pub async fn fetch_lyric(client: &Client, track: &Track) -> Result<LyricBundle, String> {
    let Some(url) = track.lrc_url.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(LyricBundle::default());
    };
    let resp = client
        .get(url)
        .header("User-Agent", "Mozilla/5.0")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let lyric = resp.text().await.map_err(|e| e.to_string())?;
    Ok(LyricBundle {
        lyric,
        tlyric: String::new(),
        rlyric: String::new(),
        lxlyric: String::new(),
    })
}
