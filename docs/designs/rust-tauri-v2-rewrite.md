# 1Music v2 — Rust Core & Tauri v2 Desktop Rewrite

*   **Author:** 1ming
*   **Status:** Proposed
*   **Date:** 2026-12-05

--------------------------------------------------------------------------------

## Overview

1Music v2 replaces the current Electron + Vue fork of `lx-music-desktop` with a clean-slate desktop application built on the same architecture as `1Paper` and `1Question`: a Rust backend engine (`core/`), a Tauri v2 macOS-first desktop shell (`desktop/`), and a React/TypeScript UI (`web/`) that strictly follows `DESIGN_LANGUAGE.md` v3.1.

The rewrite narrows 1Music to its core job—searching across platforms, downloading lossless audio with embedded cover art and lyrics, keeping community music sources automatically synced and health-checked, playing tracks with an Apple Music-style synced lyrics stage, maintaining a single `收藏` (Saved) list, and exposing a local Open API—while cutting legacy bloat, replacing the app icon with a 1Product faceted prism mark, restricting localization to Simplified Chinese and English, and reducing Settings to three essential controls.

## The Problem

Using the current Electron-based 1Music v0.1.0-r2 revealed six structural defects that cannot be fixed cleanly by incremental patching on top of the upstream Electron codebase:

1.  **Heavy footprint and runtime lag**: Shipping Chromium, Node.js, Webpack bundles, and 7 MB of unused audio impulse `.wav` files produces ~135 MB macOS `.dmg` installers, slow cold startup, and high idle memory usage.
2.  **No automated source health verification or ranking**: Auto-syncing 30–48 scripts from `pdone/lx-music-source`, `guoyue2010/lxmusic-`, and `wzh15802/lxmusic` populates the list, but dead, rate-limited, or platform-broken scripts are not probed or demoted automatically. Users still hit dead sources manually.
3.  **Silent or opaque playback failures**: When URL resolution fails, returns an expired/403 link, or audio decoding fails, playback can stall at `00:00` without clearly stating the failure cause, which fallback sources were attempted, or offering direct recovery actions.
4.  **Over-engineered Settings and legacy feature bloat**: The upstream 16-section Settings screen, audio DSP effects, floating desktop lyric window, LAN multi-device sync, Discover/Leaderboard browsing, and complex playlist utilities add cognitive overhead and maintenance surface unrelated to a download-first music tool.
5.  **Excess localization maintenance**: Carrying Traditional Chinese, Korean, and other unused locale bundles creates broken keys and unnecessary translation maintenance when the target product only needs Simplified Chinese (`zh-CN`) and English (`en`).
6.  **Mismatched app icon**: The current thin-stroke line-art note icon looks visually weak and does not match the 1Product faceted geometric prism icon language established by `1Question`.

## Goals

*   **Small binary and low runtime overhead**: Build on Rust (`core/`) + Tauri v2 (`desktop/`) + React/TypeScript (`web/`) using macOS WKWebView, targeting a macOS `.dmg` under 25 MB (arm64 and x64) with fast cold start and low idle RAM.
*   **Automatic 3-repo source sync with per-`(source, platform)` health checks**: Sync `.js` scripts (including ZIP-archived scripts in `guoyue2010/lxmusic-` and root scripts in `wzh15802/lxmusic`) inside Rust, execute them in an embedded lightweight JS sandbox, probe real audio URL reachability (`HEAD`/byte-range check, excluding HTML/403/short preview stubs), cache health scores per `(source, platform)`, and automatically fail over to the next healthy source during both playback and download.
*   **Download-first lossless pipeline in Rust**: Support single-track and batch downloads to `~/Downloads/1Music` (user-configurable) with hardcoded optimal defaults: quality cascade `flac24bit → flac → 320k → 128k`, cross-source fallback on failure, concurrent streaming via `reqwest`, and native Rust cover/lyric/tag embedding via `lofty`.
*   **Structured playback failure feedback**: Centralize playback state and URL resolution errors so every playback failure surfaces a clear reason (e.g., all sources failed, copyright/VIP restricted, HTTP timeout, audio decode error), lists fallback attempts, and offers immediate one-click recovery (retry/switch source or download).
*   **Apple Music-style lyrics and playback detail stage**: Preserve and refine the fluid album-art background, spring cover art, left-aligned optical-blur synced lyrics, single-line active sweep, and click-to-seek behavior on top of `DESIGN_LANGUAGE.md` v3.1.
*   **Focused feature set**: Keep Search (multi-platform aggregation across `kw`, `kg`, `tx`, `wy`, `mg`), Download Center, `收藏` (Saved), Apple Music playback detail, and the local Open API HTTP server.
*   **Minimalist Settings**: Restrict Settings to 3 user-facing controls: Download Directory, Language (`中文 / English`), and Appearance (`System / Light / Dark`). Hardcode all other optimal behaviors.
*   **Bilingual localization only**: Ship strictly `zh-CN` and `en` with typed translation keys so raw key strings cannot leak into the UI.
*   **1Product prism app icon**: Design a new 1024×1024 vector-sourced icon using the `#eef5ff` squircle base and 4-tone faceted cool-blue palette (`#ffffff`, `#85c6f8`, `#4599f5`, `#205cf0`) matching `1Question`, exported to `.icns` and all required Tauri icon sizes.

## Non-Goals

*   **Audio DSP effects**: No equalizer, convolution reverb, stereo panner, pitch shifter, or bundled `.wav` impulse files.
*   **Floating desktop lyrics window**: No separate always-on-top transparent lyric window (`renderer-lyric`).
*   **LAN / WebSocket multi-device sync**: No peer-to-peer or server sync module.
*   **Discover pages**: No SongList browsing or Leaderboard/Charts pages.
*   **Complex playlist and local library management**: No multi-playlist folders, external playlist auto-update, duplicate scanners, or local disk music indexing beyond the single `收藏` (Saved) list.
*   **Granular customization settings**: No font pickers, window-size presets, control-button side toggles, hotkey remapping matrices, OCD flags, backup/migration wizards, or startup agreement/changelog modals.
*   **Additional languages**: No `zh-tw`, `ko-kr`, or other locales beyond `zh-CN` and `en`.
*   **Mobile or hosted web deployment**: Desktop-only (macOS arm64 & x64 primary release targets; cross-platform Rust/Tauri compatibility preserved where free).

