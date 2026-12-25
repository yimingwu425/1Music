<div align="center">

<img src="desktop/icons/icon.svg" width="96" height="96" alt="1Music Origami M Logo" />

<h1>1Music</h1>

<p>
  <strong>下载优先、自动音源健康检测、Apple Music 歌词体验的轻量原生桌面音乐工作台</strong><br />
  <sub>Download-First Native Desktop Music Workbench · Rust Core + Tauri v2 + React/TypeScript</sub>
</p>

<p>
  <img src="https://img.shields.io/badge/Rust-Core-000000?style=flat-square&logo=rust&logoColor=white" alt="Rust Core" />
  <img src="https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/React-18%20%2B%20TS-3178C6?style=flat-square&logo=react&logoColor=white" alt="React + TypeScript" />
  <img src="https://img.shields.io/badge/macOS%20DMG-%3C%2025%20MB-08090C?style=flat-square&logo=apple&logoColor=white" alt="macOS DMG < 25 MB" />
  <img src="https://img.shields.io/badge/Design-1Product%20v3.1-205CF0?style=flat-square" alt="1Product Design v3.1" />
  <img src="https://img.shields.io/badge/License-Apache--2.0-2EA043?style=flat-square" alt="License: Apache-2.0" />
</p>

<p>
  <a href="#核心特性--highlights">核心特性</a> ·
  <a href="#架构设计--architecture">架构设计</a> ·
  <a href="#快速开始--quick-start">快速开始</a> ·
  <a href="#本地开放接口--local-open-api">本地 Open API</a> ·
  <a href="#目录结构--project-structure">目录结构</a>
</p>

</div>

> [!NOTE]
> **1Music v2** 采用与 `1Paper`、`1Question` 一致的 **Rust Core + Tauri v2 + React/TypeScript** 三层架构彻底重写，全面遵循 [`DESIGN_LANGUAGE.md`](DESIGN_LANGUAGE.md)（1Product Design Language v3.1），以原生 macOS `WKWebView` 替代 Electron，将 `.dmg` 安装包体积压缩至 **25 MB 以内**，专注「全网聚合检索 → 自动音源健康切换 → 无损一键下载归档 → Apple Music 沉浸歌词播放」。

---

## 核心特性 / Highlights

<table>
  <tr>
    <td width="50%">
      <strong>轻量原生架构（&lt; 25 MB DMG）</strong><br />
      <sub>由 Rust <code>1music-core</code> 承担搜索、音源沙箱、健康评分、流代理、并发下载与 SQLite 存储，搭配 Tauri v2 原生 macOS <code>WKWebView</code> 壳层与全新 1Product 四阶冷蓝折纸 <code>M</code> 图标（<code>desktop/icons/icon.svg</code>），冷启动快、常驻内存低。</sub>
    </td>
    <td width="50%">
      <strong>三仓库自动同步 &amp; 音源健康故障切换</strong><br />
      <sub>Rust 后端自动同步 <code>pdone/lx-music-source</code>、<code>guoyue2010/lxmusic-</code>（含 ZIP 内存解包）与 <code>wzh15802/lxmusic</code>，内置隔离 QuickJS（<code>rquickjs</code>）沙箱与按 <code>(source, platform)</code> 维度的低频探活评分，自动过滤 403/HTML/30 秒试听片段并无缝故障切换。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>下载优先无损引擎（<code>lofty</code> 原生嵌入）</strong><br />
      <sub>开箱默认归档至 <code>~/Downloads/1Music</code>，内置 4 路并发与 <code>flac24bit → flac → 320k → 128k</code> 自动降级及跨平台兜底；原子 <code>.part</code> 写入并在标记完成前通过 Rust <code>lofty</code> 原生嵌入专辑封面、元数据标签与同步歌词。</sub>
    </td>
    <td width="50%">
      <strong>Apple Music 歌词舞台 &amp; 明确失败反馈</strong><br />
      <sub>全屏专辑封面流体漂移背景、弹性缩放封面、左对齐光学景深虚化同步歌词、单行扫光与单击跳转；当所有源解析失败时，绝不静默卡在 <code>00:00</code>，即时展示结构化失败原因、尝试轨迹与一键重试/下载入口。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>双模式音乐工作台（本地无损 + 官方流媒体直连）</strong><br />
      <sub><strong>本地模式</strong>聚合 LX 脚本、Meting / CHKSZ / UNM 解析器与子进程隔离 <code>.melox-plugin</code> 沙箱插件并提供无损下载；<strong>流媒体模式</strong>支持网易云音乐、QQ 音乐扫码与 YouTube Music Google OAuth 直连同步个人歌单、每日推荐与实时榜单。</sub>
    </td>
    <td width="50%">
      <strong>交互式待播队列、个人歌单与会话续播</strong><br />
      <sub>侧滑「待播队列」抽屉支持拖拽重排、一键下一首播放与存为歌单；原生 SQLite 个人歌单支持跨源混排与 <code>.m3u8</code> / <code>.1music.json</code> 无损导入导出；重启应用自动恢复上次播放队列与精确进度。</sub>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>Apple Music 歌词舞台 &amp; 精细聆听控制</strong><br />
      <sub>全屏 WebGL2 流光背景、光学景深虚化同步歌词、翻译 + 罗马音双轨开关、单曲持久化时间轴微调（<code>±0.5s</code>）、<code>.lrc</code> 歌词导出、保音高倍速播放（<code>0.75x–1.5x</code>）与音量柔化淡出睡眠定时。</sub>
    </td>
    <td width="50%">
      <strong>本地发烧友曲库 &amp; 实时歌词 Open API</strong><br />
      <sub>本地曲库支持曲目 / 歌手 / 专辑三维浏览与 <code>lofty</code> 音频编码/采样率/位深/内嵌标签检测器；<code>http://127.0.0.1:23330</code> 环回 Open API 实时推送当前逐行双语同步歌词（<code>lyricLineText</code> / <code>lyricLineAllText</code>），无缝驱动状态栏与桌面歌词工具。</sub>
    </td>
  </tr>
