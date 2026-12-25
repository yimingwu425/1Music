use crate::models::{LyricBundle, Track};
use lofty::config::WriteOptions;
use lofty::file::TaggedFileExt;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag, TagExt};
use reqwest::Client;
use std::path::Path;
use std::time::Duration;

pub fn sanitize_filename(input: &str) -> String {
    let mut cleaned: String = input
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    while cleaned.contains("..") {
        cleaned = cleaned.replace("..", "__");
    }
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

pub fn build_track_filename(track: &Track, ext: &str) -> String {
    let artist = sanitize_filename(&track.singer);
    let title = sanitize_filename(&track.name);
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    if artist.is_empty() || artist == "Untitled" {
        format!("{title}.{clean_ext}")
    } else {
        format!("{artist} - {title}.{clean_ext}")
    }
}

pub fn detect_cover_mime(bytes: &[u8]) -> Option<MimeType> {
    if bytes.len() < 16 || bytes.len() > 10 * 1024 * 1024 {
        return None;
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(MimeType::Jpeg)
    } else if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        Some(MimeType::Png)
    } else {
        None
    }
}

pub async fn fetch_cover_bytes(
    client: &Client,
    pic_url: Option<&str>,
) -> Option<(Vec<u8>, MimeType)> {
    let url = pic_url.filter(|s| s.starts_with("http://") || s.starts_with("https://"))?;
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(8))
        .header("User-Agent", "Mozilla/5.0")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?.to_vec();
    let mime = detect_cover_mime(&bytes)?;
    Some((bytes, mime))
}

pub fn embed_metadata(
    file_path: &Path,
    track: &Track,
    lyric: Option<&LyricBundle>,
    cover: Option<(Vec<u8>, MimeType)>,
) -> Result<(), String> {
    let mut tagged_file = Probe::open(file_path)
        .map_err(|e| format!("open audio file: {e}"))?
        .guess_file_type()
        .map_err(|e| format!("guess audio type: {e}"))?
        .read()
        .map_err(|e| format!("read audio tags: {e}"))?;

    let tag_type = tagged_file.primary_tag_type();
    if tagged_file.tag(tag_type).is_none() {
        tagged_file.insert_tag(Tag::new(tag_type));
    }

    let Some(tag) = tagged_file.tag_mut(tag_type) else {
        return Err("could not obtain primary tag".into());
    };

    tag.set_title(track.name.clone());
    if !track.singer.is_empty() {
        tag.set_artist(track.singer.clone());
    }
    if !track.album_name.is_empty() {
        tag.set_album(track.album_name.clone());
    }

    if let Some(lrc) = lyric {
        let lyric_text = lrc.lyric.trim();
        if !lyric_text.is_empty() {
            tag.insert_text(ItemKey::Lyrics, lyric_text.to_string());
        }
    }

    if let Some((img_bytes, mime)) = cover {
        let pic = Picture::new_unchecked(PictureType::CoverFront, Some(mime), None, img_bytes);
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(pic);
    }

    tag.save_to_path(file_path, WriteOptions::default())
        .map_err(|e| format!("save tags ({tag_type:?}): {e}"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Platform;

    #[test]
    fn sanitizes_path_traversal_and_special_chars() {
        assert_eq!(
            sanitize_filename("../../evil/song:name?*"),
            "______evil_song_name__"
        );
        assert!(!sanitize_filename("..").contains(".."));
    }

    #[test]
    fn embeds_title_artist_album_lyrics_and_cover_into_mp3() {
        let dir = tempfile::tempdir().unwrap();
        let mp3_path = dir.path().join("test.mp3");
        // Minimal valid MPEG1 Layer3 silent frame (417 bytes at 128kbps 44.1kHz)
        let mut frame = vec![0u8; 417];
        frame[0] = 0xFF;
        frame[1] = 0xFB;
        frame[2] = 0x90;
        frame[3] = 0x00;
        let mut raw = Vec::new();
        raw.extend_from_slice(&frame);
        raw.extend_from_slice(&frame);
        std::fs::write(&mp3_path, raw).unwrap();

        let track = Track {
            id: "kw_1".into(),
            source: Platform::Kw,
            songmid: "1".into(),
            name: "晴天".into(),
            singer: "周杰伦".into(),
            album_name: "叶惠美".into(),
            album_id: String::new(),
            interval: "04:29".into(),
            duration_secs: 269.0,
            pic_url: None,
            qualities: Vec::new(),
            hash: None,
            copyright_id: None,
            str_media_mid: None,
            song_id: None,
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        };
        let lrc = LyricBundle {
            lyric: "[00:01.00]故事的小黄花".into(),
            ..Default::default()
        };
        let fake_png = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        embed_metadata(
            &mp3_path,
            &track,
            Some(&lrc),
            Some((fake_png, MimeType::Png)),
        )
        .unwrap();

        let reread = Probe::open(&mp3_path).unwrap().read().unwrap();
        let tag = reread.primary_tag().unwrap();
        assert_eq!(tag.title().as_deref(), Some("晴天"));
        assert_eq!(tag.artist().as_deref(), Some("周杰伦"));
        assert_eq!(tag.album().as_deref(), Some("叶惠美"));
        assert_eq!(
            tag.get_string(&ItemKey::Lyrics),
            Some("[00:01.00]故事的小黄花")
        );
        assert_eq!(tag.pictures().len(), 1);
    }

    #[test]
    fn detects_jpeg_and_png_and_rejects_webp_gif_html() {
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
        jpeg.resize(32, 0);
        assert_eq!(detect_cover_mime(&jpeg), Some(MimeType::Jpeg));

        let mut png = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        png.resize(32, 0);
        assert_eq!(detect_cover_mime(&png), Some(MimeType::Png));

        let webp = b"RIFF\x24\x00\x00\x00WEBPVP8 \x18\x00\x00\x00";
        assert_eq!(detect_cover_mime(webp), None);

        let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff";
        assert_eq!(detect_cover_mime(gif), None);

        let html = b"<!DOCTYPE html><html><body>404</body></html>";
        assert_eq!(detect_cover_mime(html), None);
    }
}