## Critical User Journeys (CUJs)

### CUJ 1: Cold Launch, Auto-Sync & Health-Ranked Source Readiness

*   **Given**: A fresh install of 1Music v2 on macOS with network access and zero manual configuration.
*   **When**: The user launches 1Music.
*   **Then**: The main window opens within ~1 second directly to the Search stage (no legal wall or changelog popup). In the background, Rust `core` syncs scripts from `pdone/lx-music-source`, `guoyue2010/lxmusic-` (including `yinyuan.zip`), and `wzh15802/lxmusic` with mirror fallback, loads valid scripts into the embedded JS sandbox, runs rate-limit-safe lightweight health checks to rank working `(source, platform)` pairs, and caches health scores locally so subsequent launches start with known-good sources immediately.

### CUJ 2: Search & One-Click Lossless Download

*   **Given**: At least one healthy synced source is available for the requested platform or cross-platform fallback.
*   **When**: The user searches for a track (e.g., `"晴天"`) and clicks the row download button (or multi-selects tracks and triggers batch lossless download).
*   **Then**: 1Music resolves the highest available quality following `flac24bit → flac → 320k → 128k` (automatically switching to the next healthy source if the top-ranked source returns an error, 403, or invalid audio stream), streams the file into the configured Download Directory (`~/Downloads/1Music` by default), embeds cover art, metadata tags, and synced lyrics natively via Rust `lofty` before marking the task `Completed`, and updates real-time progress and speed in the Download Center.

### CUJ 3: Playback, Apple Music Lyrics & Explicit Failure Recovery

*   **Given**: The user selects a track from Search, `收藏`, or Download Center to play.
*   **When**: The top-ranked source fails to resolve a playable audio URL or the stream returns an HTTP/decode error.
*   **Then**: Rust `core` automatically tries the next ranked healthy sources for that platform (and cross-platform match if enabled by default), updating a subtle resolving status while trying. If a working stream is found, playback starts and the Apple Music lyrics detail page renders fluid cover-art ambiance and synced lyrics. If all candidate sources fail, playback stops cleanly and displays a structured failure toast/banner explaining the concrete cause (e.g., copyright restriction, timeout, or all N sources failed) with one-click Retry and Download actions—never stalling silently at `00:00`.

### CUJ 4: Saved (`收藏`) Collection

*   **Given**: The user finds tracks in Search or currently playing in the PlayBar / PlayDetail.
*   **When**: The user clicks the heart/save action on a track and later navigates to `收藏`.
*   **Then**: The track is persisted locally in Rust storage, immediately visible in `收藏` with one-click play, single lossless download, batch lossless download, and remove actions.

### CUJ 5: Minimal Settings & Local Open API Control

*   **Given**: 1Music v2 is running.
*   **When**: The user opens Settings to change the download directory, switch between `中文` and `English`, or switch between `System / Light / Dark` appearance—or an external local tool sends HTTP requests to the local Open API (`127.0.0.1:23330`).
*   **Then**: All 3 Settings changes take effect immediately and persist across restarts with zero extra knobs; the local Open API returns current player status/lyrics and executes playback/collection commands against the same Rust playback state machine.

--------------------------------------------------------------------------------

## Technical Plan (Architecture)

1Music v2 follows the same three-layer workspace architecture used in `1Paper` (`next-rust`) and `1Question`: a Rust core service (`core/`), a thin Tauri v2 desktop wrapper (`desktop/`), and a React/TypeScript frontend (`web/`) compiled into static assets served by `core/`.

```text
+-----------------------------------------------------------------------------+
|  desktop/ (Tauri v2 Shell — macOS arm64 / x64, WKWebView, ~12–20 MB DMG)    |
|  - Manages packaged 1music-core lifecycle & graceful shutdown               |
|  - Native macOS window chrome, folder picker dialog, "Reveal in Finder"     |
+--------------------------------------+--------------------------------------+
                                       | http://127.0.0.1:<app-port> (REST + SSE)
                                       v
+-----------------------------------------------------------------------------+
|  core/ (Rust — tokio + axum + reqwest + rquickjs + lofty + rusqlite)        |
|                                                                             |
|  +-----------------------+    +------------------------------------------+  |
|  | Web Static & App API  |    | Local Open API (127.0.0.1:23330)         |  |
|  | /api/search           |    | /status, /lyric, /lyric-all, /play,      |  |
|  | /api/play, /api/stream|    | /pause, /skip-next, /skip-prev, /seek,   |  |
|  | /api/downloads        |    | /collect, /uncollect,                    |  |
|  | /api/saved            |    | /subscribe-player-status (SSE)           |  |
|  | /api/settings         |    +---------------------+--------------------+  |
|  | /api/sources, /events |                          |                       |
|  +-----------+-----------+                          |                       |
|              |                                      |                       |
|              v                                      v                       |
|  +-----------------------+    +------------------------------------------+  |
|  | Player State Machine  |<-->| Source Router & Health Engine            |  |
|  | - Single truth state  |    | - Per-(source_id, platform) health score |  |
|  | - Range audio proxy   |    | - Lazy budgeted probing + cooldown       |  |
|  | - Structured failures |    | - HTTP Range 4KB + MIME + size verifier  |  |
|  +-----------+-----------+    +---------------------+--------------------+  |
|              |                                      |                       |
|              v                                      v                       |
|  +-----------------------+    +------------------------------------------+  |
|  | Download & Tag Engine |    | Source Sync & QuickJS Sandbox            |  |
|  | - 4-worker pool       |    | - 3 GitHub repos + jsDelivr + ZIP unpack |  |
|  | - flac24bit->128k     |    | - rquickjs isolated runtimes (32MB cap)  |  |
|  | - Atomic .part rename |    | - globalThis.lx v2.0.0 Rust host shims   |  |
|  | - lofty cover+lyrics  |    +------------------------------------------+  |
|  +-----------+-----------+                                                  |
|              |                                                              |
|              v                                                              |
|  +-----------------------------------------------------------------------+  |
|  | Platform Search & Lyric Clients (Rust native: kw, kg, tx, wy, mg)     |  |
|  +-----------------------------------------------------------------------+  |
|              |                                                              |
|              v                                                              |
|  +-----------------------------------------------------------------------+  |
|  | SQLite Store (1music.db): settings, saved, downloads, source_health   |  |
|  +-----------------------------------------------------------------------+  |
+-----------------------------------------------------------------------------+
```

