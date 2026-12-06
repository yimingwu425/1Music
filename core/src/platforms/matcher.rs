use crate::models::{Platform, Track};
use crate::platforms::search_platform;
use futures_util::future::join_all;
use reqwest::Client;

fn normalize_text(input: &str) -> String {
    let lower = input.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for ch in lower.chars() {
        if ch.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&ch) {
            out.push(ch);
        }
    }
    out
}

fn strip_parenthetical(input: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in input.chars() {
        match ch {
            '(' | '（' | '[' | '【' => depth += 1,
            ')' | '）' | ']' | '】' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn artist_tokens(singer: &str) -> Vec<String> {
    singer
        .split(['、', ',', '/', '&', '，'])
        .map(normalize_text)
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn score_candidate(target: &Track, candidate: &Track) -> f32 {
    let t_name = normalize_text(&strip_parenthetical(&target.name));
    let c_name = normalize_text(&strip_parenthetical(&candidate.name));
    if t_name.is_empty() || c_name.is_empty() {
        return 0.0;
    }

    let name_score = if t_name == c_name {
        50.0
    } else if c_name.contains(&t_name) || t_name.contains(&c_name) {
        30.0
    } else {
        return 0.0;
    };

    let t_artists = artist_tokens(&target.singer);
    let c_artists = artist_tokens(&candidate.singer);
    let artist_match = t_artists.iter().any(|ta| {
        c_artists
            .iter()
            .any(|ca| ca == ta || ca.contains(ta) || ta.contains(ca))
    });
    if !artist_match && !t_artists.is_empty() && !c_artists.is_empty() {
        return 0.0;
    }

    let duration_score = if target.duration_secs > 10.0 && candidate.duration_secs > 10.0 {
        let diff = (target.duration_secs - candidate.duration_secs).abs();
        if diff <= 3.0 {
            30.0
        } else if diff <= 6.0 {
            18.0
        } else if diff <= 12.0 {
            5.0
        } else {
            return 0.0;
        }
    } else {
        10.0
    };

    name_score + duration_score + if artist_match { 20.0 } else { 0.0 }
}

pub async fn find_cross_platform_matches(
    client: &Client,
    target: &Track,
    target_platforms: &[Platform],
) -> Vec<Track> {
    let query = format!("{} {}", strip_parenthetical(&target.name), target.singer)
        .trim()
        .to_string();
    let futs = target_platforms
        .iter()
        .filter(|&&p| p != target.source)
        .map(|&p| search_platform(client, p, &query, 1, 10));
    let lists = join_all(futs).await;

    let mut matched = Vec::new();
    for list in lists {
        let best = list
            .into_iter()
            .map(|c| {
                let s = score_candidate(target, &c);
                (s, c)
            })
            .filter(|(s, _)| *s >= 65.0)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, track)) = best {
            matched.push(track);
        }
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(source: Platform, name: &str, singer: &str, dur: f64) -> Track {
        Track {
            id: format!("{}_1", source.as_str()),
            source,
            songmid: "1".into(),
            name: name.into(),
            singer: singer.into(),
            album_name: String::new(),
            album_id: String::new(),
            interval: "04:29".into(),
            duration_secs: dur,
            pic_url: None,
            qualities: vec![],
            hash: None,
            copyright_id: None,
            str_media_mid: None,
            song_id: None,
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        }
    }

    #[test]
    fn matches_equivalent_track_across_platforms() {
        let a = mk(Platform::Tx, "晴天", "周杰伦", 269.0);
        let b = mk(Platform::Kw, "晴天 (Live版)", "周杰伦", 270.0);
        let c = mk(Platform::Kw, "七里香", "周杰伦", 299.0);
        assert!(score_candidate(&a, &b) >= 80.0);
        assert_eq!(score_candidate(&a, &c), 0.0);
    }
}
