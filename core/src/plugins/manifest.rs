use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{Cursor, Read};
use zip::ZipArchive;

pub const MAX_PLUGIN_ARCHIVE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PLUGIN_SCRIPT_BYTES: usize = 128 * 1024;
pub const MAX_ARCHIVE_ENTRIES: usize = 64;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAuthManifest {
    #[serde(rename = "type")]
    pub auth_type: String, // "apiToken" | "oauth2Pkce" | "session"
    #[serde(default)]
    pub domains: Vec<String>,
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub prefix: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    pub api_version: u32,
    pub entry: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub network_domains: Vec<String>,
    #[serde(default)]
    pub authentication: Option<PluginAuthManifest>,
}

#[derive(Debug, Clone)]
pub struct PluginPackage {
    pub manifest: PluginManifest,
    pub manifest_json: String,
    pub script: String,
    pub archive_sha256: String,
}

const KNOWN_CAPABILITIES: &[&str] = &[
    "search",
    "playback",
    "lyrics",
    "playlists",
    "albums",
    "artists",
    "rankings",
    "homeFeed",
    "userLibrary",
    "favorites",
    "download",
    "authentication",
    "resolver",
    "userInterface",
];

/// Validate stable plugin ID format: `plugin:<publisher>.<plugin>` (lowercase ASCII).
pub fn validate_plugin_id(id: &str) -> Result<(), String> {
    let Some(rest) = id.strip_prefix("plugin:") else {
        return Err("plugin id must start with 'plugin:'".into());
    };
    if id.len() > 96 {
        return Err("plugin id exceeds 96 characters".into());
    }
    let parts: Vec<&str> = rest.split('.').collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty() || p.len() > 40) {
        return Err("plugin id must follow 'plugin:<publisher>.<name>'".into());
    }
    for part in parts {
        let valid = part
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if !valid || !part.as_bytes()[0].is_ascii_alphanumeric() {
            return Err(format!("invalid plugin id segment: {part}"));
        }
    }
    Ok(())
}

fn validate_safe_entry_path(name: &str) -> Result<String, String> {
    if name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\\')
        || name.contains('\0')
        || name.split('/').any(|seg| seg == ".." || seg == ".")
    {
        return Err(format!("unsafe archive path: {name}"));
    }
    Ok(name.to_string())
}

pub fn validate_domain(host: &str) -> Result<String, String> {
    let lower = host.trim().to_ascii_lowercase();
    if lower.is_empty()
        || lower.len() > 253
        || lower.starts_with('.')
        || lower.ends_with('.')
        || lower.contains("..")
        || lower.contains("://")
        || lower.contains('/')
        || lower.contains(':')
        || lower.contains('*')
        || lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
    {
        return Err(format!("invalid network domain: {host}"));
    }
    if lower.parse::<std::net::IpAddr>().is_ok() {
        return Err(format!(
            "raw IP addresses are forbidden in networkDomains: {host}"
        ));
    }
    let labels: Vec<&str> = lower.split('.').collect();
    if labels.len() < 2 {
        return Err(format!("invalid domain syntax: {host}"));
    }
    for label in &labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(format!("invalid domain label in networkDomains: {host}"));
        }
    }
    // Reject numeric/hex/octal TLDs (which cover non-canonical IP literals like 1.1 or 0x7f.1)
    let tld = labels.last().copied().unwrap_or("");
    if tld.bytes().all(|b| b.is_ascii_digit())
        || tld.starts_with("0x")
        || !tld.bytes().any(|b| b.is_ascii_lowercase())
    {
        return Err(format!("invalid TLD in networkDomains: {host}"));
    }
    Ok(lower)
}