### 1. Rust Core Service & Tauri v2 Shell (`core/` + `desktop/`)

*   **Process model**: Identical to `1Paper/next-rust/desktop/src/packaged_core.rs`. `desktop/` starts `1music-core` bound to an ephemeral loopback port (`127.0.0.1:0`), passes `app_data_dir` and default `download_dir` (`~/Downloads/1Music`), waits for `/api/health`, and opens a Tauri `WebviewWindow` pointed at `http://127.0.0.1:<app-port>` with navigation locked to that origin.
*   **Native desktop bridges**: Folder selection (`rfd` or Tauri dialog plugin) and opening a downloaded file/folder in Finder (`open::that` / `Command::new("open").arg("-R")`) are exposed through small Tauri commands or core endpoints; all music, network, and storage logic stays inside `core/` so `core/` can be unit- and integration-tested headlessly via `cargo test`.
*   **Storage (`core/src/storage.rs`)**: Single SQLite database (`1music.db` via `rusqlite` with `bundled` feature and WAL mode) storing four tables:
    1.  `settings` — strictly 3 persisted keys (`download_dir`, `language`, `appearance`).
    2.  `saved_tracks` — single `收藏` (Saved) collection with track metadata and insertion timestamp.
    3.  `download_tasks` — persistent download queue, progress, target quality, resolved quality, final `file_path`, and failure reason.
    4.  `source_scripts` & `source_health` — synced `.js` payloads, content SHA-256 hashes, repo metadata, and per-`(source_id, platform)` health records.

### 2. 3-Repo Auto-Sync & Embedded QuickJS Sandbox (`core/src/sources/`)

*   **Auto-Sync (`sync.rs`)**: Reimplements the verified 3-repo sync pipeline in Rust (`reqwest` + `zip` crate):
    *   `pdone/lx-music-source`: GitHub Contents API with `data.jsdelivr.com` flat-tree mirror fallback; fetches `<dir>/latest.js`.
    *   `guoyue2010/lxmusic-`: version directory check → root `.js` check → root `.zip` (`yinyuan.zip`) in-memory extraction with entry count (50) and entry size (2 MB) caps.
    *   `wzh15802/lxmusic`: subfolder check → root `.js` fallback (capped at 16 scripts).
    *   Mirror cascade for raw fetches: `raw.githubusercontent.com` → `gh-proxy.org` → `fastly.jsdelivr.net`. Every payload is validated for `/* ... */` header metadata and `lx` API references before accepting, preventing HTML challenge pages from poisoning sync state.
*   **QuickJS Host Sandbox (`sandbox.rs`)**: Uses `rquickjs` (statically linked QuickJS, ~1.5 MB) to execute community LX Music v2.0.0 `.js` scripts without Node.js or Electron.
    *   Exposes the exact `globalThis.lx` contract observed in upstream `preload.js`: `EVENT_NAMES`, `lx.on`, `lx.send`, `lx.request` (bridged to async Rust `reqwest` with abort cancellation and proxy support), `lx.utils.crypto` (`aesEncrypt`, `rsaEncrypt`, `randomBytes`, `md5`), `lx.utils.buffer` (`from`, `bufToString`), `lx.utils.zlib` (`inflate`, `deflate`), `lx.currentScriptInfo`, `lx.version = "2.0.0"`, `lx.env = "desktop"`.
    *   Isolation guards: each script runs in its own QuickJS runtime with a 32 MB memory limit and a 12-second wall-clock timeout per `musicUrl` request. Scripts that throw during init or depend on unsupported Node/DOM APIs are quarantined with an error reason rather than crashing the app.

### 3. Per-`(source, platform)` Health Scoring & Automatic Failover (`health.rs`)

*   **Health state model**: Tracked per `(source_id, platform)` tuple (`kw`, `kg`, `tx`, `wy`, `mg`), storing `score` (`0.0–100.0`), `consecutive_failures`, `cooldown_until`, `avg_latency_ms`, `last_ok_at`, and `last_error`.
*   **Rate-limit-safe probing**:
    *   Startup never blasts all 30+ sources simultaneously.
    *   When a platform has fewer than 2 fresh healthy sources (TTL 30 minutes), a background worker probes candidate scripts at concurrency 2, stopping as soon as 2 verified healthy sources exist for that platform.
    *   Every real playback or download success/failure immediately updates the `(source_id, platform)` score and sets exponential backoff cooldowns (`2m → 10m → 30m`) on repeated failures.
*   **Stream verification (preventing false positives)**:
    *   Before accepting a URL returned by a script, `core` issues a `GET` with `Range: bytes=0-4095` (6s timeout) and rejects the URL if:
        *   HTTP status is not `200` or `206`;
        *   `Content-Type` is `text/html`, `application/json`, or `text/plain`;
        *   reported total size (`Content-Range` or `Content-Length`) is below 200 KB (filtering out 30-second VIP preview clips and empty stubs);
        *   header magic bytes indicate non-audio payloads.
*   **Failover router**:
    *   Resolves a track by iterating candidates ordered by `(is_cooldown_expired, health_score DESC, repo_priority DESC, avg_latency_ms ASC)`.
    *   If every healthy source on the track's native platform fails, `core` runs a cross-platform search match (normalized title + artist + duration within ±5s) on the other platforms and retries their ranked healthy sources.
    *   Every failed attempt appends a structured `AttemptTrace { source_name, platform, quality, failure_kind, detail }` so failure diagnostics are complete.

### 4. Native Rust Platform Clients (`core/src/platforms/`)

*   Search, lyric fetching (original + translation + word-by-word timestamps where available), and cover-art metadata for `kw`, `kg`, `tx`, `wy`, and `mg` are implemented directly in Rust using `reqwest` and `serde_json`, eliminating the entire upstream Webpack renderer SDK bundle.
*   Aggregate search queries all 5 platforms concurrently with per-platform 5-second timeouts, deduplicating and ranking results cleanly without blocking on a single slow upstream.

