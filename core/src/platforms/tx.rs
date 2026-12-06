use crate::models::{
    format_play_time, format_size, LyricBundle, Platform, Quality, QualityInfo, Track,
};
use crate::platforms::decode_html_entities;
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use reqwest::Client;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

const PART1_INDEXES: [usize; 8] = [23, 14, 6, 36, 16, 40, 7, 19];
const PART2_INDEXES: [usize; 8] = [16, 1, 32, 12, 19, 27, 8, 5];
const SCRAMBLE_VALUES: [u8; 20] = [
    89, 39, 179, 150, 218, 82, 58, 252, 177, 52, 186, 123, 120, 64, 242, 133, 143, 161, 121, 179,
];

pub fn zzc_sign(text: &str) -> String {
    let digest = Sha1::digest(text.as_bytes());
    let hex_hash = hex::encode_upper(digest);
    let chars: Vec<char> = hex_hash.chars().collect();

    let part1: String = PART1_INDEXES
        .iter()
        .filter_map(|&idx| chars.get(idx))
        .collect();
    let part2: String = PART2_INDEXES
        .iter()
        .filter_map(|&idx| chars.get(idx))
        .collect();

    let mut xored = [0u8; 20];
    for (i, &scramble) in SCRAMBLE_VALUES.iter().enumerate() {
        xored[i] = digest[i] ^ scramble;
    }
    let part3: String = B64
        .encode(xored)
        .chars()
        .filter(|c| !matches!(c, '/' | '+' | '='))
        .collect();

    format!("zzc{part1}{part3}{part2}").to_ascii_lowercase()
}