/// Read and strictly validate a `.melox-plugin` ZIP archive.
pub fn read_plugin_archive(archive_bytes: &[u8]) -> Result<PluginPackage, String> {
    if archive_bytes.is_empty() || archive_bytes.len() > MAX_PLUGIN_ARCHIVE_BYTES {
        return Err(format!(
            "plugin archive size must be 1..={} bytes",
            MAX_PLUGIN_ARCHIVE_BYTES
        ));
    }
    let archive_sha256 = hex::encode(Sha256::digest(archive_bytes));

    let cursor = Cursor::new(archive_bytes);
    let mut zip = ZipArchive::new(cursor).map_err(|e| format!("invalid plugin ZIP: {e}"))?;
    if zip.len() > MAX_ARCHIVE_ENTRIES {
        return Err("plugin archive has too many entries".into());
    }

    let mut seen_paths = HashSet::new();
    let mut files: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
    let mut total_uncompressed = 0usize;

    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| format!("zip entry error: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let path = validate_safe_entry_path(entry.name())?;
        if !seen_paths.insert(path.clone()) {
            return Err(format!("duplicate entry in archive: {path}"));
        }
        let mut buf = Vec::new();
        let limit = (MAX_PLUGIN_ARCHIVE_BYTES as u64).saturating_sub(total_uncompressed as u64);
        entry
            .by_ref()
            .take(limit + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("read entry {path}: {e}"))?;
        total_uncompressed += buf.len();
        if total_uncompressed > MAX_PLUGIN_ARCHIVE_BYTES {
            return Err("plugin uncompressed size exceeds 4 MiB limit".into());
        }
        files.insert(path, buf);
    }

    let manifest_bytes = files
        .get("manifest.json")
        .ok_or_else(|| "plugin archive missing manifest.json".to_string())?;
    let manifest_json = String::from_utf8(manifest_bytes.clone())
        .map_err(|_| "manifest.json must be valid UTF-8".to_string())?;
    let mut manifest: PluginManifest =
        serde_json::from_str(&manifest_json).map_err(|e| format!("invalid manifest.json: {e}"))?;

    if manifest.api_version != 1 {
        return Err(format!(
            "unsupported plugin apiVersion: {}",
            manifest.api_version
        ));
    }
    validate_plugin_id(&manifest.id)?;
    if manifest.name.trim().is_empty() || manifest.name.len() > 80 {
        return Err("invalid plugin name".into());
    }
    if manifest.version.trim().is_empty() || manifest.version.len() > 32 {
        return Err("invalid plugin version".into());
    }
    if manifest.description.len() > 512 {
        return Err("plugin description exceeds 512 bytes".into());
    }
    if manifest.author.len() > 128 {
        return Err("plugin author exceeds 128 bytes".into());
    }
    let entry_path = validate_safe_entry_path(&manifest.entry)?;
    manifest.entry = entry_path.clone();

    for cap in &manifest.capabilities {
        if !KNOWN_CAPABILITIES.contains(&cap.as_str()) {
            return Err(format!("unknown plugin capability: {cap}"));
        }
    }

    let mut clean_domains = Vec::new();
    for d in &manifest.network_domains {
        let norm = validate_domain(d)?;
        if !clean_domains.contains(&norm) {
            clean_domains.push(norm);
        }
    }
    manifest.network_domains = clean_domains;

    if let Some(ref mut auth) = manifest.authentication {
        if !matches!(
            auth.auth_type.as_str(),
            "apiToken" | "oauth2Pkce" | "session"
        ) {
            return Err(format!(
                "unsupported plugin authentication type: {}",
                auth.auth_type
            ));
        }
        if let Some(ref header) = auth.header {
            let lower = header.trim().to_ascii_lowercase();
            let valid_hdr = !lower.is_empty()
                && lower.len() <= 64
                && lower
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
            const DISALLOWED_AUTH_HEADERS: &[&str] = &[
                "cookie",
                "host",
                "content-length",
                "transfer-encoding",
                "connection",
                "proxy-authorization",
                "x-forwarded-for",
                "x-real-ip",
            ];
            if !valid_hdr || DISALLOWED_AUTH_HEADERS.contains(&lower.as_str()) {
                return Err(format!("invalid authentication header: {header}"));
            }
        }
        if let Some(ref prefix) = auth.prefix {
            if prefix.len() > 64 || prefix.contains('\r') || prefix.contains('\n') {
                return Err("invalid authentication prefix".into());
            }
        }
        let mut clean_auth_domains = Vec::new();
        for d in &auth.domains {
            let norm = validate_domain(d)?;
            if !clean_auth_domains.contains(&norm) {
                clean_auth_domains.push(norm);
            }
        }
        auth.domains = clean_auth_domains;
    }

    let script_bytes = files
        .get(&entry_path)
        .ok_or_else(|| format!("plugin entry script missing: {entry_path}"))?;
    if script_bytes.is_empty() || script_bytes.len() > MAX_PLUGIN_SCRIPT_BYTES {
        return Err(format!(
            "plugin entry script size must be 1..={} bytes",
            MAX_PLUGIN_SCRIPT_BYTES
        ));
    }
    let script = String::from_utf8(script_bytes.clone())
        .map_err(|_| "plugin entry script must be valid UTF-8".to_string())?;

    Ok(PluginPackage {
        manifest,
        manifest_json,
        script,
        archive_sha256,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    pub(crate) fn build_test_zip(manifest: &str, script: &str) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut cursor);
            let opts = SimpleFileOptions::default();
            zw.start_file("manifest.json", opts).unwrap();
            zw.write_all(manifest.as_bytes()).unwrap();
            zw.start_file("index.js", opts).unwrap();
            zw.write_all(script.as_bytes()).unwrap();
            zw.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn validates_good_plugin_zip_and_rejects_bad_id_or_traversal() {
        let manifest = r#"{
            "id": "plugin:demo.tone",
            "name": "Demo Tone",
            "version": "1.0.0",
            "apiVersion": 1,
            "entry": "index.js",
            "capabilities": ["search", "playback"],
            "networkDomains": ["api.example.com"]
        }"#;
        let bytes = build_test_zip(
            manifest,
            "globalThis.meloxPlugin = { search: () => ({ items: [] }) };",
        );
        let pkg = read_plugin_archive(&bytes).unwrap();
        assert_eq!(pkg.manifest.id, "plugin:demo.tone");
        assert_eq!(pkg.manifest.network_domains, vec!["api.example.com"]);

        assert!(validate_plugin_id("demo.tone").is_err());
        assert!(validate_plugin_id("plugin:Bad.Case").is_err());
        assert!(validate_domain("127.0.0.1").is_err());
        assert!(validate_domain("localhost").is_err());
    }
}
