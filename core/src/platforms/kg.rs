use crate::models::{
    format_play_time, format_size, LyricBundle, Platform, Quality, QualityInfo, Track,
};
use crate::platforms::decode_html_entities;
use base64::Engine;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Client;
use serde_json::Value;

fn parse_search_items(json: &Value) -> Vec<Track> {
    let items = match json
        .pointer("/data/info")
        .or_else(|| json.pointer("/data/lists"))
        .and_then(|v| v.as_array())
    {
        Some(arr) => arr,
        None => return Vec::new(),
    };

    let mut tracks = Vec::with_capacity(items.len());
    for item in items {
        let raw_hash = item
            .get("hash")
            .or_else(|| item.get("FileHash"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim();
        if raw_hash.is_empty() {
            continue;
        }
        let file_hash = raw_hash.to_ascii_uppercase();

        let mut qualities = Vec::new();
        let res_size = item
            .get("ResFileSize")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if res_size > 0 {
            let res_hash = item
                .get("ResFileHash")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_ascii_uppercase())
                .filter(|s| !s.is_empty());
            qualities.push(QualityInfo {
                quality: Quality::Flac24Bit,
                size: Some(format_size(res_size)),
                hash: res_hash,
            });
        }

        let sq_hash = item
            .get("sqhash")
            .or_else(|| item.get("SQFileHash"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty());
        let sq_size = item
            .get("sqfilesize")
            .or_else(|| item.get("SQFileSize"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if sq_size > 0 || sq_hash.is_some() {
            qualities.push(QualityInfo {
                quality: Quality::Flac,
                size: (sq_size > 0).then(|| format_size(sq_size)),
                hash: sq_hash,
            });
        }

        let hq_hash = item
            .get("320hash")
            .or_else(|| item.get("HQFileHash"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty());
        let hq_size = item
            .get("320filesize")
            .or_else(|| item.get("HQFileSize"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if hq_size > 0 || hq_hash.is_some() {
            qualities.push(QualityInfo {
                quality: Quality::Mp3320k,
                size: (hq_size > 0).then(|| format_size(hq_size)),
                hash: hq_hash,
            });
        }

        let std_size = item
            .get("filesize")
            .or_else(|| item.get("FileSize"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if std_size > 0 || qualities.is_empty() {
            qualities.push(QualityInfo {
                quality: Quality::Mp3128k,
                size: (std_size > 0).then(|| format_size(std_size)),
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
                item.get("singername")
                    .or_else(|| item.get("SingerName"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            });

        let ori_name = item
            .get("songname")
            .or_else(|| item.get("songname_original"))
            .or_else(|| item.get("OriSongName"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let suffix = item.get("Suffix").and_then(|v| v.as_str()).unwrap_or("");
        let full_name = if suffix.is_empty() {
            ori_name.to_string()
        } else {
            format!("{ori_name} {suffix}")
        };

        let dur = item
            .get("duration")
            .or_else(|| item.get("Duration"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let songmid = item
            .get("audio_id")
            .or_else(|| item.get("Audioid"))
            .or_else(|| item.get("album_audio_id"))
            .and_then(|v| {
                v.as_i64()
                    .filter(|&n| n > 0)
                    .map(|n| n.to_string())
                    .or_else(|| v.as_str().filter(|s| !s.is_empty()).map(|s| s.to_string()))
            })
            .unwrap_or_else(|| file_hash.clone());
        let album_id = item
            .get("album_id")
            .or_else(|| item.get("AlbumID"))
            .and_then(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .unwrap_or_default();
        let pic = item
            .pointer("/trans_param/union_cover")
            .or_else(|| item.get("Image"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| {
                let sized = s.replace("{size}", "400");
                if let Some(rest) = sized.strip_prefix("http://") {
                    format!("https://{rest}")
                } else {
                    sized
                }
            });

        tracks.push(Track {
            id: format!("kg_{file_hash}"),
            source: Platform::Kg,
            songmid,
            name: decode_html_entities(&full_name),
            singer: decode_html_entities(&singer),
            album_name: decode_html_entities(
                item.get("album_name")
                    .or_else(|| item.get("AlbumName"))
                    .and_then(|v| v.as_str())
                    .unwrap_or(""),
            ),
            album_id,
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
    tracks
}

pub async fn search(
    client: &Client,
    query: &str,
    page: u32,
    limit: u32,
) -> Result<Vec<Track>, String> {
    let encoded = utf8_percent_encode(query, NON_ALPHANUMERIC).to_string();
    let page_num = page.max(1);
    let page_size = limit.clamp(1, 50);
    let url = format!(
        "http://mobilecdn.kugou.com/api/v3/search/song?format=json&keyword={encoded}&page={page_num}&pagesize={page_size}&showtype=1"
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

    Ok(parse_search_items(&json))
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_mobilecdn_v3_search_response_with_hashes_and_https_cover() {
        let payload = json!({
            "status": 1,
            "errcode": 0,
            "data": {
                "total": 1,
                "info": [
                    {
                        "hash": "b3a52a7a958bf0aed0ebfba2e9a818b7",
                        "filesize": 4317292,
                        "320hash": "1b56126a8a03924f1dd066259c095cbc",
                        "320filesize": 10792943,
                        "sqhash": "0a69169202de95aaf24a9944ccf0730d",
                        "sqfilesize": 31633244,
                        "songname": "晴天",
                        "singername": "周杰伦",
                        "album_name": "叶惠美",
                        "album_id": "966846",
                        "audio_id": 20505418,
                        "duration": 269,
                        "trans_param": {
                            "union_cover": "http://imge.kugou.com/stdmusic/{size}/20230920/cover.jpg"
                        }
                    }
                ]
            }
        });
        let tracks = parse_search_items(&payload);
        assert_eq!(tracks.len(), 1);
        let t = &tracks[0];
        assert_eq!(t.name, "晴天");
        assert_eq!(t.singer, "周杰伦");
        assert_eq!(t.songmid, "20505418");
        assert_eq!(t.hash.as_deref(), Some("B3A52A7A958BF0AED0EBFBA2E9A818B7"));
        assert_eq!(
            t.pic_url.as_deref(),
            Some("https://imge.kugou.com/stdmusic/400/20230920/cover.jpg")
        );
        assert_eq!(t.qualities.len(), 3);
        assert_eq!(t.qualities[0].quality, Quality::Flac);
        assert_eq!(
            t.qualities[0].hash.as_deref(),
            Some("0A69169202DE95AAF24A9944CCF0730D")
        );
    }
}
