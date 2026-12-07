use crate::models::{format_play_time, LyricBundle, Platform, Quality, QualityInfo, Track};
use crate::platforms::decode_html_entities;
use base64::Engine;
use flate2::read::ZlibDecoder;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use regex::Regex;
use reqwest::Client;
use serde_json::Value;
use std::io::Read;
use std::sync::OnceLock;

fn minfo_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"level:(\w+),bitrate:(\d+),format:(\w+),size:([\w.]+)").ok())
        .as_ref()
}

fn lyric_tag_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<-?\d+,-?\d+(?:,-?\d+)?>").ok())
        .as_ref()
}

pub async fn search(
    client: &Client,
    query: &str,
    page: u32,
    limit: u32,
) -> Result<Vec<Track>, String> {
    let encoded = utf8_percent_encode(query, NON_ALPHANUMERIC).to_string();
    let pn = page.saturating_sub(1);
    let url = format!(
        "http://search.kuwo.cn/r.s?client=kt&all={encoded}&pn={pn}&rn={limit}&uid=794762570&ver=kwplayer_ar_9.2.2.1&vipver=1&show_copyright_off=1&newver=1&ft=music&cluster=0&strategy=2012&encoding=utf8&rformat=json&vermerge=1&mobi=1&issubtitle=1"
    );
    let text = client
        .get(&url)
        .header("User-Agent", "Mozilla/5.0")
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;

    // Kuwo sometimes emits single-quoted JSON keys; try strict JSON first, then fallback
    let json: Value = serde_json::from_str(&text)
        .or_else(|_| serde_json::from_str(&text.replace('\'', "\"")))
        .map_err(|e| format!("kw json parse: {e}"))?;

    let abslist = match json.get("abslist").and_then(|v| v.as_array()) {
        Some(arr) => arr,
        None => return Ok(Vec::new()),
    };

    let mut tracks = Vec::with_capacity(abslist.len());
    for item in abslist {
        let rid = item
            .get("MUSICRID")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .replace("MUSIC_", "");
        if rid.is_empty() {
            continue;
        }
        let n_minfo = item
            .get("N_MINFO")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let mut qualities = Vec::new();
        for seg in n_minfo.split(';') {
            if let Some(cap) = minfo_regex().and_then(|re| re.captures(seg)) {
                let bitrate = &cap[2];
                let size = cap[4].to_ascii_uppercase();
                let q = match bitrate {
                    "4000" => Some(Quality::Flac24Bit),
                    "2000" => Some(Quality::Flac),
                    "320" => Some(Quality::Mp3320k),
                    "128" => Some(Quality::Mp3128k),
                    _ => None,
                };
                if let Some(quality) = q {
                    if !qualities.iter().any(|x: &QualityInfo| x.quality == quality) {
                        qualities.push(QualityInfo {
                            quality,
                            size: Some(size),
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

        let dur: f64 = item
            .get("DURATION")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .or_else(|| v.as_f64())
            })
            .unwrap_or(0.0);
        let pic = item
            .get("web_albumpic_short")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| {
                if s.starts_with("http://") || s.starts_with("https://") {
                    upgrade_kuwo_pic_url(s)
                } else {
                    format!(
                        "https://img4.kuwo.cn/star/albumcover/{}",
                        s.trim_start_matches('/')
                    )
                }
            });

        tracks.push(Track {
            id: format!("kw_{rid}"),
            source: Platform::Kw,
            songmid: rid,
            name: decode_html_entities(item.get("SONGNAME").and_then(|v| v.as_str()).unwrap_or("")),
            singer: decode_html_entities(
                &item
                    .get("ARTIST")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .replace('&', "、"),
            ),
            album_name: decode_html_entities(
                item.get("ALBUM").and_then(|v| v.as_str()).unwrap_or(""),
            ),
            album_id: item
                .get("ALBUMID")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            interval: format_play_time(dur),
            duration_secs: dur,
            pic_url: pic,
            qualities,
            hash: None,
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

fn upgrade_kuwo_pic_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(mut parsed) = url::Url::parse(trimmed) {
        if parsed.scheme() == "http" {
            let _ = parsed.set_scheme("https");
        }
        // Kuwo's TLS certificate covers `*.kuwo.cn` (single-level wildcard),
        // not `imgN.kwcdn.kuwo.cn`; rewriting to `img4.kuwo.cn` serves the
        // identical path over valid HTTPS.
        if let Some(host) = parsed.host_str() {
            if host.to_ascii_lowercase().ends_with(".kwcdn.kuwo.cn") {
                let _ = parsed.set_host(Some("img4.kuwo.cn"));
            }
        }
        return parsed.to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        trimmed.to_string()
    }
}

pub async fn fetch_pic(client: &Client, songmid: &str) -> Result<Option<String>, String> {
    let url = format!(
        "http://artistpicserver.kuwo.cn/pic.web?corp=kuwo&type=rid_pic&pictype=500&size=500&rid={songmid}"
    );
    let body = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let trimmed = body.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Ok(Some(upgrade_kuwo_pic_url(trimmed)))
    } else {
        Ok(None)
    }
}

pub async fn fetch_lyric(client: &Client, track: &Track) -> Result<LyricBundle, String> {
    // Try Kuwo HTML5 songinfoandlrc JSON endpoint first (clean UTF-8 timestamps), then fallback to encrypted mobi.s
    let url_json = format!(
        "http://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId={}",
        track.songmid
    );
    if let Ok(resp) = client.get(&url_json).send().await {
        if let Ok(val) = resp.json::<Value>().await {
            if let Some(list) = val
                .pointer("/data/lrclist")
                .and_then(|v| v.as_array())
                .filter(|a| !a.is_empty())
            {
                let mut lines = Vec::with_capacity(list.len());
                for entry in list {
                    let t: f64 = entry
                        .get("time")
                        .and_then(|v| {
                            v.as_str()
                                .and_then(|s| s.parse().ok())
                                .or_else(|| v.as_f64())
                        })
                        .unwrap_or(0.0);
                    let txt = decode_html_entities(
                        entry
                            .get("lineLyric")
                            .and_then(|v| v.as_str())
                            .unwrap_or(""),
                    );
                    let mins = (t / 60.0).floor() as u64;
                    let secs = t % 60.0;
                    lines.push(format!("[{mins:02}:{secs:05.2}]{txt}"));
                }
                return Ok(LyricBundle {
                    lyric: lines.join("\n"),
                    ..Default::default()
                });
            }
        }
    }

    // Fallback: mobi.s compressed + yeelion XOR lyric
    let url = format!(
        "http://mlyric.kuwo.cn/mobi.s?f=web&type=lyric&lrcx=1&rid={}&encode=utf8",
        track.songmid
    );
    let raw = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    let needle = b"\r\n\r\n";
    let Some(pos) = raw.windows(4).position(|w| w == needle) else {
        return Ok(LyricBundle::default());
    };
    let mut decoder = ZlibDecoder::new(&raw[pos + 4..]);
    let mut inflated = Vec::new();
    decoder
        .read_to_end(&mut inflated)
        .map_err(|e| e.to_string())?;
    let b64_str = String::from_utf8_lossy(&inflated);
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(b64_str.trim())
        .unwrap_or(inflated);
    let key = b"yeelion";
    let xored: Vec<u8> = decoded
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ key[i % key.len()])
        .collect();
    let lyric_raw = String::from_utf8_lossy(&xored).to_string();
    let cleaned = match lyric_tag_regex() {
        Some(re) => re.replace_all(&lyric_raw, "").to_string(),
        None => lyric_raw,
    };
    Ok(LyricBundle {
        lyric: cleaned,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_kuwo_pic_urls_to_valid_https() {
        assert_eq!(
            upgrade_kuwo_pic_url(
                "http://img1.kwcdn.kuwo.cn/star/albumcover/500/28/42/1776247091.jpg"
            ),
            "https://img4.kuwo.cn/star/albumcover/500/28/42/1776247091.jpg"
        );
        assert_eq!(
            upgrade_kuwo_pic_url("http://img4.kuwo.cn/pic_music/500/s4s22/66/2071426002.jpg"),
            "https://img4.kuwo.cn/pic_music/500/s4s22/66/2071426002.jpg"
        );
        assert_eq!(
            upgrade_kuwo_pic_url("https://img4.kuwo.cn/star/albumcover/120/test.jpg"),
            "https://img4.kuwo.cn/star/albumcover/120/test.jpg"
        );
    }
}