### 5. Playback State Machine, Stream Proxy & Failure Feedback (`core/src/player/`)

*   **Audio playback path**: `core` exposes a short-lived localhost streaming proxy (`/api/stream/:token`) that forwards `Range` requests with platform-required `Referer` / `User-Agent` headers into the Tauri WKWebView `<audio>` element.
    *   Using WKWebView `<audio>` preserves macOS CoreAudio device handoff (e.g., AirPods switching), system Media Keys (`MediaSession`), and native hardware decoding for FLAC/MP3/M4A without writing custom `cpal` CoreAudio hotplug code, while the Rust proxy ensures CORS never blocks audio and HTTP errors/truncation are intercepted deterministically in Rust.
*   **Structured failure contract**:
    *   `PlayerState` transitions cleanly through `Idle → Resolving { trying_source } → Playing | Paused | Failed { code, summary, attempts, recoverable_actions }`.
    *   Failure codes distinguish `ALL_SOURCES_FAILED`, `COPYRIGHT_RESTRICTED`, `PREVIEW_ONLY_REJECTED`, `NETWORK_TIMEOUT`, and `STREAM_DECODE_ERROR`.
    *   When playback fails, the UI immediately clears any loading state, never stalls at `00:00`, shows a structured toast + inline failure banner in both PlayBar and PlayDetail with the exact reason and attempted fallback count, and provides one-click **Retry / Cross-Source Search** and **Try Download** actions.

### 6. Native Rust Download & Tagging Engine (`core/src/download/`)

*   Hardcoded optimal defaults (no Settings bloat):
    *   Preferred quality cascade: `flac24bit → flac → 320k → 128k` (automatically downgrading when lossless is unavailable).
    *   Concurrency: 4 parallel downloads.
    *   Filename format: `<Song> - <Artist>.<ext>` with strict path sanitization (strips path separators, control chars, leading/trailing dots/spaces).
    *   Always embeds cover art, ID3v2/Vorbis/MP4 tags, and synced lyrics natively using `lofty` BEFORE marking a task `Completed`.
*   Downloads stream to `<target>.part` and atomically rename on completion + tag write; failed or cancelled tasks clean up partial files cleanly.
*   Progress (bytes, percentage, speed) pushes to the UI over `/api/events` SSE at 250ms throttle intervals.

### 7. Local Open API (`core/src/openapi.rs`)

*   Bound strictly to `127.0.0.1:23330` (loopback-only, never exposed on LAN).
*   Implements upstream LX Music Open API routes (`/status`, `/lyric`, `/lyric-all`, `/play`, `/pause`, `/skip-next`, `/skip-prev`, `/seek`, `/collect`, `/uncollect`, `/subscribe-player-status` SSE) backed directly by `PlayerState` and `saved_tracks`, preserving compatibility with existing Raycast, Alfred, and OBS integrations.
*   If port `23330` is occupied by another process, `1music-core` logs a warning and continues startup without blocking the desktop app.

### 8. Minimalist Bilingual UI & 1Product Prism Icon (`web/` + `desktop/icons/`)

*   **Design system**: Implements `DESIGN_LANGUAGE.md` v3.1 (Cool Sky Daylight + Obsidian Dark dual-track CSS tokens, 5-level surface hierarchy, single solid primary CTA per stage).
*   **Navigation (4 items)**: `检索 / Search`, `下载 / Downloads`, `收藏 / Saved`, `设置 / Settings`.
*   **Top bar**: Compact search pill (when outside focal stage) + subtle source health pill (`N 源可用` / `N healthy`, clickable for manual sync/re-probe).
*   **Settings (strictly 3 interactive controls)**:
    1.  Download Directory (path display + `更改目录…` / `Choose…` + `打开目录` / `Reveal`).
    2.  Language (`中文` / `English`, strictly typed i18n dictionary with compile-time missing-key errors).
    3.  Appearance (`跟随系统 / 浅色 / 深色` synced bidirectionally with the bottom-left sidebar moon/sun toggle).
    *   Quiet read-only footer note displaying synced source count and local Open API endpoint (`http://127.0.0.1:23330`).
*   **Apple Music Playback Detail Stage**: Fluid blurred album-art backdrop, spring-scaled cover art, left-aligned bold optical-blur synced lyrics with single-line active sweep and click-to-seek, dark luminous transport controls (`color-scheme: dark` isolated from Light Mode), and explicit failure recovery card if a track fails to play.
*   **App Icon (`desktop/icons/icon.svg`)**: 1024×1024 `#eef5ff` squircle (`rx="208"`) containing a faceted isometric music-prism mark using `1Question`'s exact 4-tone cool-blue plane palette (`#ffffff`, `#85c6f8`, `#4599f5`, `#205cf0`), rendered via `tauri icon` / build script into `.icns` and all required PNG sizes.

--------------------------------------------------------------------------------

## Alternatives Considered

### Alternative A: Continue patching the Electron + Vue 3 `lx-music-desktop` fork

*   **Pros**: Preserves upstream Node.js preload compatibility for community `.js` scripts and existing multi-platform renderer SDKs without rewriting them in Rust.
*   **Cons**: Ships Chromium + Node.js (~135 MB macOS DMG), keeps high idle memory and slow Webpack build cycles, and remains coupled to upstream multi-playlist, multi-window, and 16-tab Settings scaffolding.
*   **Reason for Rejection**: Rejected by author: package size, runtime lag, and legacy complexity cannot be resolved cleanly on top of the Electron fork; 1Music must move to the Rust Core + Tauri v2 + React/TS stack used in `1Paper` and `1Question`.

### Alternative B: Pure Rust native GUI (GPUI / Iced / egui) instead of Tauri v2 + React/TS

*   **Pros**: Removes WebView completely and keeps 100% of frontend and backend code in Rust.
*   **Cons**: High engineering and maintenance cost for macOS CJK IME composition, system font fallback, `DESIGN_LANGUAGE.md` v3.1 glass surfaces and Cool Sky gradients, Apple Music optical-blur synced lyrics, and breaks design-token parity with `1Paper` and `1Question`.
*   **Reason for Rejection**: Rejected by author: confirmed reusing `1Paper` / `1Question`'s Rust Core + Tauri v2 + React/TS split so Rust owns all backend/engine logic while macOS WKWebView renders the 1Product UI.

