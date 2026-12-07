use crate::models::{now_millis, RepoSyncSummary, SourceScriptRecord};
use crate::storage::Storage;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use regex::Regex;
use reqwest::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{Cursor, Read};
use std::time::Duration;
use zip::ZipArchive;

pub const MAX_ZIP_ENTRIES: usize = 50;
pub const MAX_SCRIPT_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROOT_JS_PER_REPO: usize = 16;

const PATH_SEGMENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

#[derive(Debug, Clone)]
pub struct SourceRepoSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    pub branch: &'static str,
    pub strategy: RepoStrategy,
}

#[derive(Debug, Clone, Copy)]
pub enum RepoStrategy {
    LatestPerFolder,
    ZipArchive(&'static str),
    RootJsFallback,
}

pub const SOURCE_REPOS: [SourceRepoSpec; 3] = [
    SourceRepoSpec {
        id: "pdone",
        name: "pdone/lx-music-source",
        owner: "pdone",
        repo: "lx-music-source",
        branch: "main",
        strategy: RepoStrategy::LatestPerFolder,
    },
    SourceRepoSpec {
        id: "guoyue",
        name: "guoyue2010/lxmusic-",
        owner: "guoyue2010",
        repo: "lxmusic-",
        branch: "main",
        strategy: RepoStrategy::ZipArchive("yinyuan.zip"),
    },
    SourceRepoSpec {
        id: "wzh",
        name: "wzh15802/lxmusic",
        owner: "wzh15802",
        repo: "lxmusic",
        branch: "main",
        strategy: RepoStrategy::RootJsFallback,
    },
];

#[derive(Debug, Deserialize)]
struct JsDelivrFlat {
    #[serde(default)]
    files: Vec<JsDelivrFile>,
}

#[derive(Debug, Deserialize)]
struct JsDelivrFile {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GitHubTreeResp {
    #[serde(default)]
    tree: Vec<GitHubTreeEntry>,
}

#[derive(Debug, Deserialize)]
struct GitHubTreeEntry {
    path: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Clone)]
pub struct ScriptMeta {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
}

pub fn parse_script_header(script: &str, fallback_name: &str) -> ScriptMeta {
    let header = script.chars().take(4096).collect::<String>();
    let extract = |tag: &str| -> Option<String> {
        let pattern = format!(r"(?m)^\s*\*?\s*@{tag}\s+(.+?)\s*$");
        let re = Regex::new(&pattern).ok()?;
        let cap = re.captures(&header)?;
        let val = cap.get(1)?.as_str().trim().to_string();
        if val.is_empty() {
            None
        } else {
            Some(val)
        }
    };

    ScriptMeta {
        name: extract("name").unwrap_or_else(|| fallback_name.to_string()),
        version: extract("version").unwrap_or_else(|| "1.0.0".to_string()),
        author: extract("author").unwrap_or_else(|| "Community".to_string()),
        description: extract("description").unwrap_or_default(),
    }
}

fn is_demo_template_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    matches!(trimmed, "示例音源" | "示例" | "模板音源" | "测试音源模板")
        || matches!(
            lower.as_str(),
            "example" | "example source" | "demo source" | "template" | "template source"
        )
}

pub fn is_valid_lx_script(script: &str) -> bool {
    if script.len() < 40 || script.len() > MAX_SCRIPT_BYTES {
        return false;
    }
    let has_lx = script.contains("globalThis.lx") || script.contains("lx.");
    let has_handler =
        script.contains("EVENT_NAMES") || script.contains(".on(") || script.contains("on(");
    if !(has_lx && has_handler) {
        return false;
    }
    let meta = parse_script_header(script, "");
    !is_demo_template_name(&meta.name)
}

pub fn sha256_hex(content: &str) -> String {
    hex::encode(Sha256::digest(content.as_bytes()))
}

/// Computes a line-ending and trailing-whitespace normalized SHA-256 hash so
/// identical copies mirrored across GitHub repositories deduplicate cleanly.
pub fn normalized_script_hash(script: &str) -> String {
    let normalized = script.replace("\r\n", "\n");
    sha256_hex(normalized.trim())
}

