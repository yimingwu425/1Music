pub mod discover;
pub mod kg;
pub mod kw;
pub mod matcher;
pub mod mg;
pub mod tx;
pub mod wy;

use crate::models::{LyricBundle, Platform, Track};
use futures_util::future::join_all;
use reqwest::Client;
use std::collections::HashSet;
use std::time::Duration;

pub fn decode_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .trim()
        .to_string()
}

pub async fn search_platform(
    client: &Client,
    platform: Platform,
    query: &str,
    page: u32,
    limit: u32,
) -> Vec<Track> {
    let fut = async {
        match platform {
            Platform::Kw => kw::search(client, query, page, limit).await,
            Platform::Kg => kg::search(client, query, page, limit).await,
            Platform::Tx => tx::search(client, query, page, limit).await,
            Platform::Wy => wy::search(client, query, page, limit).await,
            Platform::Mg => mg::search(client, query, page, limit).await,
            Platform::Ytm | Platform::Local | Platform::Plugin => Ok(Vec::new()),
        }
    };
    match tokio::time::timeout(Duration::from_millis(3_500), fut).await {
        Ok(Ok(list)) => list,
        Ok(Err(err)) => {
            tracing::warn!(platform = platform.as_str(), "search failed: {err}");
            Vec::new()
        }
        Err(_) => {
            tracing::warn!(platform = platform.as_str(), "search timed out");
            Vec::new()
        }
    }
}

pub async fn aggregate_search(
    client: &Client,
    query: &str,
    platform_filter: Option<Platform>,
    page: u32,
    limit: u32,
) -> Vec<Track> {
    if let Some(p) = platform_filter {
        return search_platform(client, p, query, page, limit).await;
    }

    let per_platform_limit = limit.clamp(10, 25);
    let futs = Platform::ALL
        .iter()
        .map(|&p| search_platform(client, p, query, page, per_platform_limit));
    let buckets = join_all(futs).await;

    // Round-robin interleave so every platform surfaces near the top, deduplicating exact IDs
    let mut merged = Vec::new();
    let mut seen_ids = HashSet::new();
    let max_len = buckets.iter().map(|b| b.len()).max().unwrap_or(0);
    for idx in 0..max_len {
        for bucket in &buckets {
            if let Some(track) = bucket.get(idx) {
                if seen_ids.insert(track.id.clone()) {
                    merged.push(track.clone());
                }
            }
        }
    }
    merged
}

pub async fn fetch_lyric(client: &Client, track: &Track) -> LyricBundle {
    let fut = async {
        match track.source {
            Platform::Kw => kw::fetch_lyric(client, track).await,
            Platform::Kg => kg::fetch_lyric(client, track).await,
            Platform::Tx => tx::fetch_lyric(client, track).await,
            Platform::Wy => wy::fetch_lyric(client, track).await,
            Platform::Mg => mg::fetch_lyric(client, track).await,
            Platform::Ytm | Platform::Local | Platform::Plugin => Ok(LyricBundle::default()),
        }
    };
    match tokio::time::timeout(Duration::from_secs(6), fut).await {
        Ok(Ok(bundle)) if !bundle.lyric.trim().is_empty() => bundle,
        _ => LyricBundle::default(),
    }
}

pub async fn fetch_pic(client: &Client, track: &Track) -> Option<String> {
    if let Some(url) = &track.pic_url {
        if url.starts_with("http://") || url.starts_with("https://") {
            return Some(url.clone());
        }
    }
    if track.source == Platform::Kw {
        return kw::fetch_pic(client, &track.songmid).await.ok().flatten();
    }
    None
}
