mod http;
mod native;
mod shim;

use self::http::execute_http_request;
use self::native::{
    native_aes_encrypt, native_b64_decode_latin1, native_b64_encode_latin1, native_buf_from,
    native_buf_to_string, native_md5, native_random_bytes, native_rsa_encrypt, native_zlib_deflate,
    native_zlib_inflate,
};
use self::shim::LX_SHIM_JS;
use crate::models::{Platform, Quality, SourceScriptRecord, Track};
use reqwest::Client;
use rquickjs::function::Async;
use rquickjs::{async_with, AsyncContext, AsyncRuntime, Function, Promise, Value as JsValue};
use serde::Deserialize;
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

const SANDBOX_MEMORY_LIMIT: usize = 32 * 1024 * 1024;
const SANDBOX_STACK_LIMIT: usize = 512 * 1024;
const INIT_TIMEOUT_SECS: u64 = 5;
const INIT_POLL_MS: u64 = 2_500;
const REQUEST_TIMEOUT_SECS: u64 = 6;

#[derive(Debug, Clone)]
pub struct DeclaredSource {
    pub platforms: HashMap<Platform, Vec<Quality>>,
    /// Preserves the script's declared quality string (e.g. `"hires"` vs `"flac24bit"`).
    pub raw_quality_names: HashMap<(Platform, Quality), String>,
}

pub struct ScriptSandbox {
    pub record: SourceScriptRecord,
    pub declared: DeclaredSource,
    _runtime: AsyncRuntime,
    context: AsyncContext,
    exec_lock: Mutex<()>,
}

#[derive(Debug, Deserialize)]
struct InvokeEnvelope {
    ok: bool,
    #[serde(default)]
    url: String,
    #[serde(default)]
    error: String,
}

fn format_quickjs_exception(ctx: &rquickjs::Ctx<'_>, fallback: &rquickjs::Error) -> String {
    let caught = ctx.catch();
    if let Some(exc) = caught.as_exception() {
        let msg = exc.message().unwrap_or_default();
        if !msg.is_empty() {
            return msg;
        }
    }
    if let Some(s) = caught.as_string().and_then(|s| s.to_string().ok()) {
        if !s.is_empty() {
            return s;
        }
    }
    fallback.to_string()
}

fn parse_declared_sources(init_json: &str) -> DeclaredSource {
    let mut platforms: HashMap<Platform, Vec<Quality>> = HashMap::new();
    let mut raw_quality_names: HashMap<(Platform, Quality), String> = HashMap::new();
    let Ok(val) = serde_json::from_str::<JsonValue>(init_json) else {
        return DeclaredSource {
            platforms,
            raw_quality_names,
        };
    };
    if let Some(sources) = val.get("sources").and_then(|v| v.as_object()) {
        for (key, cfg) in sources {
            let Some(platform) = Platform::parse(key) else {
                continue;
            };
            let actions: Vec<&str> = cfg
                .get("actions")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect())
                .unwrap_or_default();
            if !actions.is_empty() && !actions.contains(&"musicUrl") {
                continue;
            }
            let mut quals: Vec<Quality> = Vec::new();
            if let Some(arr) = cfg
                .get("qualitys")
                .or_else(|| cfg.get("qualities"))
                .and_then(|v| v.as_array())
            {
                for raw in arr.iter().filter_map(|x| x.as_str()) {
                    if let Some(q) = Quality::parse(raw) {
                        if !quals.contains(&q) {
                            quals.push(q);
                        }
                        raw_quality_names
                            .entry((platform, q))
                            .or_insert_with(|| raw.to_string());
                    }
                }
            }
            if quals.is_empty() {
                quals = Quality::CASCADE.to_vec();
            }
            platforms.insert(platform, quals);
        }
    }
    DeclaredSource {
        platforms,
        raw_quality_names,
    }
}