fn encode_repo_path(path: &str) -> String {
    path.trim_start_matches('/')
        .split('/')
        .filter(|seg| !seg.is_empty())
        .map(|seg| utf8_percent_encode(seg, PATH_SEGMENT_ENCODE_SET).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn raw_mirror_urls(owner: &str, repo: &str, branch: &str, path: &str) -> Vec<String> {
    let clean = encode_repo_path(path);
    vec![
        format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{clean}"),
        format!("https://gh-proxy.org/https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{clean}"),
        format!("https://fastly.jsdelivr.net/gh/{owner}/{repo}@{branch}/{clean}"),
    ]
}

async fn fetch_bytes_with_mirrors(client: &Client, urls: &[String]) -> Result<Vec<u8>, String> {
    let mut last_err = String::from("no mirrors");
    for url in urls {
        match client
            .get(url)
            .timeout(Duration::from_secs(12))
            .header("User-Agent", "1Music/2.0")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                Ok(bytes) if !bytes.is_empty() => return Ok(bytes.to_vec()),
                Ok(_) => last_err = format!("empty body from {url}"),
                Err(e) => last_err = format!("read error from {url}: {e}"),
            },
            Ok(resp) => last_err = format!("HTTP {} from {url}", resp.status()),
            Err(e) => last_err = format!("network error from {url}: {e}"),
        }
    }
    Err(last_err)
}

async fn list_repo_files(client: &Client, spec: &SourceRepoSpec) -> Result<Vec<String>, String> {
    // Try GitHub Git Tree API first for up-to-date branch contents; fall back to jsDelivr
    // flat index if GitHub is rate-limited or unreachable.
    let gh_url = format!(
        "https://api.github.com/repos/{}/{}/git/trees/{}?recursive=1",
        spec.owner, spec.repo, spec.branch
    );
    if let Ok(resp) = client
        .get(&gh_url)
        .timeout(Duration::from_secs(6))
        .header("User-Agent", "1Music/2.0")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(tree) = resp.json::<GitHubTreeResp>().await {
                let paths: Vec<String> = tree
                    .tree
                    .into_iter()
                    .filter(|e| e.kind == "blob")
                    .map(|e| e.path)
                    .filter(|p| !p.is_empty())
                    .collect();
                if !paths.is_empty() {
                    return Ok(paths);
                }
            }
        }
    }

    // Fallback to jsDelivr flat index (no GitHub API rate-limit)
    let jsdelivr_url = format!(
        "https://data.jsdelivr.com/v1/package/gh/{}/{}@{}/flat",
        spec.owner, spec.repo, spec.branch
    );
    let resp = client
        .get(&jsdelivr_url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", "1Music/2.0")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("jsDelivr index HTTP {}", resp.status()));
    }
    let parsed: JsDelivrFlat = resp.json().await.map_err(|e| e.to_string())?;
    Ok(parsed
        .files
        .into_iter()
        .map(|f| f.name.trim_start_matches('/').to_string())
        .filter(|p| !p.is_empty())
        .collect())
}

pub fn extract_scripts_from_zip(
    zip_bytes: &[u8],
    archive_name: &str,
) -> Result<Vec<(String, String)>, String> {
    let cursor = Cursor::new(zip_bytes);
    let mut archive = ZipArchive::new(cursor).map_err(|e| format!("invalid zip: {e}"))?;
    let mut out = Vec::new();
    let count = archive.len().min(MAX_ZIP_ENTRIES);

    for i in 0..count {
        let Ok(entry) = archive.by_index(i) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if name.contains("..") || !name.to_ascii_lowercase().ends_with(".js") {
            continue;
        }
        if entry.size() as usize > MAX_SCRIPT_BYTES {
            continue;
        }
        let mut buf = Vec::with_capacity((entry.size() as usize).min(MAX_SCRIPT_BYTES));
        if entry
            .take(MAX_SCRIPT_BYTES as u64 + 1)
            .read_to_end(&mut buf)
            .is_err()
        {
            continue;
        }
        if buf.len() > MAX_SCRIPT_BYTES {
            continue;
        }
        if let Ok(text) = String::from_utf8(buf) {
            if is_valid_lx_script(&text) {
                out.push((format!("{archive_name}::{name}"), text));
            }
        }
    }
    Ok(out)
}