</table>

---

## 架构设计 / Architecture

```mermaid
flowchart LR
  UI["desktop/ (Tauri v2 · macOS WKWebView)<br/>+ web/ (React 18 + TypeScript · 1Product v3.1)"]
  API["core/ (Rust 1music-core · axum)<br/>REST + SSE (/api/*) · Range Audio Proxy"]
  SYNC["3-Repo Auto-Sync · HTTP Resolvers<br/>+ QuickJS / Subprocess Plugin Sandbox"]
  STREAM["Official Streaming Direct<br/>(NetEase QR · QQ/WeChat QR · YTM OAuth)"]
  DL["Lossless Download & Local Library<br/>4-Worker Pool · flac24bit → 128k · lofty Inspector"]
  OPEN["Local Open API (127.0.0.1:23330)<br/>Live Synced LRC · Token + Loopback Guard"]
  DB[("SQLite (1music.db)<br/>playlists · history · session · offsets · saved")]

  UI <--> API
  API --> SYNC
  API --> STREAM
  SYNC --> DL
  API --> DB
  OPEN <--> API
```

---

## 快速开始 / Quick Start

### 下载 macOS 安装包 / Download Installer

前往 [Releases](https://github.com/yimingwu425/1Music/releases) 下载对应架构的 `.dmg` 安装包（体积 < 25 MB）：

- **Apple Silicon（M1 / M2 / M3 / M4）**：`1Music-*-macOS-arm64.dmg`
- **Intel Mac**：`1Music-*-macOS-x64.dmg`
- **完整性与供应链证明校验**：`SHA256SUMS.txt` + GitHub Artifact Attestations（`gh attestation verify 1Music-*.dmg --repo yimingwu425/1Music`）

> [!IMPORTANT]
> **macOS 首次打开提示**：安装包已完成 ad-hoc 深度签名与 GitHub 构建溯源证明（Build Provenance Attestation），尚未经过 Apple Developer ID 公证。首次打开如提示「无法验证开发者」，请在核对 `SHA256SUMS.txt` 后于「系统设置 → 隐私与安全性」点击「仍要打开」，或在终端执行：
> ```sh
> xattr -cr /Applications/1Music.app
> ```

### 本地开发与验证 / Local Development

环境要求：**Rust stable**（`cargo` + `clippy`）与 **Node.js 22+**。

```sh
# 1. 启动 Rust 后端服务（绑定 127.0.0.1:18473 以对接 Vite 代理）
cargo run -p onemusic-core -- --port 18473

# 2. 另开终端启动 React/TS 前端开发服务器（http://localhost:5173）
cd web && npm install && npm run dev
```

代码检查与测试：

```sh
# Rust 单元测试与 Clippy 严格检查
cargo test -p onemusic-core
cargo clippy -p onemusic-core --all-targets -- -D warnings

# 前端 TypeScript 类型检查与生产构建
cd web && npm run build
```

本地打包 macOS `.dmg`（macOS 环境）：

```sh
# 构建前端与 Rust core 二进制
cd web && npm run build && cd ..
cargo build --release -p onemusic-core

# 装配运行时资源至 desktop/runtime/
mkdir -p desktop/runtime/bin desktop/runtime/web
cp target/release/1music-core desktop/runtime/bin/1music-core
cp -R web/dist desktop/runtime/web/dist

# 使用 Tauri CLI v2 打包
cd desktop && npx --yes @tauri-apps/cli@2 build --bundles dmg --config tauri.bundle.conf.json
```

---

## 本地开放接口 / Local Open API

`1music-core` 启动时自动在仅限本机的环回地址 **`http://127.0.0.1:23330`** 启动兼容 LX Music 协议的本地 HTTP 服务（不暴露至局域网；若端口被占用则记录日志并跳过，不阻塞桌面端启动），可用于 Raycast、Alfred、OBS 或状态栏插件联动：

| 方法与路径 | 说明 |
| :--- | :--- |
| `GET /status` | 获取当前播放状态、曲目信息、进度、时长与收藏状态（支持 `?filter=status,name,singer,...` 过滤字段） |
| `GET /lyric` | 获取当前播放曲目的主歌词文本（LRC） |
| `GET /lyric-all` | 获取完整歌词 JSON（`lyric`、`tlyric`、`rlyric`、`lxlyric`） |
| `GET /play` | 恢复播放 |
| `GET /pause` | 暂停播放 |
| `GET /skip-next` | 切换下一首 |
| `GET /skip-prev` | 切换上一首 |
| `GET /seek?offset=<seconds>` | 跳转播放进度至指定秒数 |
| `GET /collect` | 将当前曲目加入「收藏」 |
| `GET /uncollect` | 将当前曲目移出「收藏」 |
| `GET /subscribe-player-status` | 订阅播放器状态实时推送（Server-Sent Events） |

---

## 目录结构 / Project Structure

| 路径 | 说明 |
| :--- | :--- |
| `core/src/sources/` | 三仓库 GitHub 自动同步（`sync.rs`）、QuickJS 隔离沙箱（`sandbox.rs`）与 `(source, platform)` 健康路由（`health.rs`） |
| `core/src/platforms/` | 原生 Rust 多平台检索、歌词与封面客户端（`kw` / `kg` / `tx` / `wy` / `mg`）及跨平台匹配器（`matcher.rs`） |
| `core/src/download/` | 4 路并发无损降级下载队列与 Rust `lofty` 封面/歌词/标签嵌入器（`metadata.rs`） |
| `core/src/player/` | 规范播放状态机、结构化失败契约与本机 Range 音频流代理（`proxy.rs`） |
| `core/src/openapi.rs` | `127.0.0.1:23330` 本机环回 Open API 与 SSE 状态推送 |
| `core/src/storage.rs` | 单文件 SQLite（`1music.db`，WAL 模式）持久化层 |
| `desktop/` | Tauri v2 原生 macOS 壳层、打包配置（`tauri.bundle.conf.json`）与折纸 `M` 图标集（`icons/icon.svg`） |
| `web/src/` | React 18 + TypeScript 前端界面、1Product v3.1 令牌（`styles/tokens.css`）与强类型中英双语词典（`i18n/`） |
| `DESIGN_LANGUAGE.md` | 1Product Design Language v3.1 完整视觉与交互规范 |

---

## 致谢与许可证 / Credits & License

- 灵感与 Open API / 社区音源协议兼容源自 [lyswhut/lx-music-desktop](https://github.com/lyswhut/lx-music-desktop)。
- 默认同步的公开社区音源仓库：[`pdone/lx-music-source`](https://github.com/pdone/lx-music-source)、[`guoyue2010/lxmusic-`](https://github.com/guoyue2010/lxmusic-)、[`wzh15802/lxmusic`](https://github.com/wzh15802/lxmusic)。
- 本软件仅用于个人学习与本地曲库整理，请尊重音乐版权。
- 基于 [Apache-2.0 License](LICENSE) 开源。