### Alternative C: Pure Rust source parsers only (removing JS execution for community sources)

*   **Pros**: Eliminates the embedded JS runtime (~1.5 MB binary savings) and avoids maintaining `globalThis.lx` host bindings.
*   **Cons**: Cannot load or auto-update community `.js` scripts from `pdone/lx-music-source`, `guoyue2010/lxmusic-`, and `wzh15802/lxmusic`, turning every third-party music API rotation into a manual Rust app release.
*   **Reason for Rejection**: Automatic syncing from the 3 GitHub `.js` source repositories is a core product requirement; embedding QuickJS (`rquickjs`) inside Rust satisfies that requirement without Node.js or Electron.

### Alternative D: Pure Rust audio output (`symphonia` + `cpal`/`rodio`) instead of Rust Range Proxy + WKWebView `<audio>`

*   **Pros**: Decodes uncommon codecs (`.ape`, `.ogg`) natively and decouples audio decoding from WebView lifecycle.
*   **Cons**: Requires custom macOS CoreAudio hotplug/sample-rate handling (e.g., AirPods switching), custom macOS `MPNowPlayingInfoCenter` media-key integration, and custom seek/buffering code. In contrast, macOS WKWebView `<audio>` fed through our localhost Rust Range proxy supports `.flac`, `.mp3`, and `.m4a` natively with automatic CoreAudio handoff while Rust still controls headers and intercepts HTTP/size/MIME failures.
*   **Reason for Rejection**: Higher macOS audio-driver maintenance risk for minimal practical gain across target FLAC/MP3/M4A formats; can be revisited later only if lossless `.ape` playback becomes a concrete requirement.

### Alternative E: Full-fleet startup probing of all 30+ synced sources

*   **Pros**: Produces a complete health status matrix across every script immediately after launch.
*   **Cons**: Issuing 30+ concurrent requests against community-hosted free APIs on every launch triggers IP rate limits/bans and degrades cold-start responsiveness.
*   **Reason for Rejection**: Replaced with lazy, concurrency-2 budgeted probing (stop once 2 verified healthy sources exist per platform, 30-minute TTL, `2m → 10m → 30m` failure cooldowns) persisted in SQLite.

--------------------------------------------------------------------------------

## Non-Functional Requirements

*   **Security & Sandboxing**:
    *   Each community `.js` script executes inside an isolated QuickJS runtime with a 32 MB heap cap and 12-second request timeout, with no filesystem, shell, or arbitrary environment access—only the narrow `globalThis.lx` API (`request`, `crypto`, `buffer`, `zlib`).
    *   `1music-core` app API and local Open API (`127.0.0.1:23330`) bind strictly to loopback (`127.0.0.1`), never `0.0.0.0`.
    *   Downloaded filenames strip path separators, null/control characters, and `.`/`..` segments to prevent directory traversal outside `download_dir`.
*   **Performance & Footprint**:
    *   macOS release DMG target: < 25 MB (arm64 and x64) with `opt-level = "s"`, `lto = "thin"`, `strip = "symbols"`.
    *   Cold start to interactive Search stage: < 1.5 seconds on Apple Silicon.
    *   Aggregate search fan-out across 5 platforms with per-platform 5-second timeouts so one slow upstream cannot block results.
    *   SSE progress updates throttled to 250ms to prevent UI re-render churn during 4-way concurrent lossless downloads.
*   **Packaging, Signing & Migration**:
    *   macOS GitHub Actions workflow builds both `aarch64-apple-darwin` and `x86_64-apple-darwin` DMGs, ad-hoc signs both `.app` bundles (`codesign --force --deep --sign -`), verifies with `codesign --verify --deep --strict`, and publishes `SHA256SUMS.txt`.
    *   Clean cutover inside `yimingwu425/1Music`: archive or remove the legacy Electron/Vue source tree on a dedicated branch before merging the Rust/Tauri v2 workspace (preserving `DESIGN_LANGUAGE.md` and `README.md`, with existing `v0.1.0-r2` tag intact on GitHub as the rollback point).

--------------------------------------------------------------------------------

## Detailed Implementation Plan

### Target Files to Create, Modify, or Delete

#### A. Legacy Electron Tree Removal (Delete)

1.  **`src/`, `build-config/`, `resources/`, `package.json`, `package-lock.json`, `tsconfig.json`, `.eslintrc.cjs` (Delete)**
    *   **Type / Scope**: Legacy Electron + Vue 3 application tree and Webpack/electron-builder configs.
    *   **Proposed Changes**: Remove the entire upstream Electron/Vue codebase on the rewrite branch (`feat/rust-v2`) once the new `core/`, `desktop/`, and `web/` workspace is ready, preserving `DESIGN_LANGUAGE.md`, `LICENSE`, `.gitignore`, `.github/workflows/release.yml`, and `README.md`. Existing tag `v0.1.0-r2` remains on GitHub as the rollback baseline.

#### B. Rust Workspace & Core Engine (`core/`)