pub async fn search(
    client: &Client,
    query: &str,
    page: u32,
    limit: u32,
) -> Result<Vec<Track>, String> {
    let payload = json!({
        "comm": {
            "ct": "11",
            "cv": "14090508",
            "v": "14090508",
            "tmeAppID": "qqmusic",
            "phonetype": "EBG-AN10",
            "deviceScore": "553.47",
            "devicelevel": "50",
            "newdevicelevel": "20",
            "rom": "HuaWei/EMOTION/EmotionUI_14.2.0",
            "os_ver": "12",
            "OpenUDID": "0",
            "OpenUDID2": "0",
            "QIMEI36": "0",
            "udid": "0",
            "chid": "0",
            "aid": "0",
            "oaid": "0",
            "taid": "0",
            "tid": "0",
            "wid": "0",
            "uid": "0",
            "sid": "0",
            "modeSwitch": "6",
            "teenMode": "0",
            "ui_mode": "2",
            "nettype": "1020",
            "v4ip": ""
        },
        "req": {
            "module": "music.search.SearchCgiService",
            "method": "DoSearchForQQMusicDesktop",
            "param": {
                "search_type": 0,
                "query": query,
                "page_num": page.max(1),
                "num_per_page": limit.clamp(1, 50),
                "highlight": 0,
                "nqc_flag": 0,
                "multi_zhida": 0,
                "cat": 2,
                "grp": 1,
                "sin": 0,
                "sem": 0
            }
        }
    });

    let body_str = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
    let sign = zzc_sign(&body_str);
    let url = format!("https://u.y.qq.com/cgi-bin/musics.fcg?sign={sign}");

    let resp = client
        .post(&url)
        .header("User-Agent", "QQMusic 14090508(android 12)")
        .header("Content-Type", "application/json")
        .body(body_str)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let list = val
        .pointer("/req/data/body/item_song")
        .or_else(|| val.pointer("/req/data/body/song/list"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut tracks = Vec::with_capacity(list.len());
    for item in list {
        let Some(songmid) = item
            .get("mid")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let song_id = item
            .get("id")
            .and_then(|v| v.as_i64())
            .map(|n| n.to_string())
            .or_else(|| {
                item.get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            });
        let name = decode_html_entities(
            item.get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default(),
        );
        if name.is_empty() {
            continue;
        }
        let singer = item
            .get("singer")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(|n| n.as_str()))
                    .map(decode_html_entities)
                    .collect::<Vec<_>>()
                    .join("、")
            })
            .unwrap_or_default();

        let album_name = decode_html_entities(
            item.pointer("/album/name")
                .and_then(|v| v.as_str())
                .unwrap_or_default(),
        );
        let album_mid = item
            .pointer("/album/mid")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let album_id = item
            .pointer("/album/id")
            .and_then(|v| v.as_i64())
            .map(|n| n.to_string())
            .unwrap_or_else(|| album_mid.clone());

        let duration_secs = item.get("interval").and_then(|v| v.as_f64()).unwrap_or(0.0);

        let pic_url = if !album_mid.is_empty() && album_mid != "空" {
            Some(format!(
                "https://y.gtimg.cn/music/photo_new/T002R500x500M000{album_mid}.jpg"
            ))
        } else {
            item.pointer("/singer/0/mid")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|smid| {
                    format!("https://y.gtimg.cn/music/photo_new/T001R500x500M000{smid}.jpg")
                })
        };

        let file = item.get("file");
        let str_media_mid = file
            .and_then(|f| f.get("media_mid"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| songmid.to_string());

        let mut qualities = Vec::new();
        if let Some(f) = file {
            let size_hires = f.get("size_hires").and_then(|v| v.as_u64()).unwrap_or(0);
            let size_flac = f.get("size_flac").and_then(|v| v.as_u64()).unwrap_or(0);
            let size_320 = f.get("size_320mp3").and_then(|v| v.as_u64()).unwrap_or(0);
            let size_128 = f.get("size_128mp3").and_then(|v| v.as_u64()).unwrap_or(0);

            if size_hires > 0 {
                qualities.push(QualityInfo {
                    quality: Quality::Flac24Bit,
                    size: Some(format_size(size_hires)),
                    hash: None,
                });
            }
            if size_flac > 0 {
                qualities.push(QualityInfo {
                    quality: Quality::Flac,
                    size: Some(format_size(size_flac)),
                    hash: None,
                });
            }
            if size_320 > 0 {
                qualities.push(QualityInfo {
                    quality: Quality::Mp3320k,
                    size: Some(format_size(size_320)),
                    hash: None,
                });
            }
            if size_128 > 0 {
                qualities.push(QualityInfo {
                    quality: Quality::Mp3128k,
                    size: Some(format_size(size_128)),
                    hash: None,
                });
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
            id: format!("tx_{songmid}"),
            source: Platform::Tx,
            songmid: songmid.to_string(),
            name,
            singer,
            album_name,
            album_id,
            interval: format_play_time(duration_secs),
            duration_secs,
            pic_url,
            qualities,
            hash: None,
            copyright_id: None,
            str_media_mid: Some(str_media_mid),
            song_id,
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        });
    }

    Ok(tracks)
}

pub async fn fetch_lyric(client: &Client, track: &Track) -> Result<LyricBundle, String> {
    let url = format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={}&format=json&nobase64=1",
        track.songmid
    );
    let resp = client
        .get(&url)
        .header("Referer", "https://y.qq.com/")
        .header("User-Agent", "Mozilla/5.0")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let lyric = decode_html_entities(
        val.get("lyric")
            .and_then(|v| v.as_str())
            .unwrap_or_default(),
    );
    let tlyric = decode_html_entities(
        val.get("trans")
            .and_then(|v| v.as_str())
            .unwrap_or_default(),
    );
    Ok(LyricBundle {
        lyric,
        tlyric,
        rlyric: String::new(),
        lxlyric: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zzc_sign_matches_expected_format() {
        let s = zzc_sign(r#"{"comm":{},"req":{}}"#);
        assert!(s.starts_with("zzc"));
        assert!(s.len() >= 30);
        assert!(s.chars().all(|c| c.is_ascii_alphanumeric()));
    }
}
