# 1Product Design Language Specification (v3.1)

> **冷白光 · 无框无线 · 单色调克制 · 跨软件 / 网站 / 文档 / 印刷通用设计系统**
> 适用范围：桌面端（Tauri / Electron / macOS / Windows）、Web 应用、产品官网与下载页、技术文档、16:9 幻灯片与 A4 印刷 PDF / Typst。规范以第 2 章 CSS Token 为唯一真源，涵盖 5 条铁律与边界豁免、跨介质排版与断点、5 类页面原型、20 类控件规范、防变味红线与上线验收门禁。

---

## 目录

1. [设计哲学、5 条铁律与介质豁免表](#1-设计哲学5-条铁律与介质豁免表)
2. [设计 Token、天光画布与 WCAG 对比度核验](#2-设计-token天光画布与-wcag-对比度核验)
3. [排版、字阶与外部数据清洗](#3-排版字阶与外部数据清洗)
4. [间距、圆角、光学层级、Z-Index 与动效系统](#4-间距圆角光学层级z-index-与动效系统)
5. [窗口骨架、导航与跨介质响应式断点](#5-窗口骨架导航与跨介质响应式断点)
6. [五大通用页面原型（含线框与 CSS）](#6-五大通用页面原型含线框与-css)
7. [全量 20 类控件规范](#7-全量-20-类控件规范)
   - 行动与按钮：[7.1 主按钮](#71-主按钮primary-cta) · [7.2 次按钮](#72-次按钮secondary-frosted-pill) · [7.3 幽灵与克制危险按钮](#73-行内幽灵按钮与克制危险操作ghost-action--restrained-destructive) · [7.4 纯图标与角落按钮](#74-纯图标按钮与角落微弱工具按钮icon-button--corner-utility)
   - 输入与表单：[7.5 文本与数字输入框](#75-单行文本与数字输入框text--number-input) · [7.6 复合搜索胶囊](#76-复合搜索胶囊composite-search-pill) · [7.7 多行文本域](#77-多行文本域textarea) · [7.8 下拉选择框](#78-下拉选择框select-pill) · [7.9 多选胶囊与分段切换](#79-多选筛选胶囊与分段切换filter-pills--segmented-control) · [7.10 拨动开关](#710-拨动开关toggle-switch) · [7.11 复选框与单选框](#711-自定义复选框与单选框custom-checkbox--radio)
   - 数据与展示：[7.12 状态胶囊与编号徽章](#712-状态胶囊与编号徽章status-badges--code-tags) · [7.13 无框列表行](#713-无框列表行open-air-list-row) · [7.14 聚光内容块](#714-聚光内容块spotlight-tile) · [7.15 无按钮数据矩阵](#715-无按钮数据矩阵buttonless-data-matrix) · [7.16 进度条、骨架屏与加载态](#716-进度条骨架屏与加载态progress-skeleton--spinner)
   - 浮层与反馈：[7.17 弹出与右键菜单](#717-弹出菜单与右键菜单popover--context-menu) · [7.18 折叠与微提示](#718-折叠展开与微提示disclosure--tooltip) · [7.19 弹窗与抽屉](#719-弹窗与抽屉modal--drawer) · [7.20 轻提示、空状态与错误](#720-轻提示空状态与阻断错误toast-empty-state--alert)
8. [跨介质规范 A：网站、悬停展开顶栏与下载页（8.1–8.6）](#8-跨介质规范-a网站悬停展开顶栏与下载页8186)
9. [跨介质规范 B：文档、长文、幻灯片与印刷 PDF（9.1–9.4）](#9-跨介质规范-b文档长文幻灯片与印刷-pdf9194)
10. [数据可视化图表与 UI 线框图标几何规范](#10-数据可视化图表与-ui-线框图标几何规范)
11. [防变味量化红线（R01–R14）](#11-防变味量化红线r01r14)
12. [核心交互流与主题持久化契约](#12-核心交互流与主题持久化契约)
13. [附录：同系列产品图标系统（内部品牌套件参考）](#13-附录同系列产品图标系统内部品牌套件参考)
14. [文案与去冗余规范（Microcopy）](#14-文案与去冗余规范microcopy)
15. [新项目接入指令与上线验收门禁](#15-新项目接入指令与上线验收门禁)

---

## 1. 设计哲学、5 条铁律与介质豁免表

本设计语言面向需要长时间专注阅读、检索与操作的数字产品。所有界面决策均由以下 5 条原则推导：

### 铁律 1 · 去卡片化（Zero Wrapper Cards）
- **规则**：不为表单、统计指标、设置分组、特性列、定价非推荐档、列表容器或空状态套白底圆角框。内容与交互控件直接排布在天光画布（带极轻冷蓝径向渐变的底面，详见 §2.3）上。
- **替代手段**：用居中留白、字阶反差、列对齐，以及仅赋予可交互元素的磨砂表面建立视觉层级。

### 铁律 2 · 去线条化（Zero Structural Divider Lines）
- **规则**：不使用 `1px solid` 水平分割线、垂直分栏线、侧栏边线、标题下划线或表格网格线切分区域。
- **替代手段**：组内紧密（`6px–14px`）、组间舒展（`32px–48px`）；侧栏靠毛玻璃透光差区分；列表与矩阵靠对齐和悬停轻雾表现边界。

### 铁律 3 · 交互即材质（Spotlight-Only Elevation）
- **规则**：磨砂玻璃、柔和投影与雾蓝高亮底色只赋予用户可点击、可输入，或当前唯一选中的焦点对象；被动静态信息透明直出。

### 铁律 4 · 零解释文案（Zero-Prose / First-Glance Intuition）
- **规则**：依靠清晰的控件结构和排版顺序传达用法，删除一切装饰性英文眉标（如 `MODULE / INDEX`）、大标题下方功能介绍句、操作教学和空状态说明段落。

### 铁律 5 · 严格单色调克制（Monochromatic Calm）
- **规则**：全站锁定冷白瓷、深墨黑、克制冷天蓝/雾蓝与静音灰同一色族。禁用亮绿（正常）、大红（缺失/删除）、亮橙、紫粉霓虹作为常规状态标或超链接颜色。

### 1.1 跨介质显式豁免表（唯一允许的例外边界）

| 铁律 | 屏幕 UI / 网站 唯一允许豁免 | 文档 / 图表 / A4 印刷 唯一允许豁免 |
|---|---|---|
| **铁律 1（去卡片）** | L4 唯一聚光焦点项（如当前章节、唯一推荐定价档）、L5 弹窗/抽屉/弹出菜单、阻断型 Error Alert、网站内嵌产品截图画框 | 文档代码块、无框轻底 Callout、A4 印刷首页刊头区（`#f5f8fd`，仅占首页顶部约 26%） |
| **铁律 2（去线条）** | 控件自身的镜面/聚焦描边（`--edge-*` / `--accent-focus`） | 引用块左侧 `2px` 细标（`--doc-quote-bar`）、图表 `3–4` 条极淡水平参考线（`--chart-grid`）、A4 印刷态表头 `0.5pt` 基线与纸面 Callout `1.5pt` 左建筑细线 |
| **铁律 4（零眉标）** | 网站 Hero 上方最多允许 1 个纯版本号胶囊（如 `v1.4.0`），禁用营销形容词 | A4 印刷首页左上角允许 1 行档案分类号（如 `技术白皮书 · v2.4`），禁用装饰性英文营销口号 |
| **铁律 5（单色调）** | 仅真实阻断流程的系统错误（Error Alert）与表单校验失败可使用克制淡红（`--error-*`） | 异常状态标与图表异常峰值点使用暗暖灰红（`--status-warn-dot` / `--chart-anomaly`） |

---

## 2. 设计 Token、天光画布与 WCAG 对比度核验

### 2.1 色彩架构原则
1. **默认浅色护眼，且默认跟随系统（`system`）**：学习、阅读与效率工具以明亮通透的冷白瓷光为默认基准，同时提供同源的黑曜石深蓝光深色模式。
2. **双轨深色生效机制**：所有深色变量必须在 `:root[data-theme='dark']` 与 `@media (prefers-color-scheme: dark) { :root:not([data-theme='light']) { ... } }` 中成对定义；组件层仅消费 `var(--*)`（原生 `<option>` 与高优先级重置例外）。
3. **Cool Sky 天光预设（俗称 25% 冷蓝天光）**：以 `#f4f7fc` 冷白瓷为基调，通过 §2.3 的多层径向蓝光渐变（峰值透明度 `≤ 0.18`）营造通透天光，既不死白也不过蓝。
4. **文档纸面豁免原则**：PDF 阅读器、打印预览、试卷/图片原件等承载真实纸质内容的区域永远保持纯白纸底 `#ffffff`，不随深色模式反色。

### 2.2 完整 CSS Custom Properties Token 基准

```css
/* ==========================================================================
   1Product Design Tokens · Cold Light Daylight (Default) & Obsidian Dark
   ========================================================================== */
:root {
  color-scheme: light;

  /* Typography Fonts */
  --font-sans: -apple-system, BlinkMacSystemFont, 'PingFang SC', 'Segoe UI', system-ui, sans-serif;
  --font-mono: ui-monospace, 'SF Mono', Menlo, Consolas, monospace;

  /* Z-Index Global Layer Map (Single source — never write 9999) */
  --z-backdrop: -1;   /* Ambient sky backdrop */
  --z-base: 0;        /* Main document flow */
  --z-sticky: 20;     /* Sticky detail headers, TOC, table headers */
  --z-chrome: 40;     /* Sidebar rail / Website floating navbar */
  --z-dropdown: 100;  /* Popover / dropdown / context menu */
  --z-drawer: 200;    /* Side drawer */
  --z-modal: 300;     /* Modal dialog / PDF viewer */
  --z-toast: 400;     /* Toast notifications */
  --z-tooltip: 500;   /* Tooltips */

  /* Surfaces & Canvas */
  --canvas: #f4f7fc;
  --sky-backdrop:
    radial-gradient(ellipse 72% 58% at 86% 6%, rgb(59 112 254 / 0.16), transparent 64%),
    radial-gradient(ellipse 58% 52% at 56% 46%, rgb(37 99 235 / 0.075), transparent 62%),
    radial-gradient(ellipse 48% 44% at 14% 88%, rgb(59 130 246 / 0.095), transparent 60%),
    radial-gradient(ellipse 44% 36% at 88% 82%, rgb(206 204 196 / 0.18), transparent 58%),
    linear-gradient(158deg, #f7f9fe 0%, #f1f5fc 54%, #f5f7fb 100%);
  --nav-bg: rgb(238 244 252 / 0.68);
  --nav-mega-bg: rgb(244 247 252 / 0.86);
  --mega-veil: rgb(15 23 42 / 0.14);
  --nav-selected: rgb(255 255 255 / 0.94);
  --nav-selected-shadow: 0 3px 14px rgb(37 99 235 / 0.06);

  --surface: rgb(255 255 255 / 0.78);
  --surface-strong: rgb(255 255 255 / 0.94);
  --surface-glass-input: rgb(255 255 255 / 0.88);
  --surface-glass-btn: rgb(255 255 255 / 0.78);
  --surface-glass-pill: rgb(255 255 255 / 0.62);
  --surface-glass-lens: rgb(255 255 255 / 0.70);
  --surface-hover-row: rgb(255 255 255 / 0.56);
  --surface-hover-ghost: rgb(255 255 255 / 0.84);
  --subtle: rgb(30 64 175 / 0.048);

  /* Specular Edges & Control Borders (NEVER structural dividers) */
  --edge-specular: rgb(255 255 255 / 0.92);
  --edge-glass: rgb(255 255 255 / 0.85);
  --control-border: rgb(15 23 42 / 0.24);
  --line: rgb(30 64 175 / 0.075);
  --line-strong: rgb(30 64 175 / 0.18);

  /* Typography Ink (Readable tiers strictly >= 4.5:1 WCAG AA; Disabled exempt) */
  --text: #0f172a;
  --muted: #525f73;
  --muted-quiet: #5e6c80;
  --disabled-fg: rgb(91 104 124 / 0.56);
  --disabled-opacity: 0.4;

  /* Brand Accent & Interactive States (Restrained — NO neon fills) */
  --accent: #2563eb;
  --accent-focus: #2563eb;
  --focus-ring: rgb(37 99 235 / 0.16);
  --selection-bg: rgb(37 99 235 / 0.13);
  --selection-bg-hover: rgb(37 99 235 / 0.19);
  --selection-fg: #1e3a8a;
  --code-badge-bg: rgb(37 99 235 / 0.1);
  --control-active: #3b63b8;
  --control-active-hover: #3154a0;

  /* Primary CTA (Unique focal anchor per screen) */
  --primary-bg: #0f172a;
  --primary-fg: #ffffff;
  --primary-hover: #1e293b;
  --primary-active: #090e1a;
  --primary-shadow: 0 8px 22px rgb(15 23 42 / 0.16);
  --primary-shadow-hover: 0 10px 26px rgb(37 99 235 / 0.22);

  /* Monochromatic Status & Restrained Destructive */
  --status-bg: rgb(30 64 175 / 0.065);
  --status-fg: #525f73;
  --status-warn-bg: rgb(15 23 42 / 0.07);
  --status-warn-fg: #5c4b4e;
  --status-warn-dot: #8c6568;
  --destructive-hover-fg: #6b4548;

  /* True Runtime Errors (Only for blocking alerts & invalid inputs) */
  --error-fg: #9f2d27;
  --error-bg: rgb(180 35 24 / 0.08);
  --error-border: rgb(180 35 24 / 0.32);
  --error-ring: rgb(180 35 24 / 0.14);

  /* Native Option Popups */
  --option-bg: #ffffff;
  --option-fg: #0f172a;

  /* Shadows & Scrim */
  --shadow-input: 0 6px 22px rgb(37 99 235 / 0.06), 0 1px 4px rgb(15 23 42 / 0.04);
  --shadow-hero-input: 0 12px 34px rgb(37 99 235 / 0.09), 0 2px 6px rgb(15 23 42 / 0.04);
  --shadow-btn: 0 4px 14px rgb(37 99 235 / 0.06);
  --shadow-lens: 0 14px 36px rgb(37 99 235 / 0.11), inset 0 1px 0 rgb(255 255 255 / 0.96);
  --shadow-modal: 0 24px 64px rgb(15 23 42 / 0.14);
  --scrim: rgb(15 23 42 / 0.42);

  /* Spacing Scale (4px base) */
  --s1: 4px; --s2: 8px; --s3: 12px; --s4: 16px;
  --s5: 20px; --s6: 24px; --s8: 32px; --s9: 36px; --s12: 48px;

  /* Radii */
  --r-check: 6px; --r-badge: 10px; --r-nav: 12px; --r-row: 16px;
  --r-lens: 18px; --r-modal: 22px; --r-search: 32px; --r-pill: 999px;

  /* Component Interactive States */
  --btn-secondary-hover-bg: rgb(37 99 235 / 0.13);
  --btn-secondary-hover-border: rgb(37 99 235 / 0.25);
  --btn-secondary-hover-fg: #1e3a8a;
  --pill-border: rgb(255 255 255 / 0.80);
  --pill-hover-bg: rgb(255 255 255 / 0.90);
  --input-hover-bg: rgb(255 255 255 / 0.95);
  --input-hover-border: rgb(37 99 235 / 0.30);
  --input-focus-bg: #ffffff;
  --check-bg: rgb(255 255 255 / 0.78);
  --check-border: rgb(15 23 42 / 0.28);
  --switch-track-off: rgb(30 64 175 / 0.10);
  --switch-knob: #ffffff;
  --spotlight-border: rgb(255 255 255 / 0.92);

  /* Document, Callout & Monochrome Syntax Tokens (All >= 4.5:1) */
  --doc-callout-bg: rgb(30 64 175 / 0.048);
  --doc-callout-warn-bg: rgb(15 23 42 / 0.055);
  --doc-quote-bar: rgb(37 99 235 / 0.30);
  --doc-code-bg: rgb(238 244 252 / 0.76);
  --syn-text: #0f172a;
  --syn-kw: #1e3a8a;
  --syn-fn: #2563eb;
  --syn-str: #3b5578;
  --syn-num: #2b4c7e;
  --syn-comment: #586578;

  /* Monochrome Data Visualization (4 sequential steps >= 3:1 + reference + anomaly) */
  --chart-1: #1e3a8a;
  --chart-2: #2563eb;
  --chart-3: #5280ec;
  --chart-4: #7aa2f7;
  --chart-ref: #94a3b8;
  --chart-grid: rgb(30 64 175 / 0.07);
  --chart-axis: #525f73;
  --chart-anomaly: #8c6568;

  /* Layout Dimensions */
  --sidebar-width: 13.5rem;
  --sidebar-pad-x: 16px;
  --stage-pad-x: clamp(24px, 4vw, 48px);
  --stage-pad-y: 36px;
  --measure-focal: 38rem;
  --measure-doc: 44rem;
  --measure-editorial: 48rem;
  --measure-list: 52rem;
  --measure-workspace: 72rem;
  --measure-wide: 96rem;
}

/* Dark Theme Token Overrides — 必须在 @media (prefers-color-scheme: dark) { :root:not([data-theme='light']) { ... } } 中完整镜像 */
:root[data-theme='dark'] {
  color-scheme: dark;
  --canvas: #08090c;
  --sky-backdrop:
    radial-gradient(ellipse 68% 58% at 84% 12%, rgb(66 116 184 / 0.4), transparent 64%),
    radial-gradient(ellipse 56% 54% at 58% 50%, rgb(32 74 126 / 0.34), transparent 62%),
    radial-gradient(ellipse 46% 36% at 88% 76%, rgb(206 200 187 / 0.14), transparent 58%),
    radial-gradient(ellipse 44% 48% at 14% 84%, rgb(77 107 254 / 0.15), transparent 60%),
    linear-gradient(155deg, #06080d 0%, #0b1220 52%, #070a10 100%);
  --nav-bg: rgb(8 10 15 / 0.62);
  --nav-mega-bg: rgb(8 11 18 / 0.84);
  --mega-veil: rgb(4 6 10 / 0.50);
  --nav-selected: rgb(255 255 255 / 0.11);
  --nav-selected-shadow: inset 0 1px 0 rgb(255 255 255 / 0.12);

  --surface: rgb(255 255 255 / 0.05);
  --surface-strong: rgb(14 19 30 / 0.94);
  --surface-glass-input: rgb(255 255 255 / 0.075);
  --surface-glass-btn: rgb(255 255 255 / 0.085);
  --surface-glass-pill: rgb(255 255 255 / 0.065);
  --surface-glass-lens: rgb(255 255 255 / 0.085);
  --surface-hover-row: rgb(255 255 255 / 0.055);
  --surface-hover-ghost: rgb(255 255 255 / 0.11);
  --subtle: rgb(255 255 255 / 0.065);

  --edge-specular: rgb(255 255 255 / 0.15);
  --edge-glass: rgb(255 255 255 / 0.13);
  --control-border: rgb(226 234 248 / 0.32);
  --line: rgb(255 255 255 / 0.10);
  --line-strong: rgb(255 255 255 / 0.24);

  --text: #f5f7fb;
  --muted: rgb(226 234 248 / 0.70);
  --muted-quiet: rgb(226 234 248 / 0.60);
  --disabled-fg: rgb(226 234 248 / 0.38);

  --accent: #7a96ff;
  --accent-focus: #8ca5ff;
  --focus-ring: rgb(77 107 254 / 0.28);
  --selection-bg: rgb(96 132 255 / 0.22);
  --selection-bg-hover: rgb(96 132 255 / 0.30);
  --selection-fg: #e8eeff;
  --code-badge-bg: rgb(96 132 255 / 0.20);
  --control-active: #4d6bfe;
  --control-active-hover: #627eff;

  --primary-bg: #ffffff;
  --primary-fg: #08090c;
  --primary-hover: #e7eeff;
  --primary-active: #d6e2ff;
  --primary-shadow: 0 8px 26px rgb(0 0 0 / 0.42);
  --primary-shadow-hover: 0 10px 28px rgb(0 0 0 / 0.50);

  --status-bg: rgb(255 255 255 / 0.085);
  --status-fg: rgb(226 234 248 / 0.70);
  --status-warn-bg: rgb(255 255 255 / 0.09);
  --status-warn-fg: #d6b6b8;
  --status-warn-dot: #c99a9e;
  --destructive-hover-fg: #e4b5b8;

  --error-fg: #ffb4ab;
  --error-bg: rgb(180 35 24 / 0.24);
  --error-border: rgb(255 180 171 / 0.42);
  --error-ring: rgb(180 35 24 / 0.26);

  --option-bg: #101725;
  --option-fg: #f5f7fb;

  --shadow-input: 0 8px 24px rgb(0 0 0 / 0.28);
  --shadow-hero-input: 0 24px 64px rgb(0 0 0 / 0.45), inset 0 1px 0 rgb(255 255 255 / 0.10);
  --shadow-btn: none;
  --shadow-lens: 0 16px 40px rgb(0 0 0 / 0.32), inset 0 1px 0 rgb(255 255 255 / 0.12);
  --shadow-modal: 0 28px 72px rgb(0 0 0 / 0.56);
  --scrim: rgb(4 6 10 / 0.76);

  --btn-secondary-hover-bg: rgb(255 255 255 / 0.14);
  --btn-secondary-hover-border: rgb(255 255 255 / 0.24);
  --btn-secondary-hover-fg: #ffffff;
  --pill-border: rgb(255 255 255 / 0.14);
  --pill-hover-bg: rgb(255 255 255 / 0.13);
  --input-hover-bg: rgb(255 255 255 / 0.11);
  --input-hover-border: rgb(255 255 255 / 0.24);
  --input-focus-bg: rgb(16 23 37 / 0.92);
  --check-bg: rgb(255 255 255 / 0.08);
  --check-border: rgb(226 234 248 / 0.34);
  --switch-track-off: rgb(255 255 255 / 0.12);
  --switch-knob: #e2eaf8;
  --spotlight-border: rgb(255 255 255 / 0.14);

  --doc-callout-bg: rgb(255 255 255 / 0.055);
  --doc-callout-warn-bg: rgb(255 255 255 / 0.075);
  --doc-quote-bar: rgb(122 150 255 / 0.44);
  --doc-code-bg: rgb(10 15 26 / 0.78);
  --syn-text: #eef3fc;
  --syn-kw: #93b4ff;
  --syn-fn: #7aa2ff;
  --syn-str: #b8cde8;
  --syn-num: #8fb3e8;
  --syn-comment: rgb(226 234 248 / 0.56);

  --chart-1: #9bb6ff;
  --chart-2: #6d92ff;
  --chart-3: #4c74e6;
  --chart-4: #3153b8;
  --chart-ref: rgb(226 234 248 / 0.45);
  --chart-grid: rgb(255 255 255 / 0.08);
  --chart-axis: rgb(226 234 248 / 0.70);
  --chart-anomaly: #c99a9e;
}

/* 生产环境可将 :root[data-theme='dark'] 的全部变量用 PostCSS/预处理器同步镜像至：
   @media (prefers-color-scheme: dark) { :root:not([data-theme='light']) { ... } }
   或现代环境直接使用 CSS light-dark(lightVal, darkVal) 避免双份维护。 */
```

### 2.3 Cool Sky 天光画布公式（防层叠遮盖与 Backdrop Root 陷阱）

> **两项浏览器引擎级硬约束**：
> 1. 禁止写 `html, body { background: var(--canvas); }`，否则不透明的 `body` 会盖死 `z-index: -1` 的天光渐变层；
> 2. 禁止在 `body` 上写 `isolation: isolate`，否则会创建 Chromium Backdrop Root（独立合成层阻断 `backdrop-filter` 向下采样），导致深色磨砂控件发白发灰。若业务框架会对 `body` 施加 `transform`/`contain`，可改用独立的 `<div class="ambient-backdrop" aria-hidden="true"></div>` 置于应用根节点之前。

```css
*, *::before, *::after { box-sizing: border-box; }
[hidden] { display: none !important; } /* 防止 svg { display: block } 等作者样式覆盖原生 hidden */

html {
  background: var(--canvas); /* 视口超滚回弹兜底 */
}

body {
  margin: 0;
  background: transparent;   /* 透明且不设 isolation: isolate */
  color: var(--text);
  font-family: var(--font-sans);
  overflow-x: clip;          /* 防止窄屏溢出且不破坏 position: sticky */
}

body::before {
  content: '';
  position: fixed;
  inset: 0;
  z-index: var(--z-backdrop);
  pointer-events: none;
  background: var(--sky-backdrop); /* 消费单源 Token，自动随深色/系统深色切换 */
}
```

### 2.4 WCAG 2.1 色彩对比度核验矩阵

所有可读文本在基准画布（`#f4f7fc` / `#0b1220`）上均满足 WCAG AA（常规文本 `≥ 4.5:1`，非文本 UI 边界 `≥ 3.0:1`）；`--disabled-fg` 专用于禁用态（WCAG 豁免），绝不与可读辅助文 `--muted-quiet` 混用：

| 语义组合 | Light 前景 / 背景 | Light 对比度 | Dark 前景 / 背景 | Dark 对比度 | 达标等级 |
|---|---|---|---|---|---|
| 主文本 / 画布 | `#0f172a` / `#f4f7fc` | **16.5:1** | `#f5f7fb` / `#0b1220` | **17.4:1** | AAA |
| 静音辅助文 `--muted` | `#525f73` / `#f4f7fc` | **6.1:1** | `rgb(226 234 248 / 0.70)` / `#0b1220` | **7.7:1** | AA+ |
| 元信息 `--muted-quiet` | `#5e6c80` / `#f4f7fc` | **4.9:1** | `rgb(226 234 248 / 0.60)` / `#0b1220` | **5.9:1** | AA |
| 代码注释 `--syn-comment` | `#586578` / `#eff4fc` | **5.4:1** | `rgb(226 234 248 / 0.56)` / `#0a0f1a` | **5.3:1** | AA |
| 主按钮文案 / 主按钮底 | `#ffffff` / `#0f172a` | **17.8:1** | `#08090c` / `#ffffff` | **19.9:1** | AAA |
| 雾蓝选中字 / 雾蓝选中底 | `#1e3a8a` / `rgb(37 99 235 / 0.13)` | **8.4:1** | `#e8eeff` / `rgb(96 132 255 / 0.22)` | **10.2:1** | AAA |
| 异常状态标 / 异常底 | `#5c4b4e` / `rgb(15 23 42 / 0.07)` | **6.8:1** | `#d6b6b8` / `rgb(255 255 255 / 0.09)` | **7.9:1** | AAA |
| 阻断错误字 / 错误淡底 | `#9f2d27` / `rgb(180 35 24 / 0.08)` | **5.9:1** | `#ffb4ab` / `rgb(180 35 24 / 0.24)` | **8.1:1** | AAA |
| 禁用文字 `--disabled-fg` | `rgb(91 104 124 / 0.56)` | 禁用豁免 | `rgb(226 234 248 / 0.38)` | 禁用豁免 | 符合豁免 |

> **对比度红线**：可读文字及交互图标不得通过 `opacity < 0.6` 削弱至 `4.5:1 / 3.0:1` 以下（仅空矩阵占位符 `—`、纯装饰分隔点、角落辅助切换图标静止态豁免，且角落图标静止态 `opacity` 不低于 `0.60`）。

---

## 3. 排版、字阶与外部数据清洗

### 3.1 字体栈与跨平台渲染
```css
body { font-family: var(--font-sans); }
/* 仅在 2× 高分屏开启灰度抗锯齿，避免 1× 普通显示器字体发虚发细 */
@media (min-resolution: 2dppx) {
  body { -webkit-font-smoothing: antialiased; }
}
```
> 坚持零外链 WebFont，确保桌面端与网页冷启动零闪烁；**全站字重严格限定为跨平台静态字体原生支持的 4 档：`400`（常规）、`500`（中等）、`600`（半粗）、`700`（粗体）**，禁止使用 `540/640/760` 等在 Windows/CJK 上会不可预测塌缩的中间字重。

### 3.2 完整字阶规范表（唯一真源，下游章节仅引用层级名）

| 层级 | 字号 | 字重 | 行高 | 字距 | 颜色 | 特殊属性 | 适用场景 |
|---|---|---|---|---|---|---|---|
| **Web Hero H1** | `clamp(38px, 5.4vw, 62px)` | `700` | `1.1` | `-0.04em` | `--text` | `text-wrap: balance` | 官网/下载页首屏主标题 |
| **KPI Hero** | `clamp(34px, 2.8vw, 42px)` | `700` | `1.08` | `-0.04em` | `--text` | `tabular-nums` | 宽屏看板统计数字、定价大字 |
| **KPI Compact** | `clamp(24px, 2.2vw, 30px)` | `700` | `1.1` | `-0.03em` | `--text` | 单位 `0.58em · 500 · --muted` | `44rem` 长文档内嵌 4 列 KPI |
| **Focal H1** | `clamp(32px, 4vw, 40px)` | `700` | `1.18` | `-0.035em` | `--text` | — | 软件居中焦点页标题 |
| **Page / Doc H1** | `clamp(28px, 3.4vw, 36px)` | `700` | `1.2` | `-0.035em` | `--text` | — | 常规页、详情页、文档封面标题 |
| **Web Section H2** | `clamp(26px, 3vw, 34px)` | `700` | `1.22` | `-0.03em` | `--text` | — | 网站各章节主标题 |
| **Doc Section H2** | `22px–24px` | `700` | `1.3` | `-0.025em` | `--text` | 上距 `48px`，无底横线 | 长文档二级标题 |
| **Brand Wordmark** | 桌面 `22px` / 网站 `18px` | `700` | `1.0` | `-0.035em` | `--text` | `white-space: nowrap` | 侧栏（配 `36px` 图标）/ 顶栏（配 `26px` 图标） |
| **Panel H2 / Doc H3** | `16px–19px` | `600` | `1.32` | `-0.02em` | `--text` | — | 左栏分组名、弹窗标题、文档三级标题 |
| **Item Title / FAQ Q** | `15px–16px` | `600` | `1.35` | `-0.015em` | `--text` | — | 列表主标题、文件名、网站 FAQ 问题、特性小标题 |
| **Body / Input** | `15px`（长文档 `15.5px`） | `400` | `1.55`（长文档 `1.75`） | `0` | `--text` | — | 正文、输入框文本、按钮文案 |
| **Nav / Control** | `13.5px–14px` | `500` | `1.35` | `0` | `--muted` / `--text` | 激活态 `600` | 导航项、多选胶囊、幽灵按钮、页脚链接 |
| **Field / Table Head** | `12.5px` | `600` | `1.35` | `+0.02em` | `--muted` | — | 输入框字段名、数据表头列名、页脚列头 |
| **Caption / Meta** | `12px` | `400` | `1.4` | `0` | `--muted-quiet` | `tabular-nums` + 单行截断 | 文件路径、图注 `<figcaption>`、版本号 |
| **Micro Badge** | `11.5px` | `600` | `1.2` | `+0.01em` | `--status-fg` / `--selection-fg` | `tabular-nums` | 状态胶囊、代码徽章（如 `v2.4`、`ID-01`） |

### 3.3 展示层外部数据清洗（仅当展示第三方目录/抓取数据时适用）
1. **去重前缀**：若外部标题已包含编号前缀（如 `042 - 项目名称`），拼接时自动去重，只显示一次 `042 项目名称`。
2. **去噪音后缀**：在快捷胶囊、最近记录和详情标题中，剥离第三方来源夹带的营销后缀、表情符号或冗余分类括号，保持标题短促干净。
3. **长路径与长哈希**：本地绝对路径或 64 位校验码统一单行省略（`white-space: nowrap; overflow: hidden; text-overflow: ellipsis;`）并配 `title` 全文提示；多行展示时对代码/哈希类加 `.break-token { overflow-wrap: anywhere; }`。

---

## 4. 间距、圆角、光学层级、Z-Index 与动效系统

### 4.1 格式塔留白节奏（用空间替代分割线）

| 关系层级 | 推荐间距 | 示例 |
|---|---|---|
| **微关联（Icon ↔ Label / Field Label ↔ Input）** | `6px–10px` | 图标与文字 `gap: 6px`；字段名与输入框 `gap: 8px` |
| **同组并列控件（Pill ↔ Pill / Row Action ↔ Action）** | `4px–10px` | 行尾幽灵按钮 `gap: 4px`；考季胶囊 `gap: 9px` |
| **表单行间距（Field ↔ Field）** | `20px–26px` | 批量下载/智能组卷各表单项 `gap: 22px–26px` |
| **页面级分组（Section ↔ Section）** | `34px–44px` | 设置页「外观 / 保存位置 / 下载设置」`gap: 34px` |
| **分栏开放通道（Main ↔ Side Rail）** | `48px` (`3rem`) | 考纲章节流与右侧排名栏之间用 `3rem` 留白替代竖线 |
| **画布顶部呼吸（Top Optical Offset）** | `36px` / `clamp(16px, 4.5vh, 52px)` | 主舞台顶部自然留白，给视觉呼吸感 |

### 4.2 光学层级表（Elevation Stack · GPU 预算控制）

> **性能与层叠架构原则**：`backdrop-filter` 仅限用于 **宏观常驻栏（L1）、唯一聚光焦点（L4）与瞬时浮层（L5）**，同屏并发模糊层控制在 `2–3` 层以内；高频重复的 **L3 悬浮控件（输入框、次按钮、筛选胶囊）使用高不透明度半透明实色（`--surface-glass-input` 等）而非逐个加 `backdrop-filter`**，在平滑天光画布上视觉几乎一致，且避免 20+ 模糊合成层导致的滚动掉帧。所有 L5 浮层（弹窗/抽屉/弹出菜单/Tooltip）必须挂载到原生 Top Layer（`<dialog>` / Popover API）或 `<body>` Portal，禁止嵌套在带 `backdrop-filter` 的父容器内。

| 层级 | 名称 | 材质 recipe | 允许使用者 |
|---|---|---|---|
| **L0** | 天光画布 | `--sky-backdrop` 固定径向蓝光渐变 | 全局 `body::before` |
| **L1** | 导航玻璃 | `--nav-bg` / `--nav-mega-bg` + `backdrop-filter: blur(28px) saturate(150%)` | 左侧导航栏、网站悬浮顶栏与展开幕帘 |
| **L2** | 悬停微雾 | `--surface-hover-row`，无投影、无模糊 | 列表行、矩阵格、章节悬停态 |
| **L3** | 悬浮控件 | `--surface-glass-input` / `--surface-glass-btn` + 镜面高光边 + `--shadow-input`（无强制模糊） | 输入框、下拉框、次按钮、未选胶囊 |
| **L4** | 聚光玻璃 | `--surface-glass-lens` + `blur(22px)` + `border: 1px solid var(--spotlight-border)` + `--shadow-lens` | 全屏唯一选中焦点项（当前章节、推荐定价档） |
| **L5** | 模态浮层 | `--surface-strong` + `blur(24px)` + `border: 1px solid var(--edge-glass)` + `--shadow-modal` | 弹窗、抽屉、弹出菜单、Toast、Tooltip（遮罩须为兄弟节点或 `::backdrop`） |

#### 4.2.1 Z-Index 全局层级契约
变量统一定义在 §2.2 `:root`（`--z-backdrop: -1` → `--z-base: 0` → `--z-sticky: 20` → `--z-chrome: 40` → `--z-dropdown: 100` → `--z-drawer: 200` → `--z-modal: 300` → `--z-toast: 400` → `--z-tooltip: 500`）。严禁硬编码 `z-index: 9999`。

#### 4.2.2 无毛玻璃与「减弱透明度」降级（含系统深色双轨）
```css
@supports not ((backdrop-filter: blur(1px)) or (-webkit-backdrop-filter: blur(1px))) {
  :root {
    --nav-bg: #eef4fc; --nav-mega-bg: #f4f7fc; --surface: #ffffff;
    --surface-glass-input: #ffffff; --surface-glass-btn: #ffffff;
    --surface-glass-lens: #ffffff; --surface-strong: #ffffff;
  }
  :root[data-theme='dark'] {
    --nav-bg: #0c1018; --nav-mega-bg: #0b101b; --surface: #121826;
    --surface-glass-input: #141c2c; --surface-glass-btn: #161f30;
    --surface-glass-lens: #182236; --surface-strong: #101725;
  }
  @media (prefers-color-scheme: dark) {
    :root:not([data-theme='light']) {
      --nav-bg: #0c1018; --nav-mega-bg: #0b101b; --surface: #121826;
      --surface-glass-input: #141c2c; --surface-glass-btn: #161f30;
      --surface-glass-lens: #182236; --surface-strong: #101725;
    }
  }
}
/* 同步镜像至 @media (prefers-reduced-transparency: reduce) 响应操作系统「减弱透明度」设置 */
```

### 4.3 动效、微交互曲线与减动效契约

| 动效类别 | 时长 | 缓动函数 | 属性范围 |
|---|---|---|---|
| 按钮/行悬停微浮 | `120ms–140ms` | `cubic-bezier(0.2, 0, 0, 1)` | `background-color`, `color`, `opacity`, `transform: translateY(-1px)` |
| 控件聚焦/选中切换 | `150ms` | `ease` | `border-color`, `box-shadow`, `background-color` |
| 开关滑块滑动 | `160ms` | `cubic-bezier(0.2, 0, 0, 1)` | `transform: translateX(16px)` |
| 聚光玻璃浮现 | `180ms` | `ease` | `background-color`, `box-shadow`, `border-color` |
| 弹出菜单/Popover 入场 | `150ms` | `cubic-bezier(0.16, 1, 0.3, 1)` | `opacity: 0 → 1`, `transform: scale(0.97) translateY(-4px) → none` |
| 弹窗/抽屉入场与退场 | 入 `200ms` / 退 `140ms` | `cubic-bezier(0.16, 1, 0.3, 1)` | `opacity`, `transform`（退场永远比入场快 30%） |
| 骨架屏流光 | `1600ms` | `ease-in-out infinite` | `background-position`（极低振幅冷灰流光） |
| 加载旋转 | `1000ms` | `linear infinite` | `transform: rotate(1turn)` |

```css
/* 减动效无障碍强制降级 */
@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after {
    animation-duration: 0.01ms !important;
    animation-iteration-count: 1 !important;
    transition-duration: 0.01ms !important;
    scroll-behavior: auto !important;
  }
}
```

### 4.4 焦点环、高对比模式与触控热区契约
- **键盘焦点**：仅通过 `:focus-visible` 显示 `outline: 2px solid var(--accent); outline-offset: 2px;`（鼠标点击不残留蓝框）。输入框聚焦时使用 `border-color: var(--accent-focus)` + `box-shadow: 0 0 0 3px var(--focus-ring)`，同时保留 `outline: 2px solid transparent;` 以便 Windows 高对比度模式（`forced-colors: active`）自动接管焦点框。
- **粗指针触控扩展（`@media (pointer: coarse)`）**：触屏设备上，所有紧凑按钮、复选框、开关与图标按钮通过 `min-block-size: 44px` 或伪元素热区扩展（`::after { content: ''; position: absolute; inset: -8px; }`）确保有效点击区 `≥ 44×44px`。
- **禁用态全局契约**：所有禁用控件统一 `opacity: var(--disabled-opacity)`（`0.4`）或前景 `--disabled-fg` + `cursor: not-allowed` + `box-shadow: none`。

---

## 5. 窗口骨架、导航与跨介质响应式断点

### 5.1 桌面窗口框架（macOS & Windows）
- **macOS**：启用无边界叠加标题栏（如 Tauri `TitleBarStyle::Overlay` + `hidden_title(true)`，或 Electron `titleBarStyle: 'hiddenInset'`），让天光画布与左侧栏毛玻璃延展到窗口顶缘；左侧栏顶部预留 `padding-block-start: 48px` 避让交通灯；顶缘 `36px` 拖拽区标记 `data-tauri-drag-region` / `-webkit-app-region: drag`，可交互控件内显式 `-webkit-app-region: no-drag`。
- **Windows**：默认使用系统原生细标题栏或 Overlay 标题栏；若启用 Overlay，窗口右上角预留 `138px × 32px` 最小化/最大化/关闭安全区，主舞台顶部操作栏位于 `padding-block-start: 36px` 以下。
- **默认尺寸**：建议 `1240×860` ~ `1280×860`，最小 `800×600` ~ `900×600`。
- **导航层级安全阀**：聚焦型工具软件侧栏控制在 `4–5` 项且不设冗余顶栏；若产品信息架构深度 `≥ 3` 层（如多工作区 SaaS / IDE），允许侧栏折叠分组并在详情页使用单行轻量面包屑。

### 5.2 侧栏导航规范（Sidebar Rail）
```text
┌───────────────────┐
│  [48px 交通灯留白] │  ← padding: 48px 16px 18px; width: 13.5rem
│  [36px图标] 品牌名  │  ← gap: 11px，下留白 24px
│                   │
│  ┌─────────────┐  │
│  │ ● 首页       │  │  ← 42px 高，padding: 0 14px，gap: 10px，圆角 12px，纯白浮起胶囊
│  └─────────────┘  │
│    ○ 二级页 A      │  ← 透明无框，静音灰，悬停 bg: --subtle / fg: --text，项间 gap: 4px
│    ○ 二级页 B      │
│    ○ 设置          │
│                   │
│                   │
│  ☾                │  ← margin-top: auto，32×32 单图标一键直切，opacity: 0.46
└───────────────────┘
```
- 主舞台内容区外边距：`padding: var(--stage-pad-y) var(--stage-pad-x)`（`36px clamp(24px, 4vw, 48px)`），保证左右视觉呼吸与侧栏协调。
- 导航项严格控制在 **4–5 项**，超过则合并二级结构。
- 左侧栏底部**只放一个 32×32 静音单图标一键主题切换**；右下角不堆积任何杂项图标。

### 5.3 跨介质响应式断点与防溢出契约（软件 · 网站 · 文档）

> **防 390px 移动端横向溢出的 3 条铁律**：
> 1. 所有 CSS Grid / Flex 主内容容器与子项必须显式声明 `min-width: 0;`（否则宽表格、长 URL 或 `<pre>` 会撑破视口导致右侧整片裁切）；
> 2. 所有数据表、矩阵、代码块与宽图表外层包一层 `.scroll-x { overflow-x: auto; max-width: 100%; }`；
> 3. `body` 设 `overflow-x: clip;`（绝不用 `hidden`，以免破坏 `position: sticky`）。

| 介质 | 断点 | 布局降级策略 |
|---|---|---|
| **桌面软件** | `> 1050px` | 标准态：左侧 `13.5rem` 固定侧栏 + 主舞台多列网格/分栏完全展开 |
| **桌面软件** | `721px – 1050px` | 看板/组卷双栏折叠为单列（垂直间距 `2rem`），章节网格 `repeat(auto-fit, minmax(13rem, 1fr))` |
| **桌面软件** | `≤ 720px` | 双列编辑页（设置 / 数据包）`11.5rem 1fr` 折叠为单列上下排布 |
| **桌面软件** | `≤ 680px` | 侧栏转为顶部横向导航条（高度 `56px`）：品牌图标缩至 `24px` 居左，导航项改为等分标签，主题切换图标移至顶条最右侧 |
| **网站/官网** | `≤ 960px` | 3 列特性带、3 档定价与图文双栏折叠为单列（垂直间距 `28px–36px`） |
| **网站/官网** | `≤ 840px` | 顶栏保持单行 `56px`（左 Brand + 右主题切换 + 菜单按钮），桌面悬停展开幕帘切换为全屏/右侧 L5 磨砂抽屉（内部使用 `<details>` 纵向手风琴，`44px` 行高）；Hero 双按钮 `flex-wrap: wrap` 居中 |
| **长文档** | `≤ 980px` | 左侧 `13rem` 吸顶目录折叠为正文顶部的无框 `<details class="toc-mobile"><summary>目录</summary>...</details>`（绝不平铺占满半屏）；4 列文档 KPI 转为 `2×2` 网格 |
| **长文档** | `≤ 640px` | 文档水平内边距缩至 `20px`，H1 缩至 `26px`，表格与代码块仅在自身 `.scroll-x` 容器内横向滚动，绝不撑宽正文 |

---

## 6. 五大通用页面原型（含线框与 CSS）

> **线框符号约定**：以下 ASCII 线框中的 `[search]`、`[eye]`、`[folder]` 等占位标记均代表 §10.2 规定的单色 SVG 线框图标，实现时严禁使用彩色 Emoji。

### 原型 A · 垂直居中焦点页（Search / Batch / Generator）
```text
                    [最近记录：项目 A]   [项目 B]

                               检索

         ╭───────────────────────────────────────────────╮
         │ [search]  输入名称、标签或编号            (→)  │
         ╰───────────────────────────────────────────────╯

             [ 胶囊流 / 成对胶囊控件 / 雾蓝多选胶囊 ]

                         ╭───────────────╮
                         │   主行动按钮    │
                         ╰───────────────╯
```
- **核心 CSS**：
```css
.focal-stage {
  min-block-size: calc(100dvh - 80px);
  max-inline-size: var(--measure-focal); /* 搜索页可放宽至 46rem */
  margin-inline: auto;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 28px;
  padding-block: 16px 40px;
}
.focal-stage > h1 {
  text-align: center;
  font-size: clamp(32px, 4vw, 40px);
  letter-spacing: -0.035em;
}
.focal-stage .btn-primary {
  align-self: center;
  min-block-size: 48px;
  padding-inline: 30px;
}
```

### 原型 B · 左标右控双列编排（Settings / Preferences）
```text
设置                                           [可选：顶栏次操作]

  外观              [ 跟随系统        ⌄ ]

  保存位置          当前：/Users/.../Downloads/AppName
                    [ 选择文件夹… ]   在文件管理器中打开
                    ▸ 手动输入路径
                    (● ) 平铺保存

  并发设置          同时任务数      请求上限
                    [   4   ]      [   5   ]
```
- **核心 CSS（含窄屏防隐式列重置）**：
```css
.editorial-page {
  max-inline-size: var(--measure-editorial);
  margin-inline: auto;
  padding-block-start: clamp(20px, 5vh, 48px);
  display: grid;
  gap: 34px;
}
.editorial-group {
  display: grid;
  grid-template-columns: minmax(10rem, 11.5rem) minmax(0, 1fr);
  column-gap: 32px;
  row-gap: 14px;
  align-items: start;
}
.editorial-group > .group-label {
  grid-column: 1;
  grid-row: 1; /* 禁止写 span N：右侧子项较少时会把空行拉高造成巨大垂直空洞 */
  padding-block-start: 6px;
}
.editorial-group > :not(.group-label) { grid-column: 2; }

@media (max-width: 720px) {
  .editorial-group { grid-template-columns: minmax(0, 1fr); }
  .editorial-group > :not(.group-label) { grid-column: 1; }
}
```

### 原型 C · 无框通透列表页（Downloads / Library / Favorites）
```text
文件管理                                [ 核验完整性 ]  [ 刷新记录 ]

╭───────────────────────────────────────────────────────────────────╮
│  [search]  搜索文件名、类别或状态                                  │
╰───────────────────────────────────────────────────────────────────╯

  [✓]  2026_Q2_Report.pdf    [已保存]            [eye] 预览  [folder] 显示文件
       /Users/.../Downloads/App/2026_Q2_Report.pdf

  [ ]  2025_Q4_Archive.pdf   [• 本地文件已缺失]   [eye] 预览  [folder] 显示文件
       /Users/.../Downloads/App/2025_Q4_Archive.pdf
```
- **要点**：列表无外框、无行线；每行用负水平边距（`margin-inline: -16px; padding: 14px 16px; border-radius: var(--r-row);`，`≤ 640px` 收敛为 `-12px`）实现悬停白雾浮起；主标题与状态标放同一行，路径静音单行省略。

### 原型 D · 瑞士无框数据带 + 单点磨砂聚光（Dashboard / Overview）
```text
概览与分布                                     ( 导出报告 )  [ 刷新统计 ]

条目总数          覆盖模块          已归档            累计分值
248               36                84                1,920

╭──────────────────╮
│ 01        18.40% │   02        14.20%     03        12.85%     热点排行
│ Core Engine      │   Storage              Sync                 (模块)  细分项
│ 核心引擎          │   持久化存储            增量同步
│ ━━━━━━━━━━━───   │   ━━━━━━━───────       ━━━━━━────────       01 Core Engine
╰──────────────────╯                                             02 Storage
```
- **要点**：KPI 指标带无盒无线；内容块网格只有当前唯一选中的 1 项拥有 L4 磨砂聚光玻璃，其余透明直出；右栏与主栏之间用 `3rem` 留白替代竖线。

### 原型 E · 详情沉浸页与无按钮排印矩阵（Entity Detail / Matrix）
```text
< 返回列表
042 核心模块  ☆                                        ( 矩阵视图 )  按周期查看

起始年        结束年
[  2024  ]   [  2026  ]   [ 应用范围 ]

周期        组别 A     组别 B     组别 C     组别 D     汇总
2026 Q4        —          —          —          —         —
2026 Q2     PDF CSV    PDF CSV  [ PDF CSV ]  PDF CSV     汇总
2026 Q1     PDF CSV    PDF CSV    PDF CSV    PDF CSV     汇总
```
- **要点**：进入实体页立即收起搜索框；无表格线、无外框、无成排按钮边框；仅当前选中/悬停单元格亮起雾蓝聚光块。

---

## 7. 全量 20 类控件规范

> **控件通用约定**：
> 1. 所有控件的颜色与交互态均以 §2.2 CSS Token 为唯一真源，焦点环、触控热区（`≥ 44px`）与禁用态遵循 §4.4 全局契约；
> 2. 所有尺寸基于 `4px` 栅格，字重限定 `400 / 500 / 600 / 700`；
> 3. 下文按功能分为四组：行动与按钮（7.1–7.4）、输入与表单（7.5–7.11）、数据与展示（7.12–7.16）、浮层与反馈（7.17–7.20）。

---

### 7.1 主按钮（Primary CTA）

- **标准类名**：`.btn-primary`（每屏最多 **1 个**，承载最核心行动）。
- **结构**：`[可选前置 16px 图标 / Loading 时切换为 14px Spinner]` + `2–6 字短动词` + `[可选后置箭头]`，`gap: 8px`。
- **尺寸阶梯（与 7.2 次按钮完全等高对齐）**：

| 档位 | 高度 | 水平内边距 | 圆角 | 字号 / 字重 | 图标 | 适用场景 |
|---|---|---|---|---|---|---|
| `sm` | `34px` | `14px` | `999px` | `13px` / `600` | `14px` | 紧凑工具条、行内确认 |
| `md`（默认） | `42px` | `22px` | `999px` | `14.5px` / `600` | `16px` | 表单提交、弹窗主行动 |
| `lg`（焦点页） | `48px` | `30px` | `999px` | `15.5px` / `600` | `17px` | 居中焦点页 / Hero / 下载页唯一 CTA |

- **状态矩阵（消费 §2.2 Token）**：Default（`--primary-bg` / `--primary-fg` / `--primary-shadow`）→ Hover（`--primary-hover` / `--primary-shadow-hover` / `translateY(-1px)`）→ Active（`--primary-active` / `translateY(0)`）→ Loading（保持原宽防抖动 + `aria-busy="true"` + 锁定点击）→ Focus-Visible / Disabled 继承 §4.4。
- **ARIA 与 Do/Don't**：使用原生 `<button>`；支持 `Enter`/`Space`；严禁用高饱和蓝 `#2563eb` 实底或同屏并列多个主按钮。
- **生产 CSS**：
```css
.btn-primary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-block-size: 42px;
  padding: 0 22px;
  border: 1px solid transparent;
  border-radius: var(--r-pill);
  background: var(--primary-bg);
  color: var(--primary-fg);
  font-family: inherit;
  font-size: 14.5px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  box-shadow: var(--primary-shadow);
  cursor: pointer;
  transition: background-color 130ms ease, box-shadow 130ms ease, transform 130ms ease;
}
.btn-primary:hover:not(:disabled) {
  background: var(--primary-hover);
  box-shadow: var(--primary-shadow-hover);
  transform: translateY(-1px);
}
.btn-primary:active:not(:disabled) {
  background: var(--primary-active);
  transform: translateY(0);
}
.btn-primary:disabled {
  background: var(--subtle);
  color: var(--disabled-fg);
  box-shadow: none;
  cursor: not-allowed;
}
```

---

### 7.2 次按钮（Secondary Frosted Pill）

- **标准类名**：`.btn-secondary`（与 `.btn-primary` 共享 `34 / 42 / 48px` 三档高度，水平内边距 `14 / 18 / 24px`，圆角 `999px`，字重 `500`）。
- **状态矩阵（消费 §2.2 Token）**：Default（`--surface-glass-btn` / `1px solid var(--edge-specular)` / `--text` / `--shadow-btn`）→ Hover（`--btn-secondary-hover-bg` / `--btn-secondary-hover-border` / `--btn-secondary-hover-fg` / `translateY(-1px)`）→ Active（`--selection-bg-hover` / `translateY(0)`）→ Focus-Visible / Disabled 继承 §4.4。
- **Do / Don't**：用于顶栏 CTA、取消、刷新等次级操作；列表行尾高频动作必须降级为 7.3 幽灵按钮。

---

### 7.3 行内幽灵按钮与克制危险操作（Ghost Action & Restrained Destructive）

- **定位与边界**：专用于**高频重复出现**的列表行尾操作（如 `预览`、`显示文件`、`移除`、`在访达中打开`）以及详情页左上角返回按钮（`< 找卷`）。平时隐身不抢戏，悬停才浮现微光胶囊。
- **结构解剖**：
```text
  ( ① 14px 线框图标  ② 2–5 字短词 )    ← 默认完全透明无框无下划线
```
- **尺寸规格**：高度 `32px–34px` · 水平内边距 `10px–12px` · 圆角 `999px` · 字号 `13px–13.5px` · 字重 `540` · 图标与文字间距 `6px` · 按钮间间距 `4px`。
- **全状态视觉矩阵（Light & Dark）**：

| 状态 | 普通幽灵（Light / Dark） | 克制危险幽灵 `.destructive`（Light / Dark） |
|---|---|---|
| **Default** | bg `transparent` · fg `--muted`（禁止下划线/蓝字） | bg `transparent` · fg `--muted`（**静止态严格不发红！**） |
| **Hover** | bg `--surface-hover-ghost` · fg `--text` · shadow `0 2px 8px rgb(15 23 42 / 0.05)`（Dark 无影） | bg `--surface-hover-ghost` · fg `#6b4548` / `#e4b5b8`（灰玫瑰暗红，绝不用 `#ff0000`） |
| **Active** | bg `rgb(30 64 175 / 0.09)` / `rgb(255 255 255 / 0.14)` | 同左 |
| **Focus-Visible** | `outline: 2px solid var(--accent); outline-offset: 2px;` | 同左 |
| **Disabled** | bg `transparent` · `opacity: 0.36` · `cursor: not-allowed` | 同左 |

- **无障碍契约**：视觉文字极简（如 `显示文件`），必须用 `aria-label="在访达中显示 9702_s25_qp_22.pdf"` 为读屏软件补齐完整上下文。
- **Do / Don't**：
  - **Do**：用 `14px` 1.5px 描边线框图标 + 2–4 字短词。
  - **Don't**：严禁 `color: #2563eb; text-decoration: underline` 网页蓝链；严禁列表里一排刺眼大红「删除」字样。

---

### 7.4 纯图标按钮与角落微弱工具按钮（Icon Button & Corner Utility）

- **定位与边界**：
  - **常规工具图标按钮**（弹窗关闭 `×`、收藏星标 `☆/★`、清除搜索 `×`）：用于语义完全自明的单图标操作。
  - **角落常驻微弱图标**（如侧栏左下角深浅一键切换 `☀/☾`）：视觉极度退让，绝不喧宾夺主。
- **尺寸阶梯**：
  - `sm`：`28×28px`（仅允许嵌套在搜索框或行内，内部图标 `14px`）
  - `md`（默认）：`32×32px`（角落开关、收藏星标，内部图标 `15–16px`）
  - `lg`：`36×36px`（弹窗关闭、PDF 阅读器顶栏，内部图标 `18px`）
- **全状态视觉矩阵（Light & Dark）**：

| 状态 | 常规图标按钮 | 角落微弱工具按钮（左下角深浅切换） | 激活态（如已收藏 `★`） |
|---|---|---|---|
| **Default** | bg `transparent` · fg `--muted` · `opacity: 0.85` | bg `transparent` · fg `--muted` · **`opacity: 0.60`** | bg `--selection-bg` · fg `--selection-fg` · `opacity: 1` |
| **Hover** | bg `--subtle` · fg `--text` · `opacity: 1` | bg `--subtle` · fg `--text` · **`opacity: 1`** | bg `--selection-bg-hover` · fg `--selection-fg` |
| **Active** | `transform: scale(0.95)` | `transform: scale(0.95)` | `transform: scale(0.95)` |
| **Focus-Visible** | `outline: 2px solid var(--accent); outline-offset: 2px; opacity: 1;` | 同左 | 同左 |
| **Disabled** | `opacity: 0.3; cursor: not-allowed;` | 同左 | 同左 |

- **交互与 ARIA 契约**：
  - **必须提供 `aria-label` 与 `title`**（如浅色态 `aria-label="切换到深色外观"`，深色态 `aria-label="切换到浅色外观"`）；
  - 切换类图标（收藏、主题）必须声明 `aria-pressed="true|false"`；
  - **一键主题切换「单图标极性」铁律**：
    - **严禁在同一按钮内并排绘制太阳和月亮两个图标**（务必配 §2.3 `[hidden] { display: none !important; }` 防作者 CSS 覆盖）；
    - 浅色视觉态下**仅渲染单一弯月图标**（表示点击切入深色）；深色视觉态下**仅渲染单一太阳图标**（表示点击切回浅色）；
    - 从 `system` 跟随态点击时，读取当前实际视觉态（`matchMedia('(prefers-color-scheme: dark)').matches`），直接翻转并持久化写入显式 `light` / `dark`（同时通过 `CustomEvent` 同步设置页下拉框）；
    - 侧栏左下角深浅图标为**一键直切**，严禁弹出原生 `<select>` 下拉框。
- **标准单图标 SVG（`16×16` · `stroke-width: 1.65`）**：
```html
<!-- 浅色态显示（点击切深色）：单一弯月 -->
<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d="M20.5 14.5A8.5 8.5 0 1 1 9.5 3.5a6.8 6.8 0 0 0 11 11Z"/>
</svg>
<!-- 深色态显示（点击切浅色）：单一太阳 -->
<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <circle cx="12" cy="12" r="4"/>
  <path d="M12 2.5v2M12 19.5v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2.5 12h2M19.5 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"/>
</svg>
```

---

### 7.5 单行文本与数字输入框（Text / Number Input）

- **定位与边界**：独立表单字段、年份区间数字框、设置项文本/数值输入。**不套外层白卡片**，字段名（`12.5px` 静音灰）直接位于磨砂胶囊上方 `8px` 处。
- **结构解剖**：
```text
  ① 字段名（12.5px · 600 · --muted，可选）
  ╭────────────────────────────────────╮
  │  ② 输入文本 / 占位符      [③ 清空×] │  ← 磨砂圆胶囊 + 镜面白边
  ╰────────────────────────────────────╯
  ④ 仅校验失败时浮现的单行错误提示（12px · --error-fg）
```
- **尺寸阶梯与特化变体**：

| 变体 | 高度 | 宽度策略 | 内边距 | 圆角 | 字号 | 特殊规则 |
|---|---|---|---|---|---|---|
| **常规文本输入框** | `44px` | `100%`（上限 `28rem`） | `10px 18px` | `999px` | `15px` | 完整磨砂材质 |
| **紧凑数字输入框** | `40px` | 4 位年份 `6.4rem`；5–6 位数值 `7.5rem–8.5rem` | `0 12px` | `999px` | `15px` / `600` | `text-align: center; font-variant-numeric: tabular-nums;`**必须隐藏原生 spin 箭头**；单位统一写在上方字段名括号内（如 `采样率 (Hz)`），不在胶囊内拼单位 |
| **焦点页双列数字框** | `48px` | `1fr 1fr`（`gap: 14px`） | `0 18px` | `999px` | `15.5px` / `600` | 专用于原型 A 垂直居中表单（与全宽主输入框视觉等齐） |
| **焦点页主输入框** | `54px` | `100%`（上限 `38rem`） | `0 24px` | `999px` | `16px` | 升级为 `--shadow-hero-input` |

- **全状态视觉矩阵（Light & Dark）**：

| 状态 | Light 视觉规范 | Dark 视觉规范 |
|---|---|---|
| **Default** | bg `rgb(255 255 255 / 0.84)` · `blur(16px)` · border `1px solid rgb(255 255 255 / 0.92)` · fg `#0f172a` · `--shadow-input` | bg `rgb(255 255 255 / 0.07)` · `blur(16px)` · border `1px solid rgb(255 255 255 / 0.14)` · fg `#f5f7fb` · `0 8px 24px rgb(0 0 0 / 0.28)` |
| **Hover** | bg `rgb(255 255 255 / 0.94)` · border `rgb(37 99 235 / 0.22)` | bg `rgb(255 255 255 / 0.1)` · border `rgb(255 255 255 / 0.22)` |
| **Focus** | bg `#ffffff` · border `rgb(37 99 235 / 0.42)` · shadow `0 10px 28px rgb(37 99 235 / 0.12), 0 0 0 3px var(--focus-ring)` · `outline: none` | bg `rgb(16 23 37 / 0.92)` · border `rgb(118 144 255 / 0.55)` · shadow `0 0 0 3px var(--focus-ring)` · `outline: none` |
| **Error** | border `--error-border` · shadow `0 0 0 3px rgb(180 35 24 / 0.12)` · `aria-invalid="true"` | border `rgb(255 180 171 / 0.45)` · shadow `0 0 0 3px rgb(180 35 24 / 0.24)` |
| **Disabled / ReadOnly** | bg `--subtle` · border `--line` · fg `--muted-quiet` · shadow `none` | bg `rgb(255 255 255 / 0.03)` · border `rgb(255 255 255 / 0.07)` · fg `rgb(226 234 248 / 0.36)` |
| **Placeholder** | fg `--muted` · `opacity: 0.72` | fg `--muted` · `opacity: 0.62` |

- **生产 CSS（隐藏数字微调箭头 + 防年份截断）**：
```css
input[type='number']::-webkit-inner-spin-button,
input[type='number']::-webkit-outer-spin-button {
  -webkit-appearance: none;
  margin: 0;
}
input[type='number'] {
  -moz-appearance: textfield;
  appearance: textfield;
  font-variant-numeric: tabular-nums;
}
```

---

### 7.6 复合搜索胶囊（Composite Search Pill）

- **标准类名**：`.search-pill`（列表过滤型 `.search-pill--inline` 高 `46px`；首页焦点型 `.search-pill--hero` 高 `62px`、`border-radius: var(--r-search)`）。
- **结构**：外层承载磨砂/半透明底、圆角、投影与 `:focus-within` 光晕；内部由 `18px` 搜索图标 + 透明 `<input type="search">` + 输入非空时淡入的 `28×28` 清除钮 +（可选）右侧 `44×44` 圆形主提交钮组成。
- **重置规范**：优先将通用输入框样式限定在 `.input-field` 而非裸标签 `input`；若工程中存在全局 `input` 样式，`.search-pill input` 必须在浅色、深色与系统深色下以同等或更高优先级清空内部背景、边框、阴影与 WebKit 原生叉号：
```css
.search-pill :where(input),
.search-pill :where(input:focus),
:root[data-theme='dark'] .search-pill :where(input),
:root[data-theme='dark'] .search-pill :where(input:focus) {
  border: 0;
  border-radius: 0;
  background: transparent;
  backdrop-filter: none;
  -webkit-backdrop-filter: none;
  box-shadow: none;
  outline: none;
  padding: 0;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme='light']) .search-pill :where(input),
  :root:not([data-theme='light']) .search-pill :where(input:focus) {
    border: 0;
    border-radius: 0;
    background: transparent;
    backdrop-filter: none;
    -webkit-backdrop-filter: none;
    box-shadow: none;
    outline: none;
    padding: 0;
  }
}
.search-pill input[type='search']::-webkit-search-cancel-button,
.search-pill input[type='search']::-webkit-search-decoration {
  -webkit-appearance: none;
  appearance: none;
}
.search-pill:focus-within {
  border-color: var(--accent-focus);
  box-shadow: var(--shadow-hero-input), 0 0 0 3px var(--focus-ring);
}
```
- **键盘与 ARIA 契约**：外层使用 `<search>` 或 `role="search"`；全局 `⌘K / Ctrl+K` 聚焦并全选；`Esc` 第一次清空、第二次失焦；带候选列表时实现 `role="combobox" aria-expanded aria-controls` + `role="listbox"`，支持 `↑/↓` 与 `Enter`。

---

### 7.7 多行文本域（Textarea）

- **定位与边界**：需要输入多行自然文本、备注、JSON/YAML 或自定义规则时使用（如题干编辑、批量代码粘贴）。
- **结构与尺寸**：
  - 最小高度 `104px`（约 3.5 行），`padding: 14px 18px`，**圆角改为 `18px`**（严禁对多行文本域使用 `999px` 导致文字被切角），`line-height: 1.6`，`resize: vertical`。
  - 材质、边界与六态颜色完全继承 **7.5 独立输入框**。
  - 若有字数限制，右下角悬浮极简等宽计数（`11.5px · --muted-quiet · tabular-nums`），超出阈值才转 `--error-fg`。
- **Do / Don't**：
  - **Do**：`border-radius: 18px` + `resize: vertical`。
  - **Don't**：严禁水平拖拽撑爆双列布局；严禁 `999px` 大圆角。

---

### 7.8 下拉选择框（Select Pill）

- **定位与边界**：有限互斥单选（`3–12` 项），超过 15 项改用带候选列表的 Combobox（7.6）。
- **尺寸规格**：与 7.5 独立输入框等高对齐——常规 `44px`、焦点页 `52px`，圆角 `999px`，`padding: 0 38px 0 18px`。
- **跨平台避坑与标准结构**：禁止用 `data:image/svg+xml` 背景图画下拉箭头（无法继承 `currentColor` 做深浅/悬停平滑过渡），采用 `.select-wrap` 外壳 + 右侧 `pointer-events: none` 内联 `<svg>`；`<option>` 直接消费 `--option-bg / --option-fg` 避免深色模式白底白字：
```html
<div class="select-wrap">
  <select aria-label="外观">
    <option value="system">跟随系统</option>
    <option value="light">浅色</option>
    <option value="dark">深色</option>
  </select>
  <svg class="select-chevron" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="m6 9 6 6 6-6"/>
  </svg>
</div>
```
```css
.select-wrap { position: relative; display: inline-flex; align-items: center; color: var(--muted); }
.select-wrap:hover, .select-wrap:focus-within { color: var(--text); }
.select-wrap select { appearance: none; -webkit-appearance: none; min-block-size: 44px; padding-inline: 18px 38px; width: 100%; }
.select-chevron { position: absolute; inset-inline-end: 14px; pointer-events: none; transition: color 130ms ease; }
select option { background: var(--option-bg); color: var(--option-fg); }
```
- **状态矩阵**：继承 **7.5 独立输入框**（消费 `--surface-glass-input`、`--input-hover-*`、`--input-focus-bg`）。

---

### 7.9 多选筛选胶囊与分段切换（Filter Pills & Segmented Control）

- **定位与边界**：
  - **多选筛选胶囊（Filter Pills）**：独立开关集合，支持多选（如「考季：3月 / 6月 / 11月」「文档类型：原卷 QP / 评分标准 MS」）。
  - **分段切换器（Segmented Control / Mode Tabs）**：2–4 个互斥视图切换（如「试卷矩阵 / 按单季查找」「章节排名 / 考点前十」）。**不画底部横线、不套外层实底大槽框**。
- **结构解剖**：
```text
多选胶囊：  ( 3月 )   [ 6月 ]   [ 11月 ]     ← 未选轻磨砂，选中无框雾蓝
分段切换：  [ 试卷矩阵 ]   按单季查找         ← 未选全透明，选中无框雾蓝
```
- **尺寸规格**：高度 `34px–36px` · `padding: 6px 16px` · 圆角 `999px` · 字号 `13.5px` · 组内间距 `8px–9px`（分段切换 `4px`）。
- **全状态视觉矩阵（Light & Dark）**：

| 状态 | Light 视觉规范 | Dark 视觉规范 |
|---|---|---|
| **Unselected（多选胶囊）** | bg `rgb(255 255 255 / 0.56)` · border `1px solid rgb(255 255 255 / 0.78)` · fg `--muted` | bg `rgb(255 255 255 / 0.06)` · border `1px solid rgb(255 255 255 / 0.11)` · fg `--muted` |
| **Unselected（分段 Tab）** | bg `transparent` · border `1px solid transparent` · fg `--muted` | bg `transparent` · border `1px solid transparent` · fg `--muted` |
| **Hover（未选）** | bg `rgb(255 255 255 / 0.88)` · fg `--text` · `translateY(-1px)` | bg `rgb(255 255 255 / 0.12)` · fg `#ffffff` · `translateY(-1px)` |
| **Selected（核心态）** | **bg `rgb(37 99 235 / 0.13)` · border `transparent` · fg `#1e3a8a` · `font-weight: 600`** | **bg `rgb(96 132 255 / 0.22)` · border `transparent` · fg `#e8eeff` · `font-weight: 600`** |
| **Selected + Hover** | bg `rgb(37 99 235 / 0.19)` · fg `#1e3a8a` | bg `rgb(96 132 255 / 0.30)` · fg `#ffffff` |
| **Disabled** | `opacity: 0.4; cursor: not-allowed;` | 同左 |

- **无障碍契约**：
  - 多选胶囊使用 `<button aria-pressed="true|false">` 或视觉隐藏 `<input type="checkbox">`；
  - 分段切换使用 `role="tablist"` + `<button role="tab" aria-selected="true|false">`，支持左右方向键切换。
- **Do / Don't**：
  - **Do**：选中态用**无边框柔和雾蓝**，同一屏选 4 个依然像薄雾一样耐看。
  - **Don't**：严禁选中态涂成刺眼的实心亮蓝 `#2563eb` 或亮青渐变。

---

### 7.10 拨动开关（Toggle Switch）

- **标准类名**：`.switch-input`（配 `role="switch"` + `<label>` 扩大点击区）。
- **规格**：轨道 `36×20px` 圆角 `999px`；圆滑块 `14×14px`（边距 `2px`，RTL 下自动镜像平移）。
- **状态矩阵（消费 §2.2 Token）**：Off（`--switch-track-off` / `1px solid var(--control-border)` / 滑块 `--switch-knob`）→ On（`--control-active` / 悬停 `--control-active-hover` / `border-color: transparent` / 滑块平移 `16px`）→ Focus-Visible / Disabled 继承 §4.4。
- **生产 CSS（含 RTL 支持）**：
```css
.switch-input {
  appearance: none;
  position: relative;
  inline-size: 36px;
  block-size: 20px;
  border-radius: var(--r-pill);
  border: 1px solid var(--control-border);
  background: var(--switch-track-off);
  cursor: pointer;
  transition: background-color 160ms ease, border-color 160ms ease;
}
.switch-input::before {
  content: '';
  position: absolute;
  inset-block-start: 2px;
  inset-inline-start: 2px;
  inline-size: 14px;
  block-size: 14px;
  border-radius: 50%;
  background: var(--switch-knob);
  box-shadow: 0 1px 3px rgb(15 23 42 / 0.24);
  transition: transform 160ms cubic-bezier(0.2, 0, 0, 1);
}
.switch-input:checked {
  background: var(--control-active);
  border-color: transparent;
}
.switch-input:checked:hover:not(:disabled) { background: var(--control-active-hover); }
.switch-input:checked::before { transform: translateX(16px); }
:dir(rtl) .switch-input:checked::before { transform: translateX(-16px); }
```

---

### 7.11 自定义复选框与单选框（Custom Checkbox & Radio）

- **定位与边界**：用于列表行批量选择、合卷筛选、细粒度多选（Checkbox）或互斥选项组（Radio）。**全站严禁裸露浏览器原生蓝/灰默认控件**。
- **结构解剖**：
```text
Checkbox:  ╭──╮                     Radio:  ╭──╮
           │✓ │  ① 选项标签                 │● │  ① 选项标签
           ╰──╯                             ╰──╯
           18×18px · radius 6px             18×18px · radius 50%
```
- **全状态视觉矩阵（Light & Dark）**：

| 状态 | Light 视觉规范 | Dark 视觉规范 |
|---|---|---|
| **Unchecked** | bg `--check-bg` · border `1.5px solid var(--check-border)` | 同左（消费 §2.2 深色 Token） |
| **Hover** | border `--accent-focus` · bg `rgb(255 255 255 / 0.96)` | border `rgb(118 144 255 / 0.65)` · bg `rgb(255 255 255 / 0.14)` |
| **Checked** | bg `#3b63b8` · border `transparent` · 居中 `11px` 白色 SVG 勾（Radio 为 `6×6px` 白圆点） | bg `#4d6bfe` · border `transparent` · 同左 |
| **Indeterminate（半选）** | bg `#3b63b8` · 居中 `10×2px` 白色横杠（用于全选父级） | bg `#4d6bfe` · 同左 |
| **Focus-Visible** | `box-shadow: 0 0 0 3px var(--focus-ring)` | 同左 |
| **Disabled** | `opacity: 0.38; cursor: not-allowed;` | 同左 |

- **行为与 ARIA 契约**：整行文字必须用 `<label>` 包裹扩大点击热区；列表批量多选支持 `Shift + Click` 区间连选；半选态通过 JS `el.indeterminate = true` 与 `aria-checked="mixed"` 同步。

---

### 7.12 状态胶囊与编号徽章（Status Badges & Code Tags）

- **定位与边界**：严格执行**铁律 5（单色调克制）**，绝对禁止 Bootstrap 风格的亮绿/亮橙/大红彩色标签。
- **三类标准变体**：

| 变体 | 典型内容 | 尺寸与圆角 | Light 视觉 | Dark 视觉 | 视觉装饰 |
|---|---|---|---|---|---|
| **常规状态胶囊** | `已保存`、`已导入`、`最新版本` | `padding: 2px 9px` · `r: 999px` · `11.5px / 540` | bg `rgb(30 64 175 / 0.065)` · fg `#5b687c` | bg `rgb(255 255 255 / 0.08)` · fg `rgb(226 234 248 / 0.64)` | 无边框、无绿色 |
| **异常/缺失胶囊** | `本地文件已缺失`、`未同步` | 同上 | bg `rgb(15 23 42 / 0.07)` · fg `#5c4b4e` | bg `rgb(255 255 255 / 0.09)` · fg `#d6b6b8` | 左侧 `5×5px` 暗暖灰圆点（`#8c6568` / `#c99a9e`） |
| **编号徽章** | `01`、`ID-042`、`v2.4` | `min-w: 2.2rem`（2 字符）/ `3.1rem`（4 字符）· `h: 24px` · `r: 10px` · `12px / 600` | bg `--code-badge-bg` · fg `--selection-fg` | 同左（消费 §2.2 深色 Token） | `tabular-nums` 等宽数字对齐 |

- **Do / Don't**：
  - **Do**：单行放于主标题右侧 `8px` 处，让状态随标题一眼扫清。
  - **Don't**：严禁给「已保存」用 `#16a34a` 亮绿，严禁给「已缺失」用 `#dc2626` 大红。

---

### 7.13 无框列表行（Open-Air List Row）

- **定位与边界**：下载管理、题库浏览、收藏科目、历史记录等一切一维数据列表的唯一行模板。**零外框、零行间横线**。
- **结构解剖**：
```text
┌─ -16px 水平出血悬停区（静止完全透明）──────────────────────────────────────┐
│  [① 18px复选框/徽章]   ② 主标题 15px · 600   [③ 状态标]       [④ 幽灵动作] │
│                        ⑤ 静音单行副信息 12px（自动省略号）                  │
└────────────────────────────────────────────────────────────────────────────┘
```
- **尺寸与视觉矩阵**：
  - 容器：`padding: 14px 16px; margin-inline: -16px; border: 0; border-radius: 16px;`；行间 `gap: 2px`（靠上下 `14px` 内边距形成 `28px` 内容呼吸距）。
  - **Default**：`background: transparent`。
  - **Hover**：`background: var(--surface-hover-row)`（Light `rgb(255 255 255 / 0.56)` / Dark `rgb(255 255 255 / 0.05)`）。
  - **Selected（勾选或当前高亮行）**：`background: var(--selection-bg)`（无边框柔和雾蓝）；行内状态胶囊在选中行中自动提亮为 `background: rgb(255 255 255 / 0.65)`（Dark `rgb(255 255 255 / 0.12)`）避免与雾蓝底融合。
  - **上下文批量工具带（当列表勾选 `≥ 1` 项时）**：平时完全不占位置；勾选后在列表顶部浮现一条无外框轻量操作带（左侧半选/全选复选框 + `已选 N 项` 静音计数，右侧最多 1 个主动作 + 1 个克制危险幽灵动作 + `取消选择`），绝不另起白色大卡片。
  - **边界处理**：右侧幽灵动作区 `flex-shrink: 0`；中间文字区 `min-width: 0; flex: 1`，长路径/长文件名强制单行 `text-overflow: ellipsis` + `title` 全文提示。

---

### 7.14 聚光内容块（Spotlight Tile）

- **定位与边界**：二维内容卡片网格（如考纲章节分布、项目卡片、模板库）。执行**铁律 3**：静止态全部无框透明直出，**整屏只有当前选中的唯一 1 项拥有 L4 磨砂聚光玻璃**。
- **结构解剖**：
```text
╭──────────────────────────────╮
│  ① 01              ② 18.40%  │  ← 12px 编号 + 右对齐等宽百分比
│  ③ Kinematics                │  ← 16px · 640 · --text（最多2行截断）
│  ④ 运动学与动力学              │  ← 13px · --muted（单行）
│  ⑤ ━━━━━━━━━━━━━━─────────   │  ← 3px 细进度条（无外框）
╰──────────────────────────────╯
```
- **容器规格与 ARIA**：`padding: 16px 18px; border-radius: var(--r-lens); min-block-size: 112px;`，使用 `<button aria-pressed="true|false">` 或 `<a aria-current="true">`。
- **状态矩阵（消费 §2.2 Token）**：Default（透明无框无影）→ Hover（`--surface-hover-row` + `translateY(-1px)`）→ **Active / Selected（唯一焦点）**（`--surface-glass-lens` + `blur(22px)` + `1px solid var(--spotlight-border)` + `--shadow-lens`）→ Focus-Visible 继承 §4.4。

---

### 7.15 无按钮数据矩阵（Buttonless Data Matrix）

- **定位与边界**：二维交叉表（如 `年份×考季 × 卷别` 矩阵、权限矩阵、排班表）。彻底告别成排椭圆按钮与纵横黑网格线，用**排印节奏 + 单格聚光**呈现。
- **结构解剖**：
```text
考季          Paper 1     Paper 2     Paper 3     Paper 4     GT/ER     ← ① 透明列头（悬停/批选亮起）
2026 Nov         —           —           —           —          —       ← ② 空值极静音 — (opacity 0.24)
2026 Jun       QP MS       QP MS     [ QP MS ]     QP MS        GT      ← ③ 选中格亮起雾蓝，其余裸字
2026 Mar       QP MS       QP MS       QP MS       QP MS      GT ER
```
- **核心尺寸与六态规范**：
  - 表格：`border-collapse: separate; border-spacing: 4px 2px; width: 100%;`，外容器零边框。
  - **行头（`th[scope='row']`）**：左对齐，`13.5px / 600`，`--muted`，`tabular-nums`，`padding-inline-end: 16px`，禁止换行。
  - **列头按钮（`.matrix-col-head`）**：高度 `34px` · 圆角 `10px` · 默认透明无框 `--muted`；悬停 `--subtle`；批量选中态 `--selection-bg / --selection-fg`。
  - **数据格按钮（`.matrix-cell`）**：`min-height: 36px; border-radius: 10px; border: 0;`
    - **Default**：bg `transparent` · fg `--text` · `opacity: 0.84` · `12.5px / 560`；
    - **Empty**：不可点纯文本 `—`，`opacity: 0.24`；
    - **Hover**：bg `rgb(255 255 255 / 0.68)`（Dark `rgb(255 255 255 / 0.08)`）· `opacity: 1`；
    - **Selected**：bg `--selection-bg` · fg `--selection-fg` · `font-weight: 650` · `opacity: 1`。
  - **窄屏处理**：外层容器允许 `overflow-x: auto`，行头设 `position: sticky; inset-inline-start: 0;`；仅当横向发生滚动时（用滚动哨兵类 `.is-scrolled-x`）为行头启用轻磨砂底 `var(--nav-bg)` + 右缘柔和过渡，避免滚动文字重叠。

---

### 7.16 进度条、骨架屏与加载态（Progress, Skeleton & Spinner）

- **定位与边界**：异步加载、批量下载进度、数据扫描状态。**保持极致克制，绝不出现旋转大风车遮罩整屏或高饱和条纹动画**。
- **三类标准组件**：
  1. **细进度条（Progress Bar）**：
     - 常规态高度 `3px`（下载任务条 `4px`），圆角 `999px`；
     - 轨道：Light `rgb(37 99 235 / 0.12)` / Dark `rgb(255 255 255 / 0.10)`；
     - 填充：`--accent`（`#2563eb` / `#7a96ff`），`transition: width 220ms cubic-bezier(0.2, 0, 0, 1)`；
     - 必须声明 `role="progressbar" aria-valuenow aria-valuemin="0" aria-valuemax="100"`。
  2. **冷灰流光骨架屏（Skeleton）**：
     - 用于列表或详情页首次加载超过 `200ms` 时占位，高度与圆角精确镜像真实排版行（文本行 `14px · r: 7px`，标题 `26px · r: 10px`）；
     - 色彩：Light `rgb(30 64 175 / 0.055)` ↔ `rgb(30 64 175 / 0.10)`；Dark `rgb(255 255 255 / 0.05)` ↔ `rgb(255 255 255 / 0.10)`；
     - `prefers-reduced-motion: reduce` 时停止流光动画，保持静态占位。
  3. **轻量化旋转器（Spinner）**：
     - 尺寸：`14px`（按钮内联）/ `20px`（局部区块加载），描边宽 `1.75px`，轨道 `color-mix(in srgb, currentColor 18%, transparent)`（或 SVG `stroke-opacity="0.18"`），弧段 `currentColor`；标注 `role="status" aria-label="加载中"`；
     - 严禁单独放一个无上下文的巨大全屏转圈。

---

### 7.17 弹出菜单与右键菜单（Popover & Context Menu）

- **定位与边界**：用于行尾「更多 `···`」溢出动作、富交互筛选弹出层或桌面右键菜单。**区别于侧栏左下角主题开关（后者禁止用弹出菜单，必须一键直切）**。
- **结构解剖**：
```text
╭──────────────────────────╮  ← L5 磨砂面板：r 16px · p 6px · min-w 168px
│  [图标]  菜单项 A    ⌘D   │  ← h 34px · r 10px · 13.5px · --text
│  [图标]  菜单项 B         │
│                           │  ← 组间用 8px 留白区分，不用硬横线
│  [图标]  移除记录         │  ← 危险项默认 --muted，悬停灰玫瑰暗红
╰──────────────────────────╯
```
- **规格与视觉**：
  - 容器：`z-index: var(--z-dropdown)` · bg `--surface-strong` · `backdrop-filter: blur(24px)` · border `1px solid var(--edge-glass)` · `border-radius: 16px` · `padding: 6px` · shadow `--shadow-modal`。
  - 菜单项：`height: 34px; padding: 0 10px; border-radius: 10px; gap: 8px;`
    - **Hover / Keyboard Active**：bg `--selection-bg` · fg `--selection-fg`（危险项悬停为 `--surface-hover-ghost` + `--destructive-hover-fg`）；
    - **已勾选态**：左侧 `14px` 勾选图标，文字字重 `600`；
    - **快捷键提示**：右对齐 `11.5px · --muted-quiet`。
- **键盘与 ARIA 契约**：`role="menu"` + `role="menuitem"`；支持 `↑/↓` 循环、`Home/End`、`Enter/Space` 确认、`Esc` 与点击外部关闭并恢复触发按钮焦点；自动碰撞检测防止溢出窗口底/右边。

---

### 7.18 折叠展开与微提示（Disclosure & Tooltip）

- **折叠展开（Disclosure `<details>`）**：
  - **用途**：收纳低频高级选项（如「手动输入路径」「SHA-256 校验码」），保持主界面极简。
  - **结构**：隐藏原生三角（`summary::-webkit-details-marker { display: none; }`），前置 `11px` 静音箭头 `▸`，展开 `[open]` 时 `rotate(90deg)`（`150ms ease`）；`summary` 字号 `13.5px · --muted`，悬停升至 `--text`（网站 FAQ 问题升格为 `15.5px · 600 · --text`，见 §8.5）。
- **微提示（Tooltip & `ⓘ` 规则气泡）**：
  - **Hover / Focus Tooltip**：仅用于纯图标按钮的 2–4 字功能名或快捷键提示；延迟 `350ms` 显示、`80ms` 隐藏；`z-index: var(--z-tooltip)`；最大宽 `220px`，`padding: 6px 10px`，圆角 `10px`，`12px` 字号，**统一采用 L5 磨砂玻璃**（`--surface-strong` + `blur(18px)` + `1px solid var(--edge-glass)`）；声明 `role="tooltip"`、由触发元素通过 `aria-describedby` 关联，并支持按 `Esc` 立即关闭。
  - **按需规则气泡（`ⓘ`）**：仅当存在无法通过直觉推断的系统规则时放置；点击展开、最大宽 `260px`，平时不占任何页面文字空间。

---

### 7.19 弹窗与抽屉（Modal & Drawer）

- **定位与边界**：
  - **居中确认弹窗（Modal）**：需要用户明确决策的节点（如「最终下载前确认保存位置」「不可逆清空确认」）。宽度三档：`sm: 420px`、`md: 560px`、`lg: min(92vw, 1080px)`；最大高度 `max-block-size: min(88dvh, 760px)`，头部与底部固定、仅中间内容区 `overflow-y: auto` 防小窗溢出。
  - **侧滑抽屉（Drawer）**：在不离开当前上下文时查看详情或编辑属性。统一贴右边缘停靠，宽度 `min(92vw, 520px)`，**左侧上下圆角 `border-radius: 22px 0 0 22px`**。
- **结构解剖（无内部分割线版）**：
```text
╭────────────────────────────────────────────────╮  ← r: 22px · p: 28px · L5 玻璃
│  ① 弹窗标题（19px · 600）               [② ×]  │  ← 36×36 圆形图标按钮
│                                                │  ← 18px 留白（无横线）
│  ③ 内容区（正文 / 表单 / 预览画布，可独立滚动） │
│                                                │  ← 26px 留白（无横线）
│                         [④ 取消]   (⑤ 主行动)  │  ← 右对齐：次按钮 + 唯一主按钮
╰────────────────────────────────────────────────╯
```
- **视觉、防嵌套模糊与焦点契约**：
  - **推荐原生 `<dialog>` + `::backdrop`**，或将遮罩层与弹窗面板作为 **`<body>` 下的兄弟节点**（严禁把带 `blur(24px)` 的面板嵌套在带 `blur(8px)` 的遮罩内部，否则 Chromium/WebKit 的 Backdrop Root 会截断面板模糊采样）；
  - 遮罩：`z-index: var(--z-modal)` · `background: var(--scrim)` · `backdrop-filter: blur(8px)`；
  - 面板：`background: var(--surface-strong)` · `backdrop-filter: blur(24px)` · `border: 1px solid var(--edge-glass)` · `border-radius: var(--r-modal)` · `box-shadow: var(--shadow-modal)`；
  - 严格焦点陷阱：打开时背景置为 `inert`、`Esc` 与点击遮罩（非破坏性弹窗）关闭、关闭后恢复触发焦点；声明 `role="dialog" aria-modal="true" aria-labelledby`。

---

### 7.20 轻提示、空状态与阻断错误（Toast, Empty State & Alert）

- **1. 轻提示（Toast Notification）**：
  - **定位与位置**：非阻断即时反馈。桌面软件默认固定**右下角**（`inset-block-end: 24px; inset-inline-end: 24px;`），网站默认固定**底部居中**（`inset-block-end: 24px`）；`z-index: var(--z-toast)`，同屏最多堆叠 **3 条**，`3000ms` 自动消失（带撤销动作 `5000ms`，悬停暂停倒计时）。
  - **单色调视觉与 ARIA**：L5 磨砂胶囊（`border-radius: 999px; padding: 10px 18px; font-size: 13.5px;`），常规态 `role="status" aria-live="polite"`，错误态 `role="alert" aria-live="assertive"` 并仅前置 `6×6px` 暗红圆点。
- **2. 空状态（Empty State）**：垂直居中留白 + 1 句客观陈述（`15px · --muted`）+ 最多 1 个直接行动按钮；严禁虚线盒、白底卡片或教学段落。
- **3. 阻断错误提示（Error Alert）**：仅用于真正阻断流程的系统/网络/校验错误；`role="alert"`；`display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 12px 16px; border-radius: 14px; background: var(--error-bg); border: 1px solid var(--error-border); color: var(--error-fg); font-size: 13.5px;`，行尾配 `重试` 或 `×` 关闭幽灵按钮。

---

## 8. 跨介质规范 A：网站、悬停展开顶栏与下载页（8.1–8.6）

> 网站端保留与软件同源的天光画布、无卡片、无线条与单色调克制，避免退化为九宫格 Bento 卡片、紫粉渐变大字与厚重黑底页脚。

### 8.1 顶部导航栏与全宽磨砂悬停展开菜单（Apple / OpenAI Hover Mega-Navbar）

> 适用于多产品或信息层级丰富的官网（单页微站保持单行直达链接即可）。顶栏与展开幕帘必须位于**同一个 `<header class="site-nav">` 容器内**，避免两个相邻 `backdrop-filter` 元素之间出现可见接缝。

#### 8.1.1 闭合态规格（Closed Bar）
- **高度与层级**：`56px`（桌面与移动统一，移动端禁止折行），`z-index: var(--z-chrome)`，内容最大宽 `var(--measure-workspace)`（`72rem`，与展开幕帘左缘严格对齐），水平边距 `clamp(20px, 4vw, 48px)`。
- **材质**：首屏顶位完全透明无底线；滚动 `> 24px` 或展开菜单时过渡为 `var(--nav-mega-bg)` + `backdrop-filter: blur(32px) saturate(160%)`，不加 `1px` 底边线。
- **信息配额与单主按钮秩序**：
  - 左：`Brand Icon (26px) + Wordmark (18px)`（对应 §3.2 网站 Brand 档）；
  - 中：`4–6` 个无框顶栏触发项（`13.5px · 500 · --muted`，悬停/展开态 `--text`，不放多余向下小箭头）；
  - 右：`1` 个单图标一键深浅切换（静止 `opacity: 0.60`）+ `1` 个 **`sm` 磨砂次按钮**（永久保持次按钮形态，避免在 Hero 或定价区与区段主按钮冲突）。

#### 8.1.2 全宽磨砂幕帘展开态（Expanded Mega-Curtain）
```text
┌────────────────────────────────────────────────────────────────────────────┐
│  [Icon] Brand       产品(展开)   下载     文档     关于         ☾  [下载]   │ ← 单容器无缝一体
│                                                                            │
│     探索产品                   资源与支持                 最新动态          │ ← 11.5px --muted-quiet
│     产品 A  核心能力           安装与迁移                 ╭──────────────╮ │
│     产品 B  辅助工作台         设计语言规范               │ v1.0.0       │ │ ← 最多 1 块
│     产品 C  素材管理           更新日志                   │ 通用版本发布  │ │   L4 轻聚光
│                                                          ╰──────────────╯ │
└────────────────────────────────────────────────────────────────────────────┘
▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓ 页面正文遮罩：var(--mega-veil) + blur(10px) ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓
```
- **三列开放式排版（零卡片、零竖线）**：
  - 容器与顶栏同宽居中：`max-inline-size: var(--measure-workspace); padding: 24px clamp(20px, 4vw, 48px) 44px; display: grid; grid-template-columns: 1.35fr 1fr 1.05fr; gap: 48px;`；
  - **第一列（主行动大字列）**：上方 `11.5px · --muted-quiet` 列头，下方 `20px–22px · 600 · -0.025em · --text` 大字链接（`gap: 10px`），可选紧跟 `13px · --muted` 简短说明；悬停切 `--selection-fg` + `translateX(2px)`；
  - **第二列（细分链接列）**：`14px · 500 · --text` 简洁链接（`gap: 10px`）；
  - **第三列（可选单一聚光入口）**：仅放 1 块 `L4` 轻磨砂推荐（如最新版本），严禁堆砌广告图。
- **跨设备交互、防误触与键盘契约**：
  - **悬停仅限精确指针**：仅在 `@media (hover: hover) and (pointer: fine)` 且视口 `> 840px` 时启用鼠标悬停展开；触控平板与混合本统一点击切换（`click` toggle），`≤ 840px` 收拢为右侧 L5 磨砂抽屉（内含 `<details>` 纵向手风琴、`44px` 行高与背景 `inert` 锁定）；
  - **防斜向误触与延迟关闭**：鼠标移出顶栏/幕帘保留 `120ms` 延迟关闭；幕帘已展开状态下横向划过其他父触发项时，增加 `110ms` 悬停意图确认（或安全三角判定），防止斜向移向第三列途中误切面板；
  - **跨浏览器高度过渡**：通过 JS 测量当前面板 `scrollHeight` 写入 `--curtain-h` 变量驱动 `max-block-size` 过渡（`240ms cubic-bezier(0.16, 1, 0.3, 1)`），在 Safari/Firefox/Chromium 均平滑无跳变；`prefers-reduced-motion: reduce` 时瞬切；
  - **键盘与焦点回收**：触发钮设 `aria-expanded` / `aria-controls`；支持 `Enter / Space / ArrowDown` 展开、`Esc` / 点击遮罩 / 焦点移出 `<header>`（`focusout`）自动收起并归还焦点。

### 8.2 首屏英雄区（Hero Section）
```text
                        [可选：仅 1 个纯版本号胶囊 v1.4.0，禁用营销词]

                              一句话直击本质的主标题
                         （使用 §3.2 Web Hero H1：clamp(38px, 5.4vw, 62px)）

                        最多一行克制副句（17px · --muted · max-w: 36rem）

                          ( 立即下载 · 主按钮 )   [ 查看文档 · 次按钮 ]

                      ╭─────────────────────────────────────────────╮
                      │   产品真实截图 / 交互演示（L5 柔和投影悬浮）  │
                      ╰─────────────────────────────────────────────╯
```
- **垂直留白**：Hero 顶部距导航 `clamp(56px, 10vh, 112px)`，Hero 与下一个区块之间留白 **`clamp(88px, 12vh, 144px)`**（彻底靠宏大留白切分章节，不用 `<hr>`）。
- **防变味红线**：
  - 严禁彩虹渐变大字（`linear-gradient(90deg, #3b82f6, #a855f7, #ec4899)`）；
  - 严禁背景叠加紫色/青色光斑、网格点阵（dot grid）或霓虹光晕；
  - 严禁在主标题上方放「🚀 全新一代 AI 驱动的…」营销眉标。

### 8.3 特性展示与编辑流（Editorial Feature Grid — 严禁 Bento 卡片）
- **绝对禁止**：为每个卖点套一个白底带边框的 Bento 方盒（Card Grid），或在每个卖点上方放一个彩色圆底大图标。
- **标准做法（开放式瑞士流）**：
  - **三列无框特性带**：`grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 48px;`；每列直接透明落在天光画布上：`20px` 静音单色线框图标（`--accent` 或 `--text`）→ `14px` 留白 → `17px / 650` 精炼短标题 → `8px` 留白 → 最多 2 行 `14.5px · --muted` 客观陈述。
  - **图文交替叙事带**：`1fr 1.25fr`，栏间留白 `clamp(36px, 5vw, 72px)`；文字侧裸排在画布上，视觉侧展示真实软件截图或交互演示（圆角 `20px` + `border: 1px solid var(--edge-glass)` + `--shadow-modal` 柔和投影，深色下内嵌预览底色使用 `--surface-strong` 与天光画布拉开层次，不套多余浏览器假红黄绿顶框）。

### 8.4 定价与方案对比（Spotlight Pricing — 无卡片三档）
- **标准做法**：3 列并排（`gap: 28px`），**三列统一使用 `padding: 32px` 保持所有价格数字与按钮基线完全水平对齐**；普通档位背景与边框保持完全透明，**仅有唯一推荐档位**启用 `L4` 聚光磨砂玻璃（`--surface-glass-lens` + `blur(22px)` + `border: 1px solid var(--spotlight-border)` + `--shadow-lens`，圆角 `22px`）并持有全区唯一主按钮（其余档位均为次按钮）。
- **允许与禁止**：允许在推荐档位标题同行右侧放一个克制单色调 `推荐` 胶囊（沿用 7.12：`--selection-bg / --selection-fg`，无边框、无 Emoji）；**严禁**套 `2px solid #2563eb` 蓝边框、严禁贴「🔥 最受欢迎」亮色贴纸、严禁特性列表用绿色对勾 `✅`（改用 `14px` 静音 `--muted` 线框勾）。

### 8.5 更新日志、FAQ 与页脚（Changelog, FAQ & Open Footer）
- **FAQ**：沿用 **7.18 折叠展开**，但问题标题升格为 **`15.5px · 600 · --text`**（区别于设置页低频折叠的 `13.5px · --muted`），展开答案缩进与问题文字左对齐（`padding-inline-start: 22px`，`14.5px · 1.7 · --muted`）；条目间用 `gap: 6px` + 悬停 `--surface-hover-row`（圆角 `16px`）区分，**禁止画 `1px` 横线**。
- **Footer**：**绝不放厚重深黑/灰底横条，不画顶部分割线**。与正文末段保持 `112px` 呼吸距后，直接透明浮于天光底部：左侧品牌与极简版权，右侧 `2–3` 列静音链接（列头 `12.5px · 600 · --muted`，链接 `13.5px · --muted`），右下角可放单图标一键深浅切换。

### 8.6 独立下载页原型（Dedicated Download Page · 反三栏 OS 卡片）

> 下载页采用**原型 A 焦点舞台 + 原型 B 瑞士双列更新日志**组合：不堆砌 macOS / Windows / Linux 三个并排白卡片，而是自动匹配访问者当前系统并给出唯一主行动按钮，其余平台收拢在下方静音幽灵胶囊行。

```text
                                 ╭─────────╮
                                 │  84×84  │  ← 应用图标 + 柔和蓝光阴影（无外框卡片）
                                 ╰─────────╯

                                  下载应用
                          v1.0.0 · macOS 13+ · Windows 10+

                      ╭──────────────────────────────╮
                      │ [down] 下载 macOS 通用版 (.dmg) │  ← 全屏唯一主按钮
                      ╰──────────────────────────────╯
                          11.5 MB · Apple Silicon & Intel 通用

             [ Windows (.exe) ]   [ Windows (.msi) ]   [ 全部历史版本 ]   ← min-h 40px 幽灵胶囊行

                                    ···（72px 呼吸留白，无横线）···

      v1.0.0                · 更新条目一
      2026-12-05            · 更新条目二
                            ▸ SHA-256 校验码（默认折叠，展开为等宽可复制区块）
```

- **四态系统识别与兜底矩阵（含 SSR、iPadOS 与移动端）**：

| 访问端检测结果 | 主按钮显示 | 下方幽灵行 / 补充行为 |
|---|---|---|
| **macOS 桌面**（排除 iPadOS `maxTouchPoints > 1`） | `下载 macOS 通用版 (.dmg)` | Windows (`.exe` / `.msi`)、Linux、全部版本 |
| **Windows 桌面** | `下载 Windows 安装包 (.exe)` | Windows (`.msi`)、macOS (`.dmg`)、全部版本 |
| **Linux 桌面** | `下载 Linux (.AppImage)`（若无 Linux 包则降级为「查看全部安装包」） | `.deb` / `.rpm` / CLI 命令折叠块 |
| **手机 / iPad / 未知 / SSR 首帧** | 手机端：`复制下载链接`（点击触发 Toast）或 `查看桌面安装包`；SSR 首帧默认中性 `选择平台下载` 无闪烁 | 清晰平铺各桌面端磨砂/幽灵下载胶囊（`min-height: 44px`） |

- **交互与布局细节**：
  - 点击主按钮后立即展示单行静音反馈（`正在下载… 如未自动开始，点击直接链接`）；
  - 下方其余平台采用 `flex-wrap: wrap; gap: 8px;` 幽灵胶囊（**不用 `·` 分隔符**，桌面 `min-height: 36px`、触控 `44px`）；
  - 更新日志复用原型 B（`11.5rem minmax(0, 1fr)`，`≤ 720px` 折单列）；`SHA-256` 默认折叠在 `<details>` 内，内部代码区加 `.break-token` 与幽灵 `复制` 按钮。

---

## 9. 跨介质规范 B：文档、长文、幻灯片与印刷 PDF（9.1–9.4）

### 9.1 长文档双栏骨架与阅读版心
```text
  [左侧吸顶无框目录 13rem]       [最佳阅读宽度 44rem / ~66ch]
                                 
  目录                           文档主标题（§3.2 Page / Doc H1）
    背景与目标                   2026-12 · v2.4 · 约 8 分钟阅读（静音元信息）
  ● 核心架构  ← 雾蓝选中胶囊
    数据模型                     二级标题（§3.2 Doc Section H2，上距 48px，无横线）
    部署清单                     正文段落 15.5px / 行高 1.75，字色 var(--text)……
```
- **外壳类 `.doc-shell` 与主题开关归位**：
  - `.doc-shell { max-inline-size: calc(13rem + 48px + var(--measure-doc)); margin-inline: auto; display: grid; grid-template-columns: 13rem minmax(0, var(--measure-doc)); column-gap: 48px; }`（打印时在 §9.4 强制重置为 `display: block` 防止正文被挤进 `13rem` 列）；
  - 独立文档无应用侧栏时，将 `32×32` 单图标主题切换固定在封面主标题最右侧同行（`opacity: 0.60`，悬停 `1`），打印自动隐藏。
- **阅读参数**：最佳行宽 `var(--measure-doc)`（`44rem`）；正文 `15.5px` / 行高 `1.75` / 段距 `1.15em`；列表 `padding-inline-start: 1.35em; li + li { margin-top: 8px; }`；图注 `<figcaption>` 置于图下 `10px`，`12px · --muted-quiet`；中文断行用 `line-break: strict; text-wrap: pretty; overflow-wrap: break-word;`（仅长哈希/URL 使用 `.break-token { overflow-wrap: anywhere; }` 防止撑塌表格最小宽度）；`h2` 上距 `48px`、`h3` 上距 `32px`、`h4` 上距 `24px`，**不加全宽下划线**。
- **侧栏目录（`.toc-rail`）**：`position: sticky; top: 36px; z-index: var(--z-sticky);`；H2 项 `padding: 6px 10px`，H3 子项 `padding-inline-start: 20px`；通过 `IntersectionObserver` 标亮当前章节（`--selection-bg / --selection-fg` 圆角 `8px`）；`≤ 980px` 折叠为正文顶部 `<details class="toc-mobile">`。

### 9.2 文档内嵌元件：引用块、Callout、数据表与代码块

| 文档元件 | 禁止写法 | 1Product 规范实现 |
|---|---|---|
| **Callout** | 鲜绿/明黄/大红厚底 + 粗彩左竖条 + Emoji | 圆角 `14px` 轻雾块，`padding: 16px 20px;`；`说明` 用 `--doc-callout-bg` + `--selection-fg` 标签；`注意` 用 `--doc-callout-warn-bg` + `--status-warn-fg` + `5px` `--status-warn-dot` 圆点；正文 `14.5px · 1.65`。 |
| **引用块** | 粗黑竖条 + 灰底斜体大框 | 左侧 `2px` 细标（`var(--doc-quote-bar)`）+ `padding-inline-start: 18px`，无底色无斜体，`15px · --muted`。 |
| **数据表** | 四周黑线框 + 纵横网格 + 斑马纹 | 外包 `.doc-table-wrap`（`overflow-x: auto`），`border-collapse: separate; border-spacing: 0;` 零网格线；表头遵循 §3.2（`12.5px / 600 / --muted`）；悬停行首尾 `td` 圆角 `12px`；数字列右对齐 + `tabular-nums`。 |
| **行内代码** | 粉红字 + 灰红边框 | `margin-inline: 2px; padding: 2px 7px; border-radius: 6px; background: var(--subtle); color: var(--selection-fg); font: 500 0.87em/1 var(--font-mono);` |
| **代码块** | 彩虹糖果高亮终端框 | 底色 `var(--doc-code-bg)`，圆角 `16px`，`padding: 18px 20px`，`13.5px / 1.65` `var(--font-mono)`；右上角幽灵 `复制` 按钮在 `:hover`、`:focus-within` 以及触屏 `@media (hover: none)` 下均可见；语法色消费 §2.2 `--syn-*` Token。 |

```css
/* 无框呼吸表标准悬停圆角 CSS */
.doc-table-wrap { overflow-x: auto; margin-inline: -12px; padding-inline: 12px; }
.doc-table { width: 100%; border-collapse: separate; border-spacing: 0; }
.doc-table th { padding: 10px 12px; font-size: 12.5px; font-weight: 600; letter-spacing: 0.02em; color: var(--muted); text-align: left; white-space: nowrap; }
.doc-table td { padding: 12px; font-size: 14px; transition: background-color 120ms ease; }
.doc-table .num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
.doc-table tbody tr:hover td { background: var(--surface-hover-row); }
.doc-table tbody tr:hover td:first-child { border-radius: 12px 0 0 12px; }
.doc-table tbody tr:hover td:last-child { border-radius: 0 12px 12px 0; }
```

#### 9.2.1 单色调语法高亮色板
全部 6 项语法色定义于 §2.2 `:root`（`--syn-text`、`--syn-kw` 配合 `font-weight: 600`、`--syn-fn`、`--syn-str`、`--syn-num` 配合 `tabular-nums`、`--syn-comment`），浅深双主题均通过 WCAG AA `≥ 4.5:1` 核验。

### 9.3 演示幻灯片（Slides / Deck · 16:9）
- **画布比例**：`16:9`（`1920×1080` 基准），沿用 Cool Sky 天光画布（浅色适合亮场投影，深色适合暗场演讲）。
- **字号下限**：封面主标题 `64–80px`、页 H1 `42–52px`、KPI 大字 `64–88px`、正文 `22–26px`、图注/页码 `15–16px`（不低于 `15px`）。
- **页面纪律**：安全边距上下 `72px`、左右 `96px`；不放页眉装饰线、不每页重复贴 Logo，仅右下角留静音页码（`--muted-quiet`）；每页最多 1 个视觉焦点。

### 9.4 瑞士出版级 PDF 与印刷系统（A4 Print & Typst）

> 为避免把网页直接打印成 PDF 时残留满屏灰底行内胶囊、深色串色、毛玻璃栅格化糊字与孤儿分页，纸面介质按渲染引擎分为两级实施：**浏览器打印（`@media print` / Chromium 131+ `--print-to-pdf`）** 与 **专业排版引擎（Paged.js / WeasyPrint / [Typst](https://typst.app)）**。

#### 9.4.1 统一纸面几何与 6 项排印规则
1. **统一 A4 非对称网格（所有引擎严格同一套数学）**：A4 `210×297mm`，页边距 `top: 22mm, right: 18mm, bottom: 22mm, left: 18mm` → 可用宽 **`174mm` = `34mm` 左边栏 + `10mm` 通道 + `130mm` 正文主列**。章节号（`01 / 02` · `9.5pt · 700 · #2563eb · tabular-nums`）与短边注（`8pt · #64748b`）外挂于左栏。
2. **首页刊头区（仅第 1 页）**：顶部采用无边框冷瓷刊头带（`#f5f8fd`，约占页高 26%）：左上 1 行中文/中性档案分类号（如 `技术白皮书 · v2.4`）、右上日期、左下 `24pt · 700` 主标题与一句副题，其下承接 4 列 KPI 横带；**第 2 页起回归纯白纸面 `#ffffff`**。
3. **连续页眉（书眉）与页码**：第 1 页（`@page :first`）隐藏页眉页脚；第 2 页起顶左印文档短题名（`7.5pt · #64748b`）、底右印 `2 / 6` 页码（`8pt · #64748b · tabular-nums`），不画粗黑页眉线。
   - *引擎兼容说明*：CSS `@page` 边距框**不支持 `attr()`**；Chromium 131+ 可使用字面量字符串（`content: "文档标题"`），Paged.js / WeasyPrint 可使用 `string-set` + `content: string(doc-title)`，Safari / Firefox 浏览器原生 `Cmd+P` 会自动回退为系统页眉脚。
4. **行内代码去胶囊化**：纸面强制去掉行内代码背景与圆角（`background: transparent; padding: 0; color: #1e3a8a;`），保持段落墨色均匀。
5. **建筑感纸面 Callout**：收敛网页大圆角为 `2pt`，配 `#f7f9fc` 淡底与左侧 `1.5pt solid #2563eb`（注意类 `#8c6568`）细线。
6. **防糊字与安全分页**：打印态强制关闭全部 `backdrop-filter` 与 `box-shadow`（防止浏览器将文字栅格化为模糊位图）；正文 `9.8pt / 1.72`，`p, li { orphans: 3; widows: 3; }`，仅对 `h1–h4` 设 `break-after: avoid`，仅对 `tr, figure, .callout` 设 `break-inside: avoid`（绝不对跨页长 `table` / 长 `pre` 设 `break-inside: avoid` 导致截断），并加 `thead { display: table-header-group; }`。

```css
@media print {
  @page {
    size: A4;
    margin: 22mm 18mm 22mm;
    @top-left { content: "文档标题 · V2.4"; font: 500 7.5pt/1 -apple-system, 'PingFang SC', sans-serif; color: #64748b; }
    @bottom-right { content: counter(page) " / " counter(pages); font: 600 8pt/1 -apple-system, sans-serif; color: #64748b; font-variant-numeric: tabular-nums; }
  }
  @page :first {
    margin-top: 14mm;
    @top-left { content: none; }
    @bottom-right { content: none; }
  }
  /* 强制重置显式深色与系统深色全部变量为纸面高对比浅色 */
  :root, :root[data-theme='dark'], :root:not([data-theme='light']) {
    color-scheme: light !important;
    --canvas: #ffffff !important; --text: #0f172a !important;
    --muted: #475569 !important; --muted-quiet: #64748b !important;
    --subtle: #f4f7fc !important; --selection-bg: #eef3fc !important; --selection-fg: #1e3a8a !important;
    --doc-callout-bg: #f7f9fc !important; --doc-callout-warn-bg: #f8f5f6 !important;
    --doc-quote-bar: #2563eb !important; --doc-code-bg: #f6f8fc !important;
    --syn-text: #0f172a !important; --syn-kw: #1e3a8a !important; --syn-fn: #2563eb !important;
    --syn-str: #3b5578 !important; --syn-num: #2b4c7e !important; --syn-comment: #586578 !important;
    --chart-1: #1e3a8a !important; --chart-2: #2563eb !important; --chart-3: #5280ec !important;
    --chart-4: #7aa2f7 !important; --chart-grid: #e2e8f0 !important; --chart-axis: #475569 !important;
  }
  *, *::before, *::after {
    backdrop-filter: none !important;
    -webkit-backdrop-filter: none !important;
    box-shadow: none !important;
  }
  body::before, .sidebar, .site-nav, .toc-rail, .toc-mobile, .toast-stack, .icon-button, .copy-btn, .no-print {
    display: none !important;
  }
  /* 重置屏幕双栏外壳，防止隐藏目录后正文被挤入 13rem 左列 */
  .doc-shell { display: block !important; max-inline-size: none !important; padding: 0 !important; }
  body {
    background: #ffffff !important; color: #0f172a !important;
    font-size: 9.8pt; line-height: 1.72;
    -webkit-print-color-adjust: exact; print-color-adjust: exact;
  }
  :not(pre) > code { background: transparent !important; padding: 0 !important; margin: 0 1.5pt !important; border-radius: 0 !important; color: #1e3a8a !important; font-size: 0.9em; }
  .callout { border-radius: 0 2pt 2pt 0 !important; border-left: 1.5pt solid #2563eb !important; padding: 9pt 12pt !important; }
  .callout.warn { border-left-color: #8c6568 !important; }
  p, li { orphans: 3; widows: 3; }
  h1, h2, h3, h4 { break-after: avoid; page-break-after: avoid; }
  tr, figure, .callout, .spotlight-tile { break-inside: avoid; page-break-inside: avoid; }
  thead { display: table-header-group; }
  thead th { border-bottom: 0.5pt solid #cbd5e1; }
}
```
> **Typst 原生模板要点**（[Typst](https://typst.app) 标记式 PDF 排版系统，避免跨页 Grid 截断与硬编码补零错误）：在文件顶部用单个 `#set page(...)` 声明，首页隐藏眉脚用 `context if counter(page).get().first() > 1 { ... }`，双位补零页码用 `context { let p = counter(page).get().first(); let t = counter(page).final().first(); ... }`；页边距 `margin: (x: 18mm, y: 22mm)`，分节容器使用 `grid(columns: (34mm, 1fr), column-gutter: 10mm)`（单节超长时拆为顶层流式布局 + 左缩进外挂边注确保平滑分页）。

---

## 10. 数据可视化图表与 UI 线框图标几何规范

### 10.1 单色调数据可视化体系与高语义安全阀
- **4 阶顺序色盘（消费 §2.2 `--chart-1..4`，全部满足与画布 `≥ 3:1`）**：单变量顺序数据（如近 7 日专注时长、版本吞吐对比）按 `--chart-1` → `--chart-4` 依次取色；参考基线使用 `--chart-ref` + `stroke-dasharray: 3 3`；异常峰值用 `--chart-anomaly` 单点标注。
- **多序列与色盲无障碍规则**：超过 3 组分类序列对比时，**不得仅靠蓝色明度区分**——必须叠加不同线型（实线/虚线/点划线）、标记形状（圆点/菱形/三角）或直接数值标签。
- **高语义密度领域安全阀（Opt-in）**：当本系统应用于监控可观测性、CI/CD 流水线、金融交易或代码 Diff 等必须瞬间区分「通过 / 警告 / 故障」的产品时，允许按需启用低饱和度语义扩展色（哑光鼠尾草绿 `#2f6f55` / 哑光琥珀 `#8f6224` / 哑光深红 `#9f2d27`，深色同步提亮至 AA），且仍禁止霓虹高饱和色；超过 5 列的高密度交互数据表允许使用 `1px solid var(--line)` 极淡行基线辅助横向扫视。
- **图表极简原则**：无外框卡片、无左右 Y 轴竖线、无竖向网格线；水平参考线最多 `3–4` 条（`--chart-grid`）；刻度字号 `11.5px`、`tabular-nums`、`--chart-axis`；图例左对齐置于图上方 `14px`（无边框，`8×8px` 圆角 `3px` 色块 + `12px · --muted`）。

### 10.2 UI 线框图标统一几何规范
- `viewBox="0 0 24 24"`，`fill="none"`，`stroke="currentColor"`，`stroke-linecap="round"`，`stroke-linejoin="round"`；纯装饰图标必须标注 `aria-hidden="true"`。
- 描边宽度：`14px → 1.8`、`16px → 1.65`、`18–20px → 1.6`。
- 同一产品只用单一线框风格（推荐 Lucide 体系），禁止混排实心与线框图标，**禁止使用任何彩色 Emoji 充当 UI 图标**。

---

## 11. 防变味量化红线（R01–R14）

| ID | 常见变味症状 | 机械核查红线（除 §1.1 显式豁免外，违反即不合规） |
|---|---|---|
| **R01** | **卡片回潮** | 页面出现包裹表单、设置、特性、定价非推荐档、指标或空状态的带底/带框容器。 |
| **R02** | **线条回潮** | 页面结构出现 `<hr>`、标题下划线、侧栏边线、列表横线或表格网格线。 |
| **R03** | **圣诞树破色** | 常规状态标、图标底或链接使用亮绿/大红/亮橙/紫粉霓虹色。 |
| **R04** | **主按钮失序** | 主按钮用高饱和电蓝实底；单视口出现 `≥ 2` 个黑/白实底主按钮；矩阵/列表出现成排椭圆按钮。 |
| **R05** | **天光丢失或过蓝** | 浅色退化为纯白 `#ffffff`，或背景蓝度高于 §2.3 Cool Sky 配方导致发闷。 |
| **R06** | **深色搜索栏套灰框** | 深色或系统深色下，复合搜索胶囊内部 `<input>` 残留背景、边框或阴影。 |
| **R07** | **文案与 Emoji 污染** | 出现装饰性英文眉标、标题下方解释句、营销爆款词或彩色 Emoji UI 图标。 |
| **R08** | **网站退化为 Bento/三栏下载卡** | 官网出现九宫格卡片、渐变大字、黑底页脚，或下载页出现三栏 OS 卡片。 |
| **R09** | **文档退化为默认网页打印** | 文档 `h2` 带底线、代码块彩虹高亮、打印态保留行内代码灰胶囊或未关闭 `backdrop-filter` 导致糊字。 |
| **R10** | **未定制原生控件** | 露出原生蓝方块复选框、`number` 微调箭头、WebKit 搜索原生叉号、未定制 `<select>` 箭头，或左下角主题切换弹出原生菜单。 |
| **R11** | **字重与布局漂移** | 使用非 `400/500/600/700` 中间字重；设置左栏写 `grid-row: 1 / span N`；数字列漏写 `tabular-nums`。 |
| **R12** | **无障碍与对比度破损** | 精简按钮漏写 `aria-label`；可读文字对比度低于 `4.5:1`；误用 `:focus` 导致点击残留蓝框或去掉 `outline` 破坏高对比度模式。 |
| **R13** | **天光被盖死或毛玻璃发灰** | 写了 `html, body { background: var(--canvas) }` 盖死 `body::before`，或在 `body` 上写了 `isolation: isolate` 导致深色毛玻璃发灰。 |
| **R14** | **日月双图标 & 移动端溢出** | 主题切换同时露出日月双图标（漏写 `[hidden] { display: none !important; }`）；或窄屏顶栏折行、表格/代码撑破视口、文档目录未折叠。 |

---

## 12. 核心交互流与主题持久化契约

### 12.1 主题持久化与防闪烁启动脚本（必选）
- **存储契约**：`localStorage` 键名推荐 `app-theme`，枚举值限定 `'system' | 'light' | 'dark'`；`system` 模式下**移除** `document.documentElement.removeAttribute('data-theme')`（使 `@media (prefers-color-scheme: dark)` 接管）；隐私模式或禁用存储时通过 `try/catch` 自动降级为内存状态。
- **防深色首屏白闪（FOUC）**：在 `<head>` 样式表之前同步内联执行：
```html
<script>
  try {
    var t = localStorage.getItem('app-theme');
    if (t === 'light' || t === 'dark') document.documentElement.dataset.theme = t;
  } catch (e) {}
</script>
```
- **双入口同步**：角落一键直切按钮（推荐组件名 `<ThemeToggle>`）与设置页三态选择器（`<ThemeControl>`）通过 `window.dispatchEvent(new CustomEvent('app-theme-change', { detail: mode }))` 保持双向实时同步。

### 12.2 条件流：搜索 → 详情 → 回搜闭环（适用于检索型产品）
首页聚焦搜索；点击进入详情页后收起搜索框，改由「`< 返回` + 大字实体标题」主导画面；随时可通过返回按钮、侧栏首页或 `⌘K / Ctrl+K` 回到搜索并自动聚焦。

### 12.3 条件流：渐进披露与默认目录（适用于桌面文件下载/导出软件）
用户可见产物默认保存至系统 **`~/Downloads/<AppName>`**（Windows：`%USERPROFILE%\Downloads\<AppName>`），内部数据库/日志/配置留在应用数据目录；低频路径配置仅在最终确认弹窗按需展开与设置页常驻。

---

## 13. 附录：同系列产品图标系统（内部品牌套件参考）

> 本章仅适用于 1Product 自有产品家族（如 1Paper / 1Question / 1Clip）；外部产品套用本设计语言时，应保留圆角规范与全平台导出卫生标准，替换为你自己的品牌几何与主色。

1. **统一画布与底板**：`1024×1024` 矢量源图，macOS Squircle 底板（`x="64" y="64" width="896" height="896" rx="224"`），底色 `#eef5ff`。
2. **四级等距折纸蓝白色阶**：受光白 `#ffffff` · 浅天蓝 `#85c6f8` · 中天蓝 `#4599f5` · 深钴蓝 `#205cf0`。
3. **视觉重心与全平台导出**：核心几何居中占底板 `54%–60%`，左上统一光源；导出前确保透明像素（`alpha == 0`）RGB 归零；macOS `.icns` 覆盖 11 档尺寸，Windows `.ico` 覆盖 `16/24/32/48/64/256`，Web 输出 `app-icon.png` 与 `favicon-32.png`。

---

## 14. 文案与去冗余规范（Microcopy）

| 冗余 / AI 味写法（禁止） | 1Product 极简写法（推荐） |
|---|---|
| `MODULE / OVERVIEW` + `项目检索` + `按名称、分类和状态快速检索本地记录。` | **`项目检索`** |
| `点格子展开变体；点列标题可批量勾选该列全部文件。` | *（直接删除，悬停亮起即直觉）* |
| 空状态大白框 + `还没有任何数据，你可以点击下方按钮导入或拖入文件开始体验……` | 居中留白 + `还没有记录` + 1 个主按钮 `导入文件` |
| `042 042 - 核心模块 (Beta) - 限时推荐` | **`042 核心模块`** |
| 写死假默认常用项（用户尚未产生历史时） | 默认留空，仅展示用户真实最近记录 |
| 行尾重复冗长文案：`在文件管理器中打开所在位置` | 静音图标 + 短词：`[14px Folder SVG] 显示文件` |

---

## 15. 新项目接入指令与上线验收门禁

### 15.1 给 AI / 工程师的接入指令
将本文件放入项目仓库并附上以下 3 条指令：
1. **严格复用 §2.2–§2.3 CSS Token 与天光底座**（含双轨深色、`[hidden]` 保护与 `<head>` 防闪烁脚本）；
2. **按目标介质执行对应章节**（软件 §5–§7、网站/悬停顶栏/下载页 §8、文档/幻灯片/A4 印刷 §9、图表与图标 §10）；
3. **交付前逐项通过 §11 红线（`R01–R14`）与 §15.2 运行态门禁**。

### 15.2 上线前验收门禁
1. **静态红线清零**：逐条核查 §11 全部 14 条量化红线（`R01`–`R14`），零违规（仅允许 §1.1 显式豁免项）。
2. **双轨深浅与无闪启动**：切至 `system` 模式并切换操作系统深浅色，验证界面实时跟随且刷新无首屏白闪。
3. **键盘、触控与降级**：完整 `Tab` 遍历焦点环可见、弹窗 `Esc` 归还焦点、`forced-colors: active` 不丢框；`@supports not (backdrop-filter)`、`prefers-reduced-transparency` 与 `prefers-reduced-motion` 均正常降级。
4. **跨设备响应式实拍**：在桌面 `1440px`、平板 `840px` 与手机 `390px` 实测无横向溢出、顶栏不折行、悬停顶栏在触控端可点击展开。
5. **印刷实拍（如含文档）**：导出 PDF 核验纯白纸底、行内代码无灰胶囊、跨页表格不截断、文字可正常选中无栅格糊字。
6. **条件交互核验（如含对应场景）**：检索→详情 `⌘K` 闭环正常；桌面软件默认下载目录指向系统「下载/`<AppName>`」；第三方脏标题已自动清洗。