2.  **`Cargo.toml` (Create)**
    *   **Type / Scope**: Cargo workspace manifest.
    *   **Proposed Changes**: Declare workspace members `["core", "desktop"]`, shared workspace package metadata, and release profile (`opt-level = "s"`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`).

3.  **`core/Cargo.toml` (Create)**
    *   **Type / Scope**: Rust core crate manifest (`1music-core`).
    *   **Proposed Changes**: Depend on `tokio` (`full`), `axum` (`0.8`), `tower-http` (`fs`, `cors`), `reqwest` (`rustls-tls` or `native-tls`, `json`, `stream`), `serde` + `serde_json`, `rusqlite` (`bundled`), `rquickjs` (`futures`, bundled QuickJS), `lofty` (native FLAC/MP3/M4A tagging + cover + lyrics), `zip` (`default-features = false`, `deflate`), `flate2`, `aes`, `cbc`, `ecb`, `rsa`, `md-5`, `sha2`, `hex`, `base64`, `getrandom`, `futures-util`, `tokio-stream`, `tracing`, `tracing-subscriber`, `thiserror`, `uuid`.

4.  **`core/src/lib.rs` & `core/src/main.rs` (Create)**
    *   **Type / Scope**: Core library entrypoint and standalone `1music-core` binary.
    *   **Proposed Changes**: Parse CLI/env args (`--host 127.0.0.1`, `--port 0`, `--data-dir`, `--download-dir`, `--web-dist`, `--openapi-port 23330`). Initialize `Storage`, `SourceManager`, `DownloadManager`, `PlayerState`, and `AppState`. Start the main `axum` server (serving `/api/*` + static `web/dist`), spawn the loopback Open API server on `127.0.0.1:23330` (non-fatal warning if port occupied), trigger background 3-repo sync + lazy health warmup, and print `READY http://127.0.0.1:<port>` for `desktop/src/packaged_core.rs`.

5.  **`core/src/models.rs` (Create)**
    *   **Type / Scope**: Shared domain types and API schemas.
    *   **Proposed Changes**: Define `Platform` (`Kw | Kg | Tx | Wy | Mg`), `Quality` (`Flac24Bit | Flac | Mp3320k | Mp3128k`), `Track`, `LyricBundle { lyric, tlyric, rlyric, lxlyric }`, `AppSettings { download_dir, language: ZhCn | En, appearance: System | Light | Dark }`, `SourceScriptMeta`, `SourceHealthRecord`, `AttemptTrace`, `PlaybackFailure { code, summary, attempts, actions }`, `PlayerSnapshot`, `DownloadTask`, and `ServerEvent` (SSE union).

6.  **`core/src/storage.rs` (Create)**
    *   **Type / Scope**: SQLite persistence layer (`1music.db`, WAL mode).
    *   **Proposed Changes**: Initialize schema migrations for `settings`, `saved_tracks`, `download_tasks`, `source_scripts`, and `source_health`. Expose typed CRUD methods: `get_settings()`, `update_settings(patch)`, `list_saved()`, `upsert_saved(track)`, `remove_saved(track_id)`, `list_downloads()`, `upsert_download(task)`, `remove_downloads(ids)`, `upsert_source_script(...)`, `prune_stale_sources(...)`, `get_health_map()`, and `record_health_result(source_id, platform, outcome, latency_ms)`.

7.  **`core/src/sources/sync.rs` (Create)**
    *   **Type / Scope**: 3-repo GitHub auto-sync engine.
    *   **Proposed Changes**: Implement `sync_all_repos(repos, storage, event_tx)` supporting `pdone/lx-music-source`, `guoyue2010/lxmusic-` (version dirs → root `.js` → in-memory `.zip` extraction via `zip` crate with 50-entry / 2 MB caps), and `wzh15802/lxmusic` (subfolder → root `.js` fallback capped at 16). Include `data.jsdelivr.com` flat-tree fallback when GitHub Contents API returns 403/rate-limit, raw mirror cascade (`raw.githubusercontent.com` → `gh-proxy.org` → `fastly.jsdelivr.net`), script payload validation (`/* ... */` + `lx` reference check), SHA-256 deduplication, and safe stale-script pruning (never pruning on fallback listings).

8.  **`core/src/sources/sandbox.rs` (Create)**
    *   **Type / Scope**: Embedded QuickJS (`rquickjs`) runtime hosting LX Music v2.0.0 `.js` scripts.
    *   **Proposed Changes**: Implement `JsSourceWorker` spawning a dedicated thread/runtime per active script (32 MB heap cap, 12s timeout). Inject `globalThis.lx` (`EVENT_NAMES`, `on`, `send`, async `request` via `reqwest` with proxy & abort handle, `utils.crypto.{aesEncrypt, rsaEncrypt, randomBytes, md5}`, `utils.buffer.{from, bufToString}`, `utils.zlib.{inflate, deflate}`, `currentScriptInfo`, `version: "2.0.0"`, `env: "desktop"`). Expose `init_script(raw_js) -> Result<DeclaredCapabilities>` and `resolve_url(platform, track, quality) -> Result<String>`. Quarantine scripts that fail init or throw unhandled exceptions with structured error messages.

9.  **`core/src/sources/health.rs` (Create)**
    *   **Type / Scope**: Per-`(source_id, platform)` health scorer, stream validator, and failover router.
    *   **Proposed Changes**:
        *   Implement `verify_audio_url(client, url, headers) -> Result<VerifiedStream, FailureKind>` performing `GET` with `Range: bytes=0-4095` (6s timeout), rejecting non-`200/206`, `text/html`/`application/json`/`text/plain` MIME types, total size < 200 KB (30s preview clips), and non-audio header bytes.
        *   Implement `lazy_warmup_probe(...)` running at concurrency 2, stopping once ≥ 2 fresh healthy sources (30m TTL) exist per platform, applying exponential cooldowns (`2m → 10m → 30m`) on consecutive failures.
        *   Implement `resolve_with_failover(track, preferred_qualities) -> Result<ResolvedAudio, PlaybackFailure>` iterating ranked candidates on the native platform, then falling back to cross-platform matched tracks across remaining platforms, collecting every failed step into `Vec<AttemptTrace>`.

10. **`core/src/platforms/{mod.rs, kw.rs, kg.rs, tx.rs, wy.rs, mg.rs, matcher.rs}` (Create)**
    *   **Type / Scope**: Native Rust search, lyric, and cover-art clients for all 5 music platforms plus cross-platform track matching.
    *   **Proposed Changes**: Implement `PlatformClient` trait (`search(query, page, limit)`, `fetch_lyric(track)`, `fetch_pic(track)`) for `kw` (Kuwo), `kg` (Kugou), `tx` (QQ), `wy` (NetEase), and `mg` (Migu) using `reqwest`. Implement `aggregate_search(query, platform_filter, page)` with 5-second per-platform timeouts and result deduplication. Implement `matcher.rs` to find cross-platform equivalents by normalized title, artist token overlap, and duration within ±5s.

11. **`core/src/player/{mod.rs, state.rs, proxy.rs}` (Create)**
    *   **Type / Scope**: Canonical playback state machine and authenticated localhost Range audio proxy.
    *   **Proposed Changes**:
        *   `state.rs`: Hold `PlayerSnapshot` (`status: Idle | Resolving | Playing | Paused | Failed`, current `Track`, `LyricBundle`, `progress`, `duration`, `volume`, `play_mode`, `failure: Option<PlaybackFailure>`, `stream_token`, `resolved_source_name`, `resolved_quality`), broadcast deltas to `/api/events` and Open API SSE channels.
        *   `proxy.rs`: Serve `GET /api/stream/:token` forwarding client `Range` headers to the resolved upstream URL with platform-specific `Referer`/`User-Agent`, converting upstream network/HTTP errors into structured `PlayerState::Failed` events.

12. **`core/src/download/{mod.rs, manager.rs, metadata.rs}` (Create)**
    *   **Type / Scope**: Concurrent lossless download queue and native audio tagger.
    *   **Proposed Changes**:
        *   `manager.rs`: Hardcoded 4-worker `tokio::sync::Semaphore` pool, quality cascade `flac24bit → flac → 320k → 128k` via `health::resolve_with_failover`, streaming writes to `<sanitized_name>.part`, 250ms throttled SSE progress updates, cancel/pause/retry/remove controls, and atomic rename only after `metadata::embed_all` completes.
        *   `metadata.rs`: Use `lofty` to write Title, Artist, Album, cover art (fetched & validated JPEG/PNG), and synced lyrics (`USLT`/`SYLT`, `LYRICS`, `©lyr`) directly into downloaded FLAC/MP3/M4A files.

13. **`core/src/api.rs` & `core/src/openapi.rs` (Create)**
    *   **Type / Scope**: Internal REST/SSE API router (`api.rs`) and LX-compatible loopback Open API server (`openapi.rs`).
    *   **Proposed Changes**:
        *   `api.rs`: Routes `GET /api/health`, `GET /api/events` (SSE), `GET /api/search`, `GET /api/lyric`, `POST /api/play`, `POST /api/player/command`, `POST /api/player/progress`, `GET /api/stream/:token`, `GET/POST/DELETE /api/downloads`, `POST /api/downloads/:id/{pause,resume,retry}`, `POST /api/downloads/open`, `GET/POST/DELETE /api/saved`, `GET/PATCH /api/settings`, `POST /api/settings/pick-dir`, `GET /api/sources`, `POST /api/sources/sync`.
        *   `openapi.rs`: Loopback `127.0.0.1:23330` server implementing `/status`, `/lyric`, `/lyric-all`, `/play`, `/pause`, `/skip-next`, `/skip-prev`, `/seek`, `/collect`, `/uncollect`, and `/subscribe-player-status` (SSE) with CORS headers matching upstream LX Music Open API.

#### C. Tauri v2 Desktop Shell & Redesigned Icon (`desktop/`)

14. **`desktop/Cargo.toml`, `desktop/build.rs`, `desktop/tauri.conf.json`, `desktop/capabilities/default.json` (Create)**
    *   **Type / Scope**: Tauri v2 desktop bundle configuration.
    *   **Proposed Changes**: Configure product name `1Music`, bundle identifier `com.1product.1music`, macOS minimum system version `12.0`, DMG target, `1music-core` sidecar/resource packaging, and dialog/opener permissions matching `1Paper/next-rust/desktop/`.

15. **`desktop/src/main.rs` & `desktop/src/packaged_core.rs` (Create)**
    *   **Type / Scope**: Tauri bootstrap and sidecar lifecycle manager.
    *   **Proposed Changes**: Launch `1music-core` on ephemeral loopback port, pass `app_data_dir` and `~/Downloads/1Music`, verify `/api/health`, open locked-origin `WebviewWindow` (`1240×860`, min `860×600`, macOS overlay titlebar), expose native directory picker (`pick_download_dir`) and Reveal in Finder (`reveal_path`), and terminate `1music-core` cleanly on exit.

16. **`desktop/icons/icon.svg` + generated `.icns`/`.png`/`.ico` assets (Create)**
    *   **Type / Scope**: 1Product faceted isometric app icon.
    *   **Proposed Changes**: Author a 1024×1024 geometric SVG using the `#eef5ff` squircle (`rx="208"`) and `1Question`'s 4-tone cool-blue plane palette (`#ffffff`, `#85c6f8`, `#4599f5`, `#205cf0`) depicting an isometric faceted music-prism mark; generate all Tauri bundle icon sizes (including macOS `icon.icns`).

#### D. Minimalist Bilingual React Frontend (`web/`)

17. **`web/package.json`, `web/tsconfig.json`, `web/vite.config.ts`, `web/index.html` (Create)**
    *   **Type / Scope**: Vite + React 19 + TypeScript build configuration.
    *   **Proposed Changes**: Configure strict TypeScript, Vite dev proxy to `1music-core`, and minimal zero-bloat dependencies (`react`, `react-dom`, `lucide-react` or inline 1.65px strokes).

18. **`web/src/styles/tokens.css` & `web/src/styles/base.css` (Create)**
    *   **Type / Scope**: Exact `DESIGN_LANGUAGE.md` v3.1 token system.
    *   **Proposed Changes**: Define Cool Sky Daylight + Obsidian Dark dual-track tokens (`:root[data-theme='dark']` + `@media (prefers-color-scheme: dark)`), `body::before` Cool Sky ambient canvas, 5-level surface hierarchy, focus-visible ring, reduced-motion & reduced-transparency fallbacks, and reusable button/pill/badge/switch/select primitives.

19. **`web/src/i18n/{index.ts, zh-CN.ts, en.ts}` (Create)**
    *   **Type / Scope**: Strictly bilingual (`zh-CN` and `en`) typed localization.
    *   **Proposed Changes**: Export a `TranslationKey` union enforced against both `zh-CN.ts` and `en.ts` at compile time (`satisfies Record<TranslationKey, string>`), guaranteeing zero raw key leaks and zero extra languages.

20. **`web/src/api/client.ts` & `web/src/store/useAppStore.ts` (Create)**
    *   **Type / Scope**: Typed HTTP/SSE client and lightweight React state store.
    *   **Proposed Changes**: Connect to `1music-core` REST endpoints and `/api/events` SSE stream, synchronize `<audio>` element playback/seek/MediaSession state with `PlayerSnapshot`, and handle automatic reconnection.

21. **`web/src/components/{Sidebar.tsx, TopBar.tsx, PlayBar.tsx, ToastStack.tsx, PlaybackErrorBanner.tsx}` (Create)**
    *   **Type / Scope**: Persistent application chrome.
    *   **Proposed Changes**:
        *   `Sidebar.tsx`: 1Music faceted icon + wordmark, strictly 4 navigation items (`检索 / Search`, `下载 / Downloads`, `收藏 / Saved`, `设置 / Settings`), bottom-left Light/Dark icon toggle (single visible SVG).
        *   `TopBar.tsx`: Compact search pill (when not on empty Search focal stage) + subtle source health pill (`N 源可用` / `N healthy`, click to resync/re-probe).
        *   `PlayBar.tsx`: Floating L4 frosted dock with cover art, track info, one-click lossless download, save (`收藏`) toggle, progress bar, transport controls, and inline failure badge when `status === 'Failed'`.
        *   `PlaybackErrorBanner.tsx`: Structured error banner/popover displaying `PlaybackFailure.summary`, expandable `attempts` trace, and one-click Retry / Cross-Platform Switch / Download buttons.

22. **`web/src/views/{SearchView.tsx, DownloadView.tsx, SavedView.tsx, SettingsView.tsx, PlayDetailView.tsx}` (Create)**
    *   **Type / Scope**: Core product views implementing `DESIGN_LANGUAGE.md` v3.1 Prototypes A–D and Apple Music lyrics stage.
    *   **Proposed Changes**:
        *   `SearchView.tsx`: Prototype A empty focal stage (`Ctrl/Cmd+K` focus, platform filter pills `聚合/酷我/酷狗/QQ/网易云/咪咕`), open-air virtualized/fast result rows with `Hi-Res`/`FLAC`/`320K` badges, one-click lossless download, play, save (`收藏`), and frameless multi-select batch lossless download bar.
        *   `DownloadView.tsx`: Prototype C+D frameless Swiss KPI strip (`全部/下载中/已完成/失败`), inline filter pill, real-time progress bars & speed, single solid primary CTA when empty, Reveal in Finder, retry/pause/clear controls.
        *   `SavedView.tsx`: Single `收藏` collection with search filter, one-click play, single/batch lossless download, and remove.
        *   `SettingsView.tsx`: Strictly 3 controls (Download Directory, Language `中文 / English`, Appearance `跟随系统 / 浅色 / 深色`) plus quiet read-only status line showing synced source count and local Open API address `http://127.0.0.1:23330`.
        *   `PlayDetailView.tsx`: Apple Music-style full-screen overlay (`color-scheme: dark` isolated), fluid blurred album-art background, spring cover art, left-aligned bold optical-blur synced lyrics with single-line active sweep & click-to-seek, `Esc` dismiss, and explicit failure recovery card on `PlaybackFailure`.

#### E. CI/CD & Documentation (Modify)

23. **`.github/workflows/release.yml` (Modify)**
    *   **Type / Scope**: macOS DMG release pipeline.
    *   **Proposed Changes**: Replace Electron build steps with Rust toolchain (`aarch64-apple-darwin` + `x86_64-apple-darwin` targets), Node.js `web/` build, `cargo test` gate, Tauri v2 DMG packaging for both `arm64` and `x64`, `codesign --force --deep --sign -` + `codesign --verify --deep --strict`, DMG size verification (< 25 MB), `SHA256SUMS.txt` generation, and GitHub Release upload.

24. **`README.md` (Modify)**
    *   **Type / Scope**: Project documentation aligned with `1Paper` / `1Question`.
    *   **Proposed Changes**: Update architecture description (Rust Core + Tauri v2 + React/TS), icon preview, 3-setting minimalism, auto-health source failover, Open API endpoint reference (`http://127.0.0.1:23330`), and local `cargo` / `vite` dev commands.

### Verification Plan

*   **Compilation & Static Checks**:
    *   `cargo check --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings).
    *   `cd web && npm run typecheck && npm run build` (strict TypeScript, zero missing `zh-CN`/`en` i18n keys, zero Vite build errors).
*   **Rust Unit & Integration Tests (`cargo test --workspace`)**:
    *   `sources::sync`: Mock HTTP tests for GitHub API → jsDelivr fallback, ZIP extraction (`yinyuan.zip`), script validation rejecting HTML pages, and stale-script pruning guard.
    *   `sources::sandbox`: Execute real minimal LX v2.0.0 scripts in `rquickjs` verifying `lx.send('inited')`, `lx.on('request')`, `lx.request`, `aesEncrypt`/`md5`/`zlib`, timeout enforcement, and crash quarantine.
    *   `sources::health`: Verify `Range: bytes=0-4095` validation rejects `text/html`, HTTP `403`, and `< 200 KB` preview clips; verify cooldown backoff (`2m → 10m → 30m`) and cross-platform failover order + `AttemptTrace` collection.
    *   `download::metadata`: Write cover JPEG + synced lyrics + tags into synthetic FLAC and MP3 fixtures via `lofty`, re-read with `lofty`, and assert exact round-trip preservation; assert path traversal sanitization rejects `../` and leading/trailing dots.
    *   `openapi`: Start `1music-core` on ephemeral test ports and assert `/status`, `/lyric`, `/play`, `/pause`, `/collect`, `/uncollect`, and `/subscribe-player-status` SSE stream events.
    *   `storage`: Restart-persistence tests for the 3 Settings keys, `saved_tracks`, `download_tasks`, and `source_health`.
*   **End-to-End UI & Visual Verification (Headless Browser against Live `1music-core` + `web/dist`)**:
    *   Playwright suite verifying cold start, 3-repo live sync & health pill, aggregate search, batch & single lossless download, `收藏` persistence across core restart, 3-item Settings (`zh-CN` ↔ `en`, Light ↔ Dark bidirectional sync), explicit `PlaybackFailure` banner rendering on forced failure (no silent `00:00` stall), Apple Music `PlayDetail` lyrics & `Esc` dismiss, zero console/page errors, and pixel-level screenshot inspection in Light and Dark modes.
*   **Release CI Verification (macOS Runner)**:
    *   GitHub Actions builds `1Music-<ver>-arm64.dmg` and `1Music-<ver>-x64.dmg`, passes `codesign --verify --deep --strict` on both `.app` bundles, confirms each DMG is under 25 MB, and uploads `SHA256SUMS.txt`.

--------------------------------------------------------------------------------

*Drafted with EGM*