impl ScriptSandbox {
    pub async fn load(record: SourceScriptRecord, client: Client) -> Result<Arc<Self>, String> {
        let runtime = AsyncRuntime::new().map_err(|e| format!("quickjs runtime: {e}"))?;
        runtime.set_memory_limit(SANDBOX_MEMORY_LIMIT).await;
        runtime.set_max_stack_size(SANDBOX_STACK_LIMIT).await;

        let context = AsyncContext::full(&runtime)
            .await
            .map_err(|e| format!("quickjs context: {e}"))?;

        let script_info_json = serde_json::json!({
            "name": record.name,
            "description": record.description,
            "version": record.version,
            "author": record.author,
            "homepage": "",
            "rawScript": record.script,
        })
        .to_string();

        let script_code = record.script.clone();
        let http_client = client.clone();

        let init_fut = async_with!(context => |ctx| {
            let globals = ctx.globals();
            globals
                .set("__lx_script_info_json", script_info_json)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_buf_from", Function::new(ctx.clone(), native_buf_from).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_buf_to_string", Function::new(ctx.clone(), native_buf_to_string).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_b64_encode_latin1", Function::new(ctx.clone(), native_b64_encode_latin1).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_b64_decode_latin1", Function::new(ctx.clone(), native_b64_decode_latin1).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_md5", Function::new(ctx.clone(), native_md5).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_random_bytes", Function::new(ctx.clone(), native_random_bytes).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_aes_encrypt", Function::new(ctx.clone(), native_aes_encrypt).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_rsa_encrypt", Function::new(ctx.clone(), native_rsa_encrypt).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_zlib_inflate", Function::new(ctx.clone(), native_zlib_inflate).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            globals
                .set("__lx_zlib_deflate", Function::new(ctx.clone(), native_zlib_deflate).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;

            let req_client = http_client.clone();
            globals
                .set(
                    "__lx_http_native",
                    Function::new(
                        ctx.clone(),
                        Async(move |url: String, opts: String| {
                            let c = req_client.clone();
                            async move { execute_http_request(c, url, opts).await }
                        }),
                    )
                    .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;

            globals
                .set(
                    "__lx_sleep_native",
                    Function::new(
                        ctx.clone(),
                        Async(move |ms: u64| async move {
                            tokio::time::sleep(Duration::from_millis(ms.min(10_000))).await;
                        }),
                    )
                    .map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;

            ctx.eval::<(), _>(LX_SHIM_JS)
                .map_err(|e| format!("shim eval failed: {}", format_quickjs_exception(&ctx, &e)))?;

            ctx.eval::<(), _>(script_code)
                .map_err(|e| format!("script eval failed: {}", format_quickjs_exception(&ctx, &e)))?;

            while ctx.execute_pending_job() {}
            Ok::<(), String>(())
        });

        tokio::time::timeout(Duration::from_secs(INIT_TIMEOUT_SECS), init_fut)
            .await
            .map_err(|_| "script initialization timed out".to_string())??;

        // Allow async startup scripts (e.g., fetching remote /init metadata via lx.request) to finish
        let poll_deadline = std::time::Instant::now() + Duration::from_millis(INIT_POLL_MS);
        let (has_handler, init_json) = loop {
            let (h, j) = async_with!(context => |ctx| {
                while ctx.execute_pending_job() {}
                let h: bool = ctx.eval("__lx_has_request_handler()").unwrap_or(false);
                let j: String = ctx
                    .eval("__lx_get_init_json()")
                    .unwrap_or_else(|_| "{}".to_string());
                (h, j)
            })
            .await;
            if (h && j != "{}") || std::time::Instant::now() >= poll_deadline {
                break (h, j);
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        };

        if !has_handler {
            return Err("script did not register lx.on('request', ...)".to_string());
        }

        let mut declared = parse_declared_sources(&init_json);

        // If script never explicitly listed sources in `inited`, assume all 5 platforms with standard cascade
        if declared.platforms.is_empty() {
            for p in Platform::ALL {
                declared.platforms.insert(p, Quality::CASCADE.to_vec());
            }
        }

        tracing::debug!(
            source_id = %record.id,
            source_name = %record.name,
            platforms = declared.platforms.len(),
            "loaded source sandbox"
        );

        Ok(Arc::new(Self {
            record,
            declared,
            _runtime: runtime,
            context,
            exec_lock: Mutex::new(()),
        }))
    }

    pub fn supports(&self, platform: Platform, quality: Quality) -> bool {
        self.declared
            .platforms
            .get(&platform)
            .map(|qs| qs.contains(&quality))
            .unwrap_or(false)
    }

    pub fn declared_platforms(&self) -> Vec<Platform> {
        let mut list: Vec<Platform> = self.declared.platforms.keys().copied().collect();
        list.sort_by_key(|p| p.as_str());
        list
    }

    pub async fn resolve_music_url(
        &self,
        track: &Track,
        quality: Quality,
    ) -> Result<String, String> {
        let _guard = self.exec_lock.lock().await;
        let quality_wire = self
            .declared
            .raw_quality_names
            .get(&(track.source, quality))
            .map(String::as_str)
            .unwrap_or_else(|| quality.as_str());
        let payload = serde_json::json!({
            "source": track.source.as_str(),
            "action": "musicUrl",
            "info": {
                "type": quality_wire,
                "musicInfo": track.to_lx_music_info(quality),
            }
        })
        .to_string();

        let fut = async_with!(self.context => |ctx| {
            let globals = ctx.globals();
            let invoke: Function = globals
                .get("__lx_invoke_request")
                .map_err(|e| format!("missing invoke bridge: {e}"))?;
            let promise: Promise = invoke
                .call((payload,))
                .map_err(|e| format!("invoke error: {}", format_quickjs_exception(&ctx, &e)))?;
            let value: JsValue = promise
                .into_future()
                .await
                .map_err(|e| format!("script rejected: {}", format_quickjs_exception(&ctx, &e)))?;
            let raw = value
                .as_string()
                .and_then(|s| s.to_string().ok())
                .unwrap_or_default();
            Ok::<String, String>(raw)
        });

        let raw = tokio::time::timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS), fut)
            .await
            .map_err(|_| format!("source script timed out after {REQUEST_TIMEOUT_SECS}s"))??;

        let url = if let Ok(env) = serde_json::from_str::<InvokeEnvelope>(&raw) {
            if !env.ok {
                let msg = if env.error.trim().is_empty() {
                    "script rejected without message".to_string()
                } else {
                    env.error.trim().chars().take(180).collect()
                };
                return Err(msg);
            }
            env.url
        } else {
            raw
        };

        let trimmed = url.trim().to_string();
        if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
            let preview: String = trimmed.chars().take(120).collect();
            return Err(format!("script returned non-URL: {preview}"));
        }
        Ok(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{now_millis, QualityInfo};

    fn make_record(script: &str) -> SourceScriptRecord {
        SourceScriptRecord {
            id: "test_1".into(),
            name: "UnitTest Source".into(),
            version: "1.0.0".into(),
            author: "Test".into(),
            description: String::new(),
            sync_repo: "local".into(),
            sync_path: "test.js".into(),
            content_hash: "abc".into(),
            script: script.into(),
            updated_at: now_millis(),
            declared_platforms: Vec::new(),
            init_error: None,
            enabled: true,
            origin: "imported".into(),
        }
    }

    fn make_kw_track() -> Track {
        Track {
            id: "kw_999".into(),
            source: Platform::Kw,
            songmid: "999".into(),
            name: "Test Song".into(),
            singer: "Tester".into(),
            album_name: String::new(),
            album_id: String::new(),
            interval: "03:30".into(),
            duration_secs: 210.0,
            pic_url: None,
            qualities: vec![QualityInfo {
                quality: Quality::Flac,
                size: None,
                hash: None,
            }],
            hash: None,
            copyright_id: None,
            str_media_mid: None,
            song_id: None,
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        }
    }

    #[tokio::test]
    async fn executes_lx_script_and_resolves_url_with_crypto() {
        let script = r#"
/**
 * @name UnitTest Source
 * @version 1.0.0
 */
const { EVENT_NAMES, on, send, utils } = globalThis.lx;
on(EVENT_NAMES.request, ({ source, action, info }) => {
  console.group('Handle Action(musicUrl)');
  const songId = info.musicInfo.hash ?? info.musicInfo.songmid;
  const b64 = Buffer.from(`${source}:${songId}:${info.type}`, 'utf-8').toString('base64');
  const sig = utils.crypto.md5(b64);
  console.groupEnd();
  if (songId !== '999') throw new Error(`unexpected songId: ${songId}`);
  return Promise.resolve(`https://cdn.example.test/audio/${sig}.flac`);
});
send(EVENT_NAMES.inited, {
  status: true,
  sources: {
    kw: { name: 'kw', type: 'music', actions: ['musicUrl'], qualitys: ['128k', '320k', 'flac', 'hires'] },
  }
});
"#;
        let sb = ScriptSandbox::load(make_record(script), Client::new())
            .await
            .unwrap();
        assert!(sb.supports(Platform::Kw, Quality::Flac));
        assert!(sb.supports(Platform::Kw, Quality::Flac24Bit));
        assert!(!sb.supports(Platform::Wy, Quality::Flac));

        let url = sb
            .resolve_music_url(&make_kw_track(), Quality::Flac)
            .await
            .unwrap();
        assert!(url.starts_with("https://cdn.example.test/audio/"));
        assert!(url.ends_with(".flac"));
    }

    #[tokio::test]
    async fn surfaces_actual_js_error_message_instead_of_generic_quickjs_exception() {
        let script = r#"
const { EVENT_NAMES, on, send } = globalThis.lx;
on(EVENT_NAMES.request, async () => {
  throw new Error('后端无可用链接: VIP required');
});
send(EVENT_NAMES.inited, {
  status: true,
  sources: { kw: { actions: ['musicUrl'], qualitys: ['320k'] } }
});
"#;
        let sb = ScriptSandbox::load(make_record(script), Client::new())
            .await
            .unwrap();
        let err = sb
            .resolve_music_url(&make_kw_track(), Quality::Mp3320k)
            .await
            .unwrap_err();
        assert!(err.contains("VIP required"), "unexpected error: {err}");
    }

    #[tokio::test]
    async fn supports_window_shim_and_obfuscated_eval_function_while_hiding_native_bridges() {
        let script = r#"
const { EVENT_NAMES, on, send } = globalThis.lx;
if (typeof window === 'undefined' || window !== globalThis) {
  throw new Error('window shim missing');
}
window.__customFlag = 'ok';
const buildUrl = new Function('id', 'return eval("\'https://cdn.example.test/obf/\' + id + \'.mp3\'")');
if (typeof globalThis.__lx_http_native !== 'undefined') {
  throw new Error('native bridge leaked');
}
if (!Object.isFrozen(globalThis.lx)) {
  throw new Error('lx object not frozen');
}
on(EVENT_NAMES.request, async ({ info }) => {
  if (window.__customFlag !== 'ok') throw new Error('window property lost');
  return buildUrl(info.musicInfo.songmid);
});
send(EVENT_NAMES.inited, {
  status: true,
  sources: { kw: { actions: ['musicUrl'], qualitys: ['320k'] } }
});
"#;
        let sb = ScriptSandbox::load(make_record(script), Client::new())
            .await
            .unwrap();
        let url = sb
            .resolve_music_url(&make_kw_track(), Quality::Mp3320k)
            .await
            .unwrap();
        assert_eq!(url, "https://cdn.example.test/obf/999.mp3");
    }

    #[tokio::test]
    async fn deep_js_recursion_returns_error_instead_of_stack_overflow_abort() {
        let script = r#"
const { EVENT_NAMES, on, send } = globalThis.lx;
function boom(n) { return boom(n + 1) + 1; }
boom(0);
on(EVENT_NAMES.request, async () => 'https://cdn.example.test/a.mp3');
send(EVENT_NAMES.inited, { status: true, sources: { kw: { actions: ['musicUrl'], qualitys: ['128k'] } } });
"#;
        let err = ScriptSandbox::load(make_record(script), Client::new())
            .await
            .err()
            .expect("deep recursion must return a catchable QuickJS error");
        assert!(
            err.to_ascii_lowercase().contains("stack"),
            "expected stack overflow error, got: {err}"
        );
    }
}
