use crate::plugins::broker::PluginHttpBroker;
use crate::plugins::manifest::{PluginManifest, MAX_PLUGIN_SCRIPT_BYTES};
use crate::storage::Storage;
use rquickjs::{Context, Function, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
#[cfg(not(test))]
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
#[cfg(not(test))]
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[cfg(not(test))]
use tokio::process::Command;

const WORKER_MEMORY_LIMIT: usize = 16 * 1024 * 1024;
const WORKER_STACK_LIMIT: usize = 256 * 1024;
const WORKER_TIMEOUT_SECS: u64 = 8;
#[cfg(not(test))]
const MAX_IPC_LINE_BYTES: usize = 256 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct WorkerInvokeInput {
    pub script: String,
    pub method: String,
    pub args: Value,
    pub account: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WorkerOutMsg {
    HostCall { id: u64, payload: Value },
    Log { level: String, message: String },
    Result { ok: bool, value: Value },
}

#[derive(Debug, Serialize, Deserialize)]
struct HostCallReply {
    id: u64,
    ok: bool,
    value: Value,
}

#[derive(Debug, Clone)]
pub struct PluginLogEntry {
    pub level: String,
    pub message: String,
}

#[derive(Debug)]
pub struct WorkerExecutionResult {
    pub value: Value,
    pub logs: Vec<PluginLogEntry>,
}

const PLUGIN_BOOTSTRAP_JS: &str = r#"
(() => {
  let nextId = 0;
  let accountObj = null;
  const pending = new Map();
  const callHost = (payload) => new Promise((resolve, reject) => {
    const id = ++nextId;
    pending.set(id, { resolve, reject });
    __host_call(id, JSON.stringify(payload));
  });
  const host = Object.freeze({
    apiVersion: 1,
    platform: 'desktop',
    get account() { return accountObj; },
    http: Object.freeze({
      request: (request) => callHost({ operation: 'http', request }),
    }),
    storage: Object.freeze({
      get: (key) => callHost({ operation: 'storage.get', key: String(key) }),
      set: (key, value) => callHost({ operation: 'storage.set', key: String(key), value: String(value) }),
      remove: (key) => callHost({ operation: 'storage.remove', key: String(key) }),
    }),
    log: Object.freeze({
      info: (m) => __host_log('info', String(m)),
      warn: (m) => __host_log('warn', String(m)),
      error: (m) => __host_log('error', String(m)),
    }),
  });
  globalThis.__settle = (id, envelope) => {
    const task = pending.get(id);
    if (!task) return;
    pending.delete(id);
    if (envelope && envelope.ok) task.resolve(envelope.value);
    else task.reject({ code: (envelope && envelope.error) || 'HOST_CALL_FAILED' });
  };
  globalThis.__invoke = (method, args, selectedAccount) => {
    accountObj = selectedAccount ? Object.freeze(selectedAccount) : null;
    Promise.resolve().then(() => {
      const plugin = globalThis.meloxPlugin;
      if (!plugin || typeof plugin !== 'object') throw { code: 'INVALID_PLUGIN' };
      if (method === '__validate') {
        return Object.keys(plugin).filter((k) => typeof plugin[k] === 'function');
      }
      if (!Object.prototype.hasOwnProperty.call(plugin, method) || typeof plugin[method] !== 'function') {
        throw { code: 'UNSUPPORTED_OPERATION' };
      }
      return plugin[method](...(Array.isArray(args) ? args : []), host);
    }).then(
      (val) => __finish(true, JSON.stringify(val === undefined ? null : val)),
      (err) => {
        const code = err && typeof err.code === 'string'
          ? err.code
          : (err && typeof err.message === 'string' ? err.message : 'PLUGIN_ERROR');
        __finish(false, JSON.stringify({ code }));
      }
    );
  };
})();
"#;

/// Subprocess entry point for `1music-core --plugin-worker`.
/// Runs a completely fresh QuickJS runtime per invocation with strict memory/stack bounds
/// and zero direct network/filesystem/cookie access.
pub fn run_plugin_worker_cli() -> i32 {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    let mut first_line = String::new();
    if reader.read_line(&mut first_line).is_err() || first_line.trim().is_empty() {
        return 2;
    }
    let input: WorkerInvokeInput = match serde_json::from_str(first_line.trim()) {
        Ok(v) => v,
        Err(_) => {
            let _ = write_msg(
                &mut writer,
                &WorkerOutMsg::Result {
                    ok: false,
                    value: json!({ "code": "INVALID_WORKER_INPUT" }),
                },
            );
            return 1;
        }
    };

    if input.script.len() > MAX_PLUGIN_SCRIPT_BYTES {
        let _ = write_msg(
            &mut writer,
            &WorkerOutMsg::Result {
                ok: false,
                value: json!({ "code": "SCRIPT_TOO_LARGE" }),
            },
        );
        return 1;
    }

    let ok = execute_js_with_stdio(&input, &mut reader, &mut writer);
    if ok {
        0
    } else {
        1
    }
}

fn write_msg<W: Write>(writer: &mut W, msg: &WorkerOutMsg) -> std::io::Result<()> {
    let line = serde_json::to_string(msg).unwrap_or_else(|_| "{}".into());
    writer.write_all(line.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

pub(crate) fn execute_js_with_stdio<R: BufRead, W: Write>(
    input: &WorkerInvokeInput,
    reader: &mut R,
    writer: &mut W,
) -> bool {
    let runtime = match Runtime::new() {
        Ok(r) => r,
        Err(_) => {
            let _ = write_msg(
                writer,
                &WorkerOutMsg::Result {
                    ok: false,
                    value: json!({ "code": "RUNTIME_INIT_FAILED" }),
                },
            );
            return false;
        }
    };
    runtime.set_memory_limit(WORKER_MEMORY_LIMIT);
    runtime.set_max_stack_size(WORKER_STACK_LIMIT);

    let context = match Context::full(&runtime) {
        Ok(c) => c,
        Err(_) => {
            let _ = write_msg(
                writer,
                &WorkerOutMsg::Result {
                    ok: false,
                    value: json!({ "code": "CONTEXT_INIT_FAILED" }),
                },
            );
            return false;
        }
    };

    use std::cell::RefCell;
    use std::rc::Rc;

    let finished: Rc<RefCell<Option<(bool, String)>>> = Rc::new(RefCell::new(None));
    let outbound_calls: Rc<RefCell<Vec<(u64, String)>>> = Rc::new(RefCell::new(Vec::new()));
    let outbound_logs: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(Vec::new()));

    let init_res: Result<(), String> = context.with(|ctx| {
        let globals = ctx.globals();

        let fin_cell = finished.clone();
        globals
            .set(
                "__finish",
                Function::new(ctx.clone(), move |ok: bool, json_str: String| {
                    *fin_cell.borrow_mut() = Some((ok, json_str));
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let call_cell = outbound_calls.clone();
        globals
            .set(
                "__host_call",
                Function::new(ctx.clone(), move |id: u64, payload_json: String| {
                    call_cell.borrow_mut().push((id, payload_json));
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let log_cell = outbound_logs.clone();
        globals
            .set(
                "__host_log",
                Function::new(ctx.clone(), move |level: String, msg: String| {
                    let mut logs = log_cell.borrow_mut();
                    if logs.len() < 32 {
                        logs.push((level, msg.chars().take(400).collect()));
                    }
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        ctx.eval::<(), _>(PLUGIN_BOOTSTRAP_JS)
            .map_err(|e| e.to_string())?;
        ctx.eval::<(), _>(input.script.as_str())
            .map_err(|e| e.to_string())?;

        let method_json = serde_json::to_string(&input.method).unwrap_or_else(|_| "\"\"".into());
        let args_json = serde_json::to_string(&input.args).unwrap_or_else(|_| "[]".into());
        let account_json = match &input.account {
            Some(acc) => serde_json::to_string(acc).unwrap_or_else(|_| "null".into()),
            None => "null".into(),
        };
        let call_src = format!("__invoke({method_json}, {args_json}, {account_json});");
        ctx.eval::<(), _>(call_src).map_err(|e| e.to_string())?;
        Ok(())
    });

    if let Err(err) = init_res {
        let _ = write_msg(
            writer,
            &WorkerOutMsg::Result {
                ok: false,
                value: json!({ "code": "PLUGIN_EXECUTION_FAILED", "detail": err }),
            },
        );
        return false;
    }

    // Event loop: drain QuickJS jobs, flush outbound host calls, read replies synchronously
    loop {
        while runtime.is_job_pending() {
            if runtime.execute_pending_job().is_err() {
                break;
            }
        }

        // Flush logs
        for (level, message) in outbound_logs.borrow_mut().drain(..) {
            let _ = write_msg(writer, &WorkerOutMsg::Log { level, message });
        }

        if let Some((ok, json_str)) = finished.borrow_mut().take() {
            let value = serde_json::from_str::<Value>(&json_str).unwrap_or(Value::Null);
            let _ = write_msg(writer, &WorkerOutMsg::Result { ok, value });
            return ok;
        }

        let pending_calls: Vec<(u64, String)> = outbound_calls.borrow_mut().drain(..).collect();
        if pending_calls.is_empty() {
            let _ = write_msg(
                writer,
                &WorkerOutMsg::Result {
                    ok: false,
                    value: json!({ "code": "PLUGIN_DID_NOT_SETTLE" }),
                },
            );
            return false;
        }

        for (id, payload_str) in pending_calls {
            let payload = serde_json::from_str::<Value>(&payload_str).unwrap_or(Value::Null);
            if write_msg(writer, &WorkerOutMsg::HostCall { id, payload }).is_err() {
                return false;
            }
            let mut reply_line = String::new();
            if reader.read_line(&mut reply_line).is_err() || reply_line.trim().is_empty() {
                return false;
            }
            let reply: HostCallReply = match serde_json::from_str(reply_line.trim()) {
                Ok(r) => r,
                Err(_) => return false,
            };
            let envelope = if reply.ok {
                json!({ "ok": true, "value": reply.value })
            } else {
                json!({ "ok": false, "error": reply.value })
            };
            let env_str = serde_json::to_string(&envelope).unwrap_or_else(|_| "{}".into());
            let settle_src = format!("__settle({}, {});", reply.id, env_str);
            let settle_ok = context.with(|ctx| ctx.eval::<(), _>(settle_src).is_ok());
            if !settle_ok {
                return false;
            }
        }
    }
}

const MAX_TOTAL_HOST_CALLS: usize = 64;

/// Parent-side invocation driver: spawns isolated `1music-core --plugin-worker` subprocess,
/// proxies authorized host operations (`http`, `storage.*`), and enforces a strict 8-second
/// watchdog kill so synchronous JS loops cannot affect the host process.
pub async fn invoke_plugin_isolated(
    manifest: &PluginManifest,
    script: &str,
    method: &str,
    args: Value,
    storage: Arc<Storage>,
    credential_token: Option<String>,
) -> Result<WorkerExecutionResult, String> {
    let is_validate = method == "__validate";
    let broker_manifest = if is_validate {
        let mut m = manifest.clone();
        m.network_domains.clear();
        m.authentication = None;
        m
    } else {
        manifest.clone()
    };
    let broker = Arc::new(PluginHttpBroker::new(
        broker_manifest,
        if is_validate {
            None
        } else {
            credential_token.clone()
        },
    ));
    let account_val = if is_validate {
        None
    } else {
        credential_token.as_ref().map(|_| {
            json!({
                "id": "default",
                "displayName": manifest.name,
            })
        })
    };
    let input = WorkerInvokeInput {
        script: script.to_string(),
        method: method.to_string(),
        args,
        account: account_val,
    };

    #[cfg(test)]
    {
        invoke_in_memory_for_tests(input, manifest.id.clone(), is_validate, broker, storage).await
    }

    #[cfg(not(test))]
    {
        let exe = std::env::current_exe().map_err(|e| format!("resolve current exe: {e}"))?;
        let mut child = Command::new(&exe)
            .arg("--plugin-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("spawn plugin worker: {e}"))?;

        let mut child_stdin = child
            .stdin
            .take()
            .ok_or_else(|| "plugin worker missing stdin".to_string())?;
        let child_stdout = child
            .stdout
            .take()
            .ok_or_else(|| "plugin worker missing stdout".to_string())?;

        let input_line = serde_json::to_string(&input).map_err(|e| e.to_string())? + "\n";

        let work_fut = async {
            use tokio::io::AsyncReadExt;

            child_stdin
                .write_all(input_line.as_bytes())
                .await
                .map_err(|e| format!("write worker input: {e}"))?;
            child_stdin
                .flush()
                .await
                .map_err(|e| format!("flush worker input: {e}"))?;

            let mut reader = BufReader::new(child_stdout);
            let mut logs = Vec::new();
            let mut host_calls = 0usize;
            let mut line = String::new();

            loop {
                line.clear();
                let n = (&mut reader)
                    .take((MAX_IPC_LINE_BYTES + 1) as u64)
                    .read_line(&mut line)
                    .await
                    .map_err(|e| format!("read worker output: {e}"))?;
                if n == 0 {
                    return Err("PLUGIN_WORKER_EXITED".into());
                }
                if line.len() > MAX_IPC_LINE_BYTES || !line.ends_with('\n') {
                    return Err("INVALID_PLUGIN_RESULT".into());
                }
                let msg: WorkerOutMsg = serde_json::from_str(line.trim())
                    .map_err(|_| "INVALID_PLUGIN_IPC".to_string())?;
                match msg {
                    WorkerOutMsg::Log { level, message } => {
                        if logs.len() < 32 {
                            logs.push(PluginLogEntry { level, message });
                        }
                    }
                    WorkerOutMsg::HostCall { id, payload } => {
                        host_calls += 1;
                        let reply = if host_calls > MAX_TOTAL_HOST_CALLS {
                            HostCallReply {
                                id,
                                ok: false,
                                value: Value::String("HOST_CALL_LIMIT_EXCEEDED".into()),
                            }
                        } else {
                            dispatch_host_call(
                                &manifest.id,
                                is_validate,
                                &broker,
                                &storage,
                                id,
                                &payload,
                            )
                            .await
                        };
                        let reply_line =
                            serde_json::to_string(&reply).unwrap_or_else(|_| "{}".into()) + "\n";
                        child_stdin
                            .write_all(reply_line.as_bytes())
                            .await
                            .map_err(|e| format!("write host reply: {e}"))?;
                        child_stdin
                            .flush()
                            .await
                            .map_err(|e| format!("flush host reply: {e}"))?;
                    }
                    WorkerOutMsg::Result { ok, value } => {
                        if ok {
                            return Ok(WorkerExecutionResult { value, logs });
                        } else {
                            let code = value
                                .get("code")
                                .and_then(|v| v.as_str())
                                .unwrap_or("PLUGIN_ERROR");
                            return Err(code.to_string());
                        }
                    }
                }
            }
        };

        let result = tokio::time::timeout(Duration::from_secs(WORKER_TIMEOUT_SECS), work_fut).await;
        // Always terminate and reap child safely across Linux/macOS/Windows
        let _ = child.start_kill();
        let _ = child.wait().await;

        match result {
            Ok(res) => res,
            Err(_) => Err("PLUGIN_TIMEOUT".into()),
        }
    }
}

async fn dispatch_host_call(
    plugin_id: &str,
    is_validate: bool,
    broker: &PluginHttpBroker,
    storage: &Storage,
    id: u64,
    payload: &Value,
) -> HostCallReply {
    if is_validate {
        return HostCallReply {
            id,
            ok: false,
            value: Value::String("PERMISSION_DENIED".into()),
        };
    }
    let op = payload
        .get("operation")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let res: Result<Value, String> = match op {
        "http" => {
            let req = payload.get("request").unwrap_or(&Value::Null);
            broker.execute_request(req).await
        }
        "storage.get" => {
            let key = payload.get("key").and_then(|v| v.as_str()).unwrap_or("");
            Ok(match storage.plugin_storage_get(plugin_id, key) {
                Some(v) => Value::String(v),
                None => Value::Null,
            })
        }
        "storage.set" => {
            let key = payload.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let value = payload.get("value").and_then(|v| v.as_str()).unwrap_or("");
            storage
                .plugin_storage_set(plugin_id, key, value)
                .map(|()| Value::Null)
        }
        "storage.remove" => {
            let key = payload.get("key").and_then(|v| v.as_str()).unwrap_or("");
            storage
                .plugin_storage_remove(plugin_id, key)
                .map(|()| Value::Null)
                .map_err(|e| e.to_string())
        }
        _ => Err("UNSUPPORTED_HOST_OPERATION".into()),
    };

    match res {
        Ok(value) => HostCallReply {
            id,
            ok: true,
            value,
        },
        Err(code) => HostCallReply {
            id,
            ok: false,
            value: Value::String(code),
        },
    }
}

#[cfg(test)]
async fn invoke_in_memory_for_tests(
    input: WorkerInvokeInput,
    plugin_id: String,
    is_validate: bool,
    broker: Arc<PluginHttpBroker>,
    storage: Arc<Storage>,
) -> Result<WorkerExecutionResult, String> {
    let handle = tokio::runtime::Handle::current();
    let res = tokio::time::timeout(
        Duration::from_secs(WORKER_TIMEOUT_SECS),
        tokio::task::spawn_blocking(move || {
            let (tx_out, rx_out) = std::sync::mpsc::channel::<String>();
            let (tx_in, rx_in) = std::sync::mpsc::channel::<String>();

            struct ChanWriter(std::sync::mpsc::Sender<String>, Vec<u8>);
            impl Write for ChanWriter {
                fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                    self.1.extend_from_slice(buf);
                    while let Some(pos) = self.1.iter().position(|&b| b == b'\n') {
                        let line: Vec<u8> = self.1.drain(..=pos).collect();
                        let s = String::from_utf8_lossy(&line).into_owned();
                        let _ = self.0.send(s);
                    }
                    Ok(buf.len())
                }
                fn flush(&mut self) -> std::io::Result<()> {
                    Ok(())
                }
            }

            struct ChanReader(std::sync::mpsc::Receiver<String>, Vec<u8>);
            impl std::io::Read for ChanReader {
                fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                    if self.1.is_empty() {
                        match self.0.recv() {
                            Ok(s) => self.1.extend_from_slice(s.as_bytes()),
                            Err(_) => return Ok(0),
                        }
                    }
                    let n = buf.len().min(self.1.len());
                    buf[..n].copy_from_slice(&self.1[..n]);
                    self.1.drain(..n);
                    Ok(n)
                }
            }

            let worker_thread = std::thread::spawn(move || {
                let mut reader = std::io::BufReader::new(ChanReader(rx_in, Vec::new()));
                let mut writer = ChanWriter(tx_out, Vec::new());
                execute_js_with_stdio(&input, &mut reader, &mut writer);
            });

            let mut logs = Vec::new();
            let mut host_calls = 0usize;
            let mut outcome: Result<Value, String> = Err("PLUGIN_WORKER_EXITED".into());
            while let Ok(line) = rx_out.recv() {
                if let Ok(msg) = serde_json::from_str::<WorkerOutMsg>(line.trim()) {
                    match msg {
                        WorkerOutMsg::Log { level, message } => {
                            logs.push(PluginLogEntry { level, message });
                        }
                        WorkerOutMsg::HostCall { id, payload } => {
                            host_calls += 1;
                            let reply = if host_calls > MAX_TOTAL_HOST_CALLS {
                                HostCallReply {
                                    id,
                                    ok: false,
                                    value: Value::String("HOST_CALL_LIMIT_EXCEEDED".into()),
                                }
                            } else {
                                handle.block_on(dispatch_host_call(
                                    &plugin_id,
                                    is_validate,
                                    &broker,
                                    &storage,
                                    id,
                                    &payload,
                                ))
                            };
                            let reply_line = serde_json::to_string(&reply)
                                .unwrap_or_else(|_| "{}".into())
                                + "\n";
                            let _ = tx_in.send(reply_line);
                        }
                        WorkerOutMsg::Result { ok, value } => {
                            outcome = if ok {
                                Ok(value)
                            } else {
                                let code = value
                                    .get("code")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("PLUGIN_ERROR");
                                Err(code.to_string())
                            };
                            break;
                        }
                    }
                }
            }
            let _ = worker_thread.join();
            outcome.map(|value| WorkerExecutionResult { value, logs })
        }),
    )
    .await;

    match res {
        Ok(Ok(inner)) => inner,
        Ok(Err(e)) => Err(format!("worker join error: {e}")),
        Err(_) => Err("PLUGIN_TIMEOUT".into()),
    }
}
