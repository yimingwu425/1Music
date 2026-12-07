use crate::models::{
    format_play_time, format_size, LyricBundle, Platform, Quality, QualityInfo, Track,
};
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyInit};
use aes::Aes128;
use ecb::{Decryptor, Encryptor};
use md5::{Digest, Md5};
use reqwest::Client;
use serde_json::{json, Value};

const EAPI_KEY: &[u8; 16] = b"e82ckenh8dichen8";

pub fn eapi_encrypt(url: &str, data: &Value) -> Result<String, String> {
    let text = serde_json::to_string(data).map_err(|e| e.to_string())?;
    let message = format!("nobody{url}use{text}md5forencrypt");
    let digest = hex::encode(Md5::digest(message.as_bytes()));
    let plain = format!("{url}-36cd479b6b5-{text}-36cd479b6b5-{digest}");

    let encryptor = Encryptor::<Aes128>::new_from_slice(EAPI_KEY).map_err(|e| e.to_string())?;
    let encrypted = encryptor.encrypt_padded_vec_mut::<Pkcs7>(plain.as_bytes());
    Ok(hex::encode_upper(encrypted))
}

pub fn eapi_decrypt(raw: &[u8]) -> Result<Vec<u8>, String> {
    let ciphertext = if !raw.is_empty()
        && raw.len().is_multiple_of(2)
        && raw.iter().all(|b| b.is_ascii_hexdigit())
    {
        hex::decode(raw).map_err(|e| e.to_string())?
    } else {
        raw.to_vec()
    };
    let decryptor = Decryptor::<Aes128>::new_from_slice(EAPI_KEY).map_err(|e| e.to_string())?;
    decryptor
        .decrypt_padded_vec_mut::<Pkcs7>(&ciphertext)
        .map_err(|_| "EAPI response decrypt failed".to_string())
}

pub fn parse_eapi_json(bytes: &[u8]) -> Result<Value, String> {
    if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
        return Ok(val);
    }
    let decrypted = eapi_decrypt(bytes)?;
    serde_json::from_slice::<Value>(&decrypted)
        .map_err(|e| format!("NetEase JSON parse error: {e}"))
}

pub async fn search(
    client: &Client,
    query: &str,
    page: u32,
    limit: u32,
) -> Result<Vec<Track>, String> {
    let page_size = limit.clamp(1, 50);
    let offset = page.saturating_sub(1) * page_size;
    let payload = json!({
        "s": query,
        "type": 1,
        "limit": page_size,
        "offset": offset,
        "total": true,
        "e_r": false,
    });
    let params = eapi_encrypt("/api/cloudsearch/pc", &payload)?;

    let resp = client
        .post("https://interface.music.163.com/eapi/cloudsearch/pc")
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
    let songs = val
        .pointer("/result/songs")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut tracks = Vec::with_capacity(songs.len());
    for item in songs {
        let Some(id_num) = item.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let songmid = id_num.to_string();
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
            .unwrap_or_default()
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
        if let Some(l) = item
            .get("l")
            .or_else(|| item.get("m"))
            .filter(|v| v.is_object())
        {
            let size = l.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            qualities.push(QualityInfo {
                quality: Quality::Mp3128k,
                size: (size > 0).then(|| format_size(size)),
                hash: None,
            });
        }
        if qualities.is_empty() {
            qualities.push(QualityInfo {
                quality: Quality::Mp3128k,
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

    Ok(tracks)
}

pub async fn fetch_lyric(client: &Client, track: &Track) -> Result<LyricBundle, String> {
    let id_val: Value = track
        .songmid
        .parse::<i64>()
        .map(Value::from)
        .unwrap_or_else(|_| Value::String(track.songmid.clone()));
    let payload = json!({
        "id": id_val,
        "cp": false,
        "tv": 0,
        "lv": 0,
        "rv": 0,
        "kv": 0,
        "yv": 0,
        "ytv": 0,
        "yrv": 0,
        "e_r": false
    });
    let params = eapi_encrypt("/api/song/lyric/v1", &payload)?;
    let resp = client
        .post("https://interface3.music.163.com/eapi/song/lyric/v1")
        .header("User-Agent", "Mozilla/5.0")
        .header("Referer", "https://music.163.com/")
        .form(&[("params", params)])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
    let val = parse_eapi_json(&bytes)?;

    let lyric = val
        .pointer("/lrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let tlyric = val
        .pointer("/tlyric/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let rlyric = val
        .pointer("/romalrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    Ok(LyricBundle {
        lyric,
        tlyric,
        rlyric,
        lxlyric: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eapi_encrypt_outputs_uppercase_hex() {
        let enc = eapi_encrypt("/api/song/lyric/v1", &json!({"id": 186016})).unwrap();
        assert!(!enc.is_empty());
        assert_eq!(enc.len() % 32, 0);
        assert!(enc
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));

        let dec_hex = eapi_decrypt(enc.as_bytes()).unwrap();
        let dec_hex_str = String::from_utf8(dec_hex).unwrap();
        assert!(dec_hex_str.starts_with("/api/song/lyric/v1-36cd479b6b5-"));

        let raw = hex::decode(&enc).unwrap();
        let dec_raw = eapi_decrypt(&raw).unwrap();
        assert_eq!(String::from_utf8(dec_raw).unwrap(), dec_hex_str);
    }

    #[test]
    fn parse_eapi_json_accepts_plaintext_and_encrypted_bodies() {
        let body = br#"{"code":200,"result":{"songs":[]}}"#;
        let plain = parse_eapi_json(body).unwrap();
        assert_eq!(plain.get("code").and_then(|v| v.as_i64()), Some(200));

        let encryptor = Encryptor::<Aes128>::new_from_slice(EAPI_KEY).unwrap();
        let ciphertext = encryptor.encrypt_padded_vec_mut::<Pkcs7>(body);
        let from_raw = parse_eapi_json(&ciphertext).unwrap();
        assert_eq!(from_raw.get("code").and_then(|v| v.as_i64()), Some(200));

        let hex_cipher = hex::encode_upper(&ciphertext);
        let from_hex = parse_eapi_json(hex_cipher.as_bytes()).unwrap();
        assert_eq!(from_hex.get("code").and_then(|v| v.as_i64()), Some(200));
    }
}