pub async fn sync_single_repo(
    client: &Client,
    storage: &Storage,
    spec: &SourceRepoSpec,
) -> RepoSyncSummary {
    let mut summary = RepoSyncSummary {
        repo_id: spec.id.to_string(),
        repo_name: spec.name.to_string(),
        status: "ok".to_string(),
        fetched: 0,
        added: 0,
        updated: 0,
        message: None,
    };

    let mut fetched_scripts: Vec<(String, String)> = Vec::new();

    match spec.strategy {
        RepoStrategy::LatestPerFolder => {
            let files = match list_repo_files(client, spec).await {
                Ok(f) => f,
                Err(e) => {
                    summary.status = "error".into();
                    summary.message = Some(e);
                    return summary;
                }
            };
            // Group JS files by top-level subfolder (skipping archive/) and pick latest.js
            // (falling back to last sorted versioned .js).
            let mut by_folder: std::collections::BTreeMap<String, Vec<String>> =
                std::collections::BTreeMap::new();
            for path in files {
                if !path.to_ascii_lowercase().ends_with(".js") {
                    continue;
                }
                if let Some((folder, _)) = path.split_once('/') {
                    if folder.eq_ignore_ascii_case("archive") {
                        continue;
                    }
                    by_folder.entry(folder.to_string()).or_default().push(path);
                }
            }

            for (_folder, mut candidates) in by_folder {
                candidates.sort();
                // Try latest.js first, then highest versioned .js in reverse order
                let mut ordered = Vec::new();
                if let Some(pos) = candidates.iter().position(|p| p.ends_with("/latest.js")) {
                    ordered.push(candidates.remove(pos));
                }
                candidates.reverse();
                ordered.extend(candidates);

                for path in ordered {
                    let urls = raw_mirror_urls(spec.owner, spec.repo, spec.branch, &path);
                    if let Ok(bytes) = fetch_bytes_with_mirrors(client, &urls).await {
                        if let Ok(text) = String::from_utf8(bytes) {
                            if is_valid_lx_script(&text) {
                                fetched_scripts.push((path, text));
                                break;
                            }
                        }
                    }
                }
            }
        }
        RepoStrategy::ZipArchive(zip_name) => {
            let urls = raw_mirror_urls(spec.owner, spec.repo, spec.branch, zip_name);
            match fetch_bytes_with_mirrors(client, &urls).await {
                Ok(bytes) => match extract_scripts_from_zip(&bytes, zip_name) {
                    Ok(scripts) => fetched_scripts.extend(scripts),
                    Err(e) => {
                        summary.status = "error".into();
                        summary.message = Some(e);
                        return summary;
                    }
                },
                Err(e) => {
                    summary.status = "error".into();
                    summary.message = Some(e);
                    return summary;
                }
            }
        }
        RepoStrategy::RootJsFallback => {
            let files = match list_repo_files(client, spec).await {
                Ok(f) => f,
                Err(e) => {
                    summary.status = "error".into();
                    summary.message = Some(e);
                    return summary;
                }
            };
            let mut targets: Vec<String> = files
                .iter()
                .filter(|p| !p.contains('/') && p.to_ascii_lowercase().ends_with(".js"))
                .take(MAX_ROOT_JS_PER_REPO)
                .cloned()
                .collect();
            if targets.is_empty() {
                targets = files
                    .into_iter()
                    .filter(|p| p.to_ascii_lowercase().ends_with(".js"))
                    .take(MAX_ROOT_JS_PER_REPO)
                    .collect();
            }

            for path in targets {
                let urls = raw_mirror_urls(spec.owner, spec.repo, spec.branch, &path);
                if let Ok(bytes) = fetch_bytes_with_mirrors(client, &urls).await {
                    if let Ok(text) = String::from_utf8(bytes) {
                        if is_valid_lx_script(&text) {
                            fetched_scripts.push((path, text));
                        }
                    }
                }
            }
        }
    }

    summary.fetched = fetched_scripts.len();
    if fetched_scripts.is_empty() {
        summary.status = "empty".into();
        summary.message = Some("No valid LX source scripts found".into());
        return summary;
    }

    let mut live_paths = HashSet::new();
    let now = now_millis();

    for (sync_path, script) in fetched_scripts {
        let fallback_name = sync_path
            .rsplit(['/', ':'])
            .next()
            .unwrap_or(&sync_path)
            .trim_end_matches(".js");
        let meta = parse_script_header(&script, fallback_name);
        if is_demo_template_name(&meta.name) {
            continue;
        }
        live_paths.insert(sync_path.clone());
        let content_hash = normalized_script_hash(&script);
        let id = format!("{}_{}", spec.id, &content_hash[..12]);
        let record = SourceScriptRecord {
            id,
            name: meta.name,
            version: meta.version,
            author: meta.author,
            description: meta.description,
            sync_repo: spec.name.to_string(),
            sync_path,
            content_hash,
            script,
            updated_at: now,
            declared_platforms: Vec::new(),
            init_error: None,
            enabled: true,
            origin: "synced".into(),
        };
        if let Ok(outcome) = storage.upsert_source_script(&record) {
            match outcome {
                "added" => summary.added += 1,
                "updated" => summary.updated += 1,
                _ => {}
            }
        }
    }

    let _ = storage.prune_stale_sources(spec.name, &live_paths);
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parses_header_and_validates_script() {
        let sample = r#"
/**
 * @name Demo Sixyin Source
 * @description Fast lossless source
 * @version 1.2.3
 * @author TestAuthor
 */
const { EVENT_NAMES, on, send } = globalThis.lx;
on(EVENT_NAMES.request, async () => "https://example.com/a.flac");
send(EVENT_NAMES.inited, { status: true, sources: { kw: { actions: ['musicUrl'], qualitys: ['flac'] } } });
"#;
        assert!(is_valid_lx_script(sample));
        let meta = parse_script_header(sample, "fallback");
        assert_eq!(meta.name, "Demo Sixyin Source");
        assert_eq!(meta.version, "1.2.3");
        assert_eq!(meta.author, "TestAuthor");
        assert_eq!(meta.description, "Fast lossless source");
    }

    #[test]
    fn rejects_demo_template_scripts_and_encodes_mirror_segments() {
        let demo = r#"
/*!
 * @name 示例音源
 * @description Nya~
 * @version 0.0.1
 */
const { EVENT_NAMES, on, send } = globalThis.lx;
on(EVENT_NAMES.request, async () => "http://127.0.0.1/test.mp3");
send(EVENT_NAMES.inited, { status: true, sources: {} });
"#;
        assert!(!is_valid_lx_script(demo));

        let urls = raw_mirror_urls("wzh15802", "lxmusic", "main", "/[独家音源] v4.0.js");
        assert_eq!(urls.len(), 3);
        assert_eq!(
            urls[0],
            "https://raw.githubusercontent.com/wzh15802/lxmusic/main/%5B%E7%8B%AC%E5%AE%B6%E9%9F%B3%E6%BA%90%5D%20v4.0.js"
        );
        assert!(urls[2].ends_with("/%5B%E7%8B%AC%E5%AE%B6%E9%9F%B3%E6%BA%90%5D%20v4.0.js"));

        let nested = raw_mirror_urls("pdone", "lx-music-source", "main", "flower/latest.js");
        assert!(nested[0].ends_with("/flower/latest.js"));

        assert_eq!(
            normalized_script_hash("const a = 1;\r\n"),
            normalized_script_hash("const a = 1;\n")
        );
    }

    #[test]
    fn extracts_valid_scripts_from_zip_and_rejects_traversal() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("ok.js", opts).unwrap();
            zip.write_all(
                b"const { EVENT_NAMES, on } = globalThis.lx; on(EVENT_NAMES.request, () => {});",
            )
            .unwrap();
            zip.start_file("../evil.js", opts).unwrap();
            zip.write_all(
                b"const { EVENT_NAMES, on } = globalThis.lx; on(EVENT_NAMES.request, () => {});",
            )
            .unwrap();
            zip.start_file("readme.txt", opts).unwrap();
            zip.write_all(b"not a script").unwrap();
            zip.finish().unwrap();
        }
        let extracted = extract_scripts_from_zip(buf.get_ref(), "yinyuan.zip").unwrap();
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].0, "yinyuan.zip::ok.js");
    }
}
