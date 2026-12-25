use crate::models::{
    format_play_time, format_size, CollectionDetail, CollectionSummary, DiscoverFeed, Platform,
    Quality, QualityInfo, Track,
};
use crate::platforms::wy::{eapi_encrypt, parse_eapi_json};
use reqwest::Client;
use serde_json::{json, Value};
use std::time::Duration;

const CURATED_RANKINGS: &[(&str, &str, &str)] = &[
    ("19723756", "飙升榜", "每日更新 · 全网热度飙升单曲"),
    ("3779629", "新歌榜", "每日更新 · 近期发行热门新歌"),
    ("2884035", "原创榜", "每周更新 · 独立原创音乐精选"),
    ("3778678", "热歌榜", "每周更新 · 最受欢迎流行热曲"),
    ("991319590", "说唱榜", "每周更新 · 中文与海外说唱热单"),
    ("71385702", "ACG 榜", "每周更新 · 二次元与游戏原声"),
];

pub async fn fetch_discover_feed(
    client: &Client,
    plugin_collections: Vec<CollectionSummary>,
) -> DiscoverFeed {
    let (playlists, rankings) =
        tokio::join!(fetch_wy_hot_playlists(client), fetch_wy_rankings(client),);
    let featured = playlists.iter().take(4).cloned().collect();
    DiscoverFeed {
        featured,
        playlists,
        rankings,
        plugin_collections,
    }
}

pub async fn fetch_wy_hot_playlists(client: &Client) -> Vec<CollectionSummary> {
    let fut = async {
        let payload = json!({
            "cat": "全部",
            "order": "hot",
            "limit": 16,
            "offset": 0,
            "total": true,
            "e_r": false,
        });
        let params = eapi_encrypt("/api/playlist/list", &payload)?;
        let resp = client
            .post("https://interface.music.163.com/eapi/playlist/list")
            .header(
                "User-Agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36",
            )
            .header("Referer", "https://music.163.com/")
            .form(&[("params", params)])
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        let val = parse_eapi_json(&bytes)?;
        let list = val
            .get("playlists")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut out = Vec::with_capacity(list.len());
        for item in list {
            let Some(id) = item.get("id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let title = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if title.is_empty() {
                continue;
            }
            let creator = item
                .pointer("/creator/nickname")
                .and_then(|v| v.as_str())
                .unwrap_or("精选歌单")
                .to_string();
            let cover_url = item
                .get("coverImgUrl")
                .and_then(|v| v.as_str())
                .map(|s| s.replace("http://", "https://"));
            let track_count = item
                .get("trackCount")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32);
            let play_count = item.get("playCount").and_then(|v| v.as_u64());
            out.push(CollectionSummary {
                id: id.to_string(),
                source: "wy".into(),
                kind: "playlist".into(),
                title,
                subtitle: creator,
                cover_url,
                track_count,
                play_count,
                plugin_id: None,
            });
        }
        Ok::<Vec<CollectionSummary>, String>(out)
    };

    match tokio::time::timeout(Duration::from_secs(5), fut).await {
        Ok(Ok(list)) if !list.is_empty() => list,
        _ => curated_fallback_rankings()
            .into_iter()
            .map(|mut c| {
                c.kind = "playlist".into();
                c
            })
            .collect(),
    }
}

pub async fn fetch_wy_rankings(client: &Client) -> Vec<CollectionSummary> {
    let fut = async {
        let resp = client
            .get("https://music.163.com/api/toplist")
            .header(
                "User-Agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36",
            )
            .header("Referer", "https://music.163.com/")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let val: Value = resp.json().await.map_err(|e| e.to_string())?;
        let list = val
            .get("list")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        let mut out = Vec::new();
        for item in list.into_iter().take(18) {
            let Some(id) = item.get("id").and_then(|v| v.as_i64()) else {
                continue;
            };
            let title = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if title.is_empty() {
                continue;
            }
            let freq = item
                .get("updateFrequency")
                .and_then(|v| v.as_str())
                .unwrap_or("实时更新")
                .to_string();
            let cover_url = item
                .get("coverImgUrl")
                .and_then(|v| v.as_str())
                .map(|s| s.replace("http://", "https://"));
            let track_count = item
                .get("trackCount")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32);
            let play_count = item.get("playCount").and_then(|v| v.as_u64());
            out.push(CollectionSummary {
                id: id.to_string(),
                source: "wy".into(),
                kind: "ranking".into(),
                title,
                subtitle: freq,
                cover_url,
                track_count,
                play_count,
                plugin_id: None,
            });
        }
        Ok::<Vec<CollectionSummary>, String>(out)
    };

    match tokio::time::timeout(Duration::from_secs(5), fut).await {
        Ok(Ok(list)) if !list.is_empty() => list,
        _ => curated_fallback_rankings(),
    }
}

