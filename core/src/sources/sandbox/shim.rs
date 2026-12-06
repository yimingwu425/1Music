/// JavaScript compatibility shim injected into each QuickJS source sandbox.
/// Provides the `globalThis.lx` API surface (`on`, `send`, `request`, `utils.*`)
/// along with Node/Web shims (`Buffer`, `console.group*`, `URLSearchParams`,
/// `TextEncoder`/`TextDecoder`, `atob`/`btoa`, bounded timers) and structured
/// error capture so QuickJS rejections surface their real JS error message.
pub(super) const LX_SHIM_JS: &str = r#"
(function () {
  const __lx_http_native = globalThis.__lx_http_native;
  const __lx_sleep_native = globalThis.__lx_sleep_native;
  const __lx_md5 = globalThis.__lx_md5;
  const __lx_aes_encrypt = globalThis.__lx_aes_encrypt;
  const __lx_rsa_encrypt = globalThis.__lx_rsa_encrypt;
  const __lx_random_bytes = globalThis.__lx_random_bytes;
  const __lx_zlib_inflate = globalThis.__lx_zlib_inflate;
  const __lx_zlib_deflate = globalThis.__lx_zlib_deflate;
  const __lx_buf_from = globalThis.__lx_buf_from;
  const __lx_buf_to_string = globalThis.__lx_buf_to_string;
  const __lx_b64_encode_latin1 = globalThis.__lx_b64_encode_latin1;
  const __lx_b64_decode_latin1 = globalThis.__lx_b64_decode_latin1;
  const handlers = Object.create(null);
  let initPayload = null;

  function wrapBuffer(arr) {
    if (!(arr instanceof Uint8Array)) {
      arr = new Uint8Array(arr || 0);
    }
    if (!arr.__lx_buf_wrapped) {
      Object.defineProperty(arr, '__lx_buf_wrapped', { value: true });
      Object.defineProperty(arr, 'toString', {
        value: function (encoding) {
          return bufToString(this, encoding || 'utf8');
        },
        configurable: true,
        writable: true,
      });
    }
    return arr;
  }

  function toBytes(input, encoding) {
    if (input instanceof Uint8Array) return wrapBuffer(input);
    if (Array.isArray(input)) return wrapBuffer(Uint8Array.from(input));
    if (input instanceof ArrayBuffer) return wrapBuffer(new Uint8Array(input));
    const enc = (encoding || 'utf8').toLowerCase();
    const b64 = __lx_buf_from(String(input ?? ''), enc);
    return wrapBuffer(decodeB64ToBytes(b64));
  }

  function bytesToB64(bytes) {
    let arr = bytes instanceof Uint8Array ? bytes : toBytes(bytes);
    let bin = '';
    const chunk = 0x8000;
    for (let i = 0; i < arr.length; i += chunk) {
      bin += String.fromCharCode.apply(null, arr.subarray(i, i + chunk));
    }
    return __lx_b64_encode_latin1(bin);
  }

  function decodeB64ToBytes(b64) {
    const bin = __lx_b64_decode_latin1(String(b64 || ''));
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i) & 0xff;
    return wrapBuffer(out);
  }

  function bufToString(buf, encoding) {
    const enc = (encoding || 'utf8').toLowerCase();
    return __lx_buf_to_string(bytesToB64(buf), enc);
  }

  const noop = function () {};
  globalThis.console = {
    log: noop,
    info: noop,
    warn: noop,
    error: noop,
    debug: noop,
    trace: noop,
    group: noop,
    groupCollapsed: noop,
    groupEnd: noop,
    table: noop,
    dir: noop,
    time: noop,
    timeEnd: noop,
    timeLog: noop,
    assert: noop,
    clear: noop,
    count: noop,
    countReset: noop,
  };

  if (typeof globalThis.global === 'undefined') globalThis.global = globalThis;
  if (typeof globalThis.self === 'undefined') globalThis.self = globalThis;

  globalThis.atob = function (s) {
    return __lx_b64_decode_latin1(String(s || ''));
  };
  globalThis.btoa = function (s) {
    return __lx_b64_encode_latin1(String(s || ''));
  };

  if (typeof globalThis.TextEncoder === 'undefined') {
    globalThis.TextEncoder = function TextEncoder() {};
    globalThis.TextEncoder.prototype.encode = function (str) {
      return toBytes(String(str ?? ''), 'utf8');
    };
  }
  if (typeof globalThis.TextDecoder === 'undefined') {
    globalThis.TextDecoder = function TextDecoder(label) {
      this.encoding = (label || 'utf-8').toLowerCase();
    };
    globalThis.TextDecoder.prototype.decode = function (input) {
      if (!input) return '';
      return bufToString(input, this.encoding);
    };
  }

  if (typeof globalThis.URLSearchParams === 'undefined') {
    globalThis.URLSearchParams = function URLSearchParams(init) {
      this._entries = [];
      if (typeof init === 'string') {
        const s = init.startsWith('?') ? init.slice(1) : init;
        if (s) {
          for (const part of s.split('&')) {
            const idx = part.indexOf('=');
            const k = decodeURIComponent((idx >= 0 ? part.slice(0, idx) : part).replace(/\+/g, ' '));
            const v = decodeURIComponent((idx >= 0 ? part.slice(idx + 1) : '').replace(/\+/g, ' '));
            this._entries.push([k, v]);
          }
        }
      } else if (Array.isArray(init)) {
        for (const pair of init) {
          if (pair && pair.length >= 2) this._entries.push([String(pair[0]), String(pair[1])]);
        }
      } else if (init && typeof init === 'object') {
        for (const k of Object.keys(init)) {
          this._entries.push([String(k), String(init[k])]);
        }
      }
    };
    globalThis.URLSearchParams.prototype.append = function (k, v) {
      this._entries.push([String(k), String(v)]);
    };
    globalThis.URLSearchParams.prototype.set = function (k, v) {
      const key = String(k);
      let replaced = false;
      this._entries = this._entries.filter(([ek]) => {
        if (ek !== key) return true;
        if (!replaced) {
          replaced = true;
          return true;
        }
        return false;
      });
      if (replaced) {
        const entry = this._entries.find(([ek]) => ek === key);
        if (entry) entry[1] = String(v);
      } else {
        this._entries.push([key, String(v)]);
      }
    };
    globalThis.URLSearchParams.prototype.get = function (k) {
      const found = this._entries.find(([ek]) => ek === String(k));
      return found ? found[1] : null;
    };
    globalThis.URLSearchParams.prototype.has = function (k) {
      return this._entries.some(([ek]) => ek === String(k));
    };
    globalThis.URLSearchParams.prototype.delete = function (k) {
      this._entries = this._entries.filter(([ek]) => ek !== String(k));
    };
    globalThis.URLSearchParams.prototype.toString = function () {
      return this._entries
        .map(([k, v]) => encodeURIComponent(k) + '=' + encodeURIComponent(v))
        .join('&');
    };
  }

  let timerSeq = 1;
  const activeTimers = new Set();
  globalThis.setTimeout = function (fn, ms) {
    const id = timerSeq++;
    activeTimers.add(id);
    const delay = Math.max(0, Math.min(Number(ms) || 0, 10000));
    __lx_sleep_native(delay).then(() => {
      if (activeTimers.has(id)) {
        activeTimers.delete(id);
        if (typeof fn === 'function') fn();
      }
    });
    return id;
  };
  globalThis.clearTimeout = function (id) {
    activeTimers.delete(id);
  };
  globalThis.setInterval = function (fn, ms) {
    const id = timerSeq++;
    activeTimers.add(id);
    const delay = Math.max(50, Math.min(Number(ms) || 1000, 10000));
    function tick() {
      __lx_sleep_native(delay).then(() => {
        if (!activeTimers.has(id)) return;
        if (typeof fn === 'function') fn();
        if (activeTimers.has(id)) tick();
      });
    }
    tick();
    return id;
  };
  globalThis.clearInterval = function (id) {
    activeTimers.delete(id);
  };

  if (typeof globalThis.Buffer === 'undefined') {
    globalThis.Buffer = {
      from: function (data, enc) {
        return toBytes(data, enc);
      },
      alloc: function (size) {
        return wrapBuffer(new Uint8Array(Math.max(0, Number(size) || 0)));
      },
      isBuffer: function (v) {
        return v instanceof Uint8Array;
      },
      concat: function (list) {
        let total = 0;
        for (const item of list) total += item.length;
        const out = new Uint8Array(total);
        let offset = 0;
        for (const item of list) {
          out.set(item, offset);
          offset += item.length;
        }
        return wrapBuffer(out);
      },
    };
  }

  const EVENT_NAMES = {
    request: 'request',
    inited: 'inited',
    updateAlert: 'updateAlert',
  };

  const lx = {
    EVENT_NAMES,
    version: '2.0.0',
    env: 'desktop',
    currentScriptInfo: JSON.parse(__lx_script_info_json),
    on(eventName, handler) {
      if (typeof handler === 'function') {
        handlers[eventName] = handler;
      }
    },
    send(eventName, data) {
      if (eventName === EVENT_NAMES.inited) {
        initPayload = data || null;
      }
      return Promise.resolve();
    },
    request(url, options, callback) {
      if (typeof options === 'function') {
        callback = options;
        options = {};
      }
      options = options || {};
      let aborted = false;
      __lx_http_native(String(url), JSON.stringify(options)).then(
        (resJson) => {
          if (aborted) return;
          const res = JSON.parse(resJson);
          if (res.error) {
            if (typeof callback === 'function') callback(new Error(res.error), null, null);
            return;
          }
          let parsedBody = res.body;
          if (typeof res.body === 'string') {
            const trimmed = res.body.replace(/^\uFEFF/, '').trim();
            if ((trimmed.startsWith('{') && trimmed.endsWith('}')) || (trimmed.startsWith('[') && trimmed.endsWith(']'))) {
              try {
                parsedBody = JSON.parse(trimmed);
              } catch (_) {}
            }
          }
          const resp = {
            statusCode: res.statusCode,
            statusMessage: res.statusMessage || '',
            headers: res.headers || {},
            raw: res.body,
            body: parsedBody,
          };
          if (typeof callback === 'function') callback(null, resp, parsedBody);
        },
        (err) => {
          if (aborted) return;
          if (typeof callback === 'function') callback(err instanceof Error ? err : new Error(String(err)), null, null);
        }
      );
      return function cancel() {
        aborted = true;
      };
    },
    utils: {
      buffer: {
        from(data, encoding) {
          return toBytes(data, encoding);
        },
        bufToString(buf, encoding) {
          return bufToString(buf, encoding);
        },
      },
      crypto: {
        aesEncrypt(buffer, mode, key, iv) {
          const dataB64 = bytesToB64(buffer);
          const keyB64 = bytesToB64(key);
          const ivB64 = iv ? bytesToB64(iv) : '';
          const outB64 = __lx_aes_encrypt(dataB64, String(mode || 'aes-128-ecb'), keyB64, ivB64);
          return decodeB64ToBytes(outB64);
        },
        rsaEncrypt(buffer, key) {
          const outB64 = __lx_rsa_encrypt(bytesToB64(buffer), String(key || ''));
          return decodeB64ToBytes(outB64);
        },
        randomBytes(size) {
          return decodeB64ToBytes(__lx_random_bytes(Number(size) || 16));
        },
        md5(str) {
          return __lx_md5(String(str ?? ''));
        },
      },
      zlib: {
        inflate(buf) {
          try {
            const outB64 = __lx_zlib_inflate(bytesToB64(buf));
            return Promise.resolve(decodeB64ToBytes(outB64));
          } catch (e) {
            return Promise.reject(e);
          }
        },
        deflate(buf) {
          try {
            const outB64 = __lx_zlib_deflate(bytesToB64(buf));
            return Promise.resolve(decodeB64ToBytes(outB64));
          } catch (e) {
            return Promise.reject(e);
          }
        },
      },
    },
  };

  globalThis.lx = lx;
  globalThis.__lx_get_init_json = function () {
    return JSON.stringify(initPayload || {});
  };
  globalThis.__lx_has_request_handler = function () {
    return typeof handlers[EVENT_NAMES.request] === 'function';
  };
  globalThis.__lx_invoke_request = async function (payloadJson) {
    try {
      const fn = handlers[EVENT_NAMES.request];
      if (typeof fn !== 'function') {
        return JSON.stringify({ ok: false, error: 'Source script did not register a request handler' });
      }
      const payload = JSON.parse(payloadJson);
      const result = await Promise.resolve(fn(payload));
      let url = '';
      if (typeof result === 'string') {
        url = result;
      } else if (result && typeof result.url === 'string') {
        url = result.url;
      } else if (result != null) {
        url = JSON.stringify(result);
      }
      return JSON.stringify({ ok: true, url });
    } catch (err) {
      const msg = err && typeof err === 'object' && 'message' in err
        ? String(err.message || err)
        : String(err ?? 'unknown script error');
      return JSON.stringify({ ok: false, error: msg });
    }
  };

  // MeloX-style sandbox lockdown: block dynamic code execution, hide native bridges, freeze lx/console.
  try {
    const blockedEval = function () {
      throw new Error('eval is not available in 1Music LX sandbox');
    };
    Object.defineProperty(globalThis, 'eval', {
      value: blockedEval,
      writable: false,
      configurable: false,
      enumerable: false,
    });
    const blockedFunctionCtor = new Proxy(Function.prototype.constructor, {
      apply() {
        throw new Error('Dynamic code execution is not allowed');
      },
      construct() {
        throw new Error('Dynamic code execution is not allowed');
      },
    });
    const fnProtos = [
      Function.prototype,
      Object.getPrototypeOf(async function () {}),
      Object.getPrototypeOf(function* () {}),
      Object.getPrototypeOf(async function* () {}),
    ];
    for (const proto of fnProtos) {
      if (proto) {
        Object.defineProperty(proto, 'constructor', {
          value: blockedFunctionCtor,
          writable: false,
          configurable: false,
          enumerable: false,
        });
      }
    }
    Object.defineProperty(globalThis, 'Function', {
      value: blockedFunctionCtor,
      writable: false,
      configurable: false,
      enumerable: false,
    });
    const origToString = Function.prototype.toString;
    Function.prototype.toString = function () {
      try {
        const desc = Object.getOwnPropertyDescriptor(this, 'name');
        const fnName = this && this.name ? this.name : '';
        return desc && desc.configurable
          ? origToString.apply(this)
          : 'function ' + fnName + '() { [native code] }';
      } catch (_) {
        return 'function () { [native code] }';
      }
    };
    Object.freeze(lx.utils.crypto);
    Object.freeze(lx.utils.buffer);
    Object.freeze(lx.utils.zlib);
    Object.freeze(lx.utils);
    Object.freeze(lx);
    Object.defineProperty(globalThis, 'lx', {
      value: lx,
      writable: false,
      configurable: false,
      enumerable: true,
    });
    Object.freeze(globalThis.console);
    for (const key of [
      '__lx_http_native',
      '__lx_sleep_native',
      '__lx_md5',
      '__lx_aes_encrypt',
      '__lx_rsa_encrypt',
      '__lx_random_bytes',
      '__lx_zlib_inflate',
      '__lx_zlib_deflate',
      '__lx_buf_from',
      '__lx_buf_to_string',
      '__lx_b64_encode_latin1',
      '__lx_b64_decode_latin1',
    ]) {
      try {
        delete globalThis[key];
      } catch (_) {}
    }
  } catch (_) {}
})();
"#;