pub async fn fetch_wy_playlist_detail(
    client: &Client,
    playlist_id: &str,
    kind: &str,
) -> Result<CollectionDetail, String> {
    let id_num: i64 = playlist_id
        .trim()
        .parse()
        .map_err(|_| "invalid playlist id".to_string())?;
    let payload = json!({
        "id": id_num,
        "n": 100,
        "s": 0,
        "e_r": false,
    });
    let params = eapi_encrypt("/api/v6/playlist/detail", &payload)?;
    let resp = client
        .post("https://interface.music.163.com/eapi/v6/playlist/detail")
        .timeout(Duration::from_secs(6))
        .header(
            "User-Agent",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36",
        )
        .header("Referer", "https://music.163.com/")
        .form(&[("params", params)])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("playlist detail HTTP {}", resp.status().as_u16()));
    }

    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let val = parse_eapi_json(&bytes)?;
    let pl = val
        .get("playlist")
        .ok_or_else(|| "playlist not found".to_string())?;

    let title = pl
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("歌单")
        .to_string();
    let description = pl
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let subtitle = pl
        .pointer("/creator/nickname")
        .and_then(|v| v.as_str())
        .unwrap_or("网易云音乐")
        .to_string();
    let cover_url = pl
        .get("coverImgUrl")
        .and_then(|v| v.as_str())
        .map(|s| s.replace("http://", "https://"));
    let play_count = pl.get("playCount").and_then(|v| v.as_u64());

    let raw_tracks = pl
        .get("tracks")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut tracks = Vec::with_capacity(raw_tracks.len());
    for item in raw_tracks {
        let Some(song_id_num) = item.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let songmid = song_id_num.to_string();
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let singer = item
            .get("ar")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                    .collect::<Vec<_>>()
                    .join("、")
            })
            .unwrap_or_default();
        let album_name = item
            .pointer("/al/name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let album_id = item
            .pointer("/al/id")
            .and_then(|v| v.as_i64())
            .map(|n| n.to_string())
            .unwrap_or_default();
        let pic_url = item
            .pointer("/al/picUrl")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.replace("http://", "https://"));
        let duration_secs = item.get("dt").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0;

        let mut qualities = Vec::new();
        if let Some(hr) = item.get("hr").filter(|v| v.is_object()) {
            let size = hr.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            qualities.push(QualityInfo {
                quality: Quality::Flac24Bit,
                size: (size > 0).then(|| format_size(size)),
                hash: None,
            });
        }
        if let Some(sq) = item.get("sq").filter(|v| v.is_object()) {
            let size = sq.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            qualities.push(QualityInfo {
                quality: Quality::Flac,
                size: (size > 0).then(|| format_size(size)),
                hash: None,
            });
        }
        if let Some(h) = item.get("h").filter(|v| v.is_object()) {
            let size = h.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            qualities.push(QualityInfo {
                quality: Quality::Mp3320k,
                size: (size > 0).then(|| format_size(size)),
                hash: None,
            });
        }
        if qualities.is_empty() {
            qualities.push(QualityInfo {
                quality: Quality::Mp3320k,
                size: None,
                hash: None,
            });
        }

        tracks.push(Track {
            id: format!("wy_{songmid}"),
            source: Platform::Wy,
            songmid: songmid.clone(),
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
            str_media_mid: None,
            song_id: Some(songmid),
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        });
    }

    Ok(CollectionDetail {
        summary: CollectionSummary {
            id: playlist_id.to_string(),
            source: "wy".into(),
            kind: kind.to_string(),
            title,
            subtitle,
            cover_url,
            track_count: Some(tracks.len() as u32),
            play_count,
            plugin_id: None,
        },
        description,
        tracks,
    })
}

fn curated_fallback_rankings() -> Vec<CollectionSummary> {
    CURATED_RANKINGS
        .iter()
        .map(|(id, title, sub)| CollectionSummary {
            id: (*id).to_string(),
            source: "wy".into(),
            kind: "ranking".into(),
            title: (*title).to_string(),
            subtitle: (*sub).to_string(),
            cover_url: None,
            track_count: Some(100),
            play_count: None,
            plugin_id: None,
        })
        .collect()
}
