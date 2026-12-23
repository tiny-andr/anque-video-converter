# Kimi Code Desktop 字体渲染与排版调研报告

- 日期：2026-12-23
- 调研对象：[MoonshotAI/kimi-code](https://github.com/MoonshotAI/kimi-code) 桌面客户端（Kimi Code Desktop，Electron + Vue 3）
- 源码快照：`main` @ `93c9c80260026aa98c83e851b6162497c848cbf5`（2026-12-22），`apps/desktop/package.json` 版本 1.7.2，Electron 45.1.0
- 方法：只读源码调研，未启动客户端做截图实测。下文数值均为源码声明；最终栅格化、字形微调和抗锯齿由 Electron 内置的 Chromium 渲染引擎决定。
- 范围：仅桌面客户端。其渲染层直接写在 `apps/desktop/src/renderer`，并复用 monorepo 里的 `packages/app-core`、`app-ui`、`app-markdown`、`app-components`、`app-client`。这些包同时被其它前端界面使用，本文只沿桌面端调用链分析。文中路径均相对于上游仓库根目录，行号对应上述快照。

## 1. 结论

- 桌面端有一套**自己的字体系统**：内置三款可变字体，按作用域分配字体栈；用户可在「字体与排版」设置里换成系统字体、自定义字体栈或本机已安装字体。
- 默认观感由三款字体拼出：**Schibsted Grotesk**（拉丁 UI / 对话正文）+ **Noto Sans SC**（中文回退）+ **JetBrains Mono**（代码、diff、文件预览、集成终端）。
- 渲染基调是「正文灰度抗锯齿、禁用字体合成、代码禁用连字、强调用 600 字重而不是更黑、数字在计时/计数场景用等宽数字」。
- 字号体系分两层：UI chrome 用 `--ui-*` px 阶梯；聊天 Markdown 用独立的 `--markdown-*` token。两者都由 `data-font-scale` 的四档（小/中/大/特大）联动。
- 集成终端是独立的 xterm.js 6 + WebGL 渲染路径，字体、字号、行高、字间距、最低对比度都单独配置。

## 2. 内置字体资产

定义在 `packages/app-core/src/lib/bundledFonts.ts`，实际字体文件来自 `@fontsource-variable/*`（版本取自 `pnpm-lock.yaml`）。

| 字体家族名（CSS 里使用的 family） | 界面显示名 | 类型 | 可变字重轴 | 加载的字形样式 | 依赖包 / 版本 | 默认承担 |
|---|---|---|---|---|---|---|
| `Schibsted Grotesk Variable` | Schibsted Grotesk | sans | 400–900 | upright + italic（`wght.css`、`wght-italic.css`） | `@fontsource-variable/schibsted-grotesk` 5.3.0 | UI、对话正文的拉丁字形 |
| `Noto Sans SC Variable` | Noto Sans SC | sans | 100–900 | 仅 upright（`wght.css`，没有 italic） | `@fontsource-variable/noto-sans-sc` 5.3.1 | UI、对话正文的中文字形 |
| `JetBrains Mono Variable` | JetBrains Mono | mono | 100–800 | upright + italic（`wght.css`、`wght-italic.css`） | `@fontsource-variable/jetbrains-mono` 5.3.0 | 代码、diff、文件预览、集成终端 |

加载逻辑在 `packages/app-core/src/composables/loadBundledFonts.ts`：

- 每个字体家族对应一个动态 `import()` loader，只有被设置引用到才加载对应 CSS，不把三套字体无条件塞进首屏。
- 同一个家族的并发加载会合并为一个 Promise；加载后调用 `document.fonts.load('1em "<family>"')` 触发浏览器真正取字形；失败时从缓存移除，允许下次重试。
- 字体名同时登记了带/不带 `Variable` 后缀的别名（`aliases`），用户手动输入 `Schibsted Grotesk` 之类也会被识别为内置字体。
- `@fontsource-variable/inter` 5.2.8 在桌面渲染层里没有使用，它是 VS Code 扩展的依赖。

## 3. 默认字体方案与用户可调项

### 3.1 四个字体作用域

`packages/app-core/src/composables/useFontPrefs.ts`：

| 作用域 target | 设置项 | 默认模式 | 默认字体栈（`kimi` 方案） | 可选项 |
|---|---|---|---|---|
| `ui` | UI 字体（会话之外的界面文字） | `kimi` | `"Schibsted Grotesk Variable", "Noto Sans SC Variable"` | Kimi 默认 / 系统 / 自定义 |
| `transcript` | 对话正文字体（会话里的消息正文） | `same`（跟随 `ui`） | 同上 | 同 UI / Kimi / 系统 / 自定义 |
| `code` | 代码字体（代码块、diff、文件预览） | `kimi` | `"JetBrains Mono Variable"` | Kimi 默认 / 系统 / 自定义 |
| `terminal` | 终端字体（集成终端） | `same`（跟随 `code`） | 同上 | 同代码 / Kimi / 系统 / 自定义 |

- `FONT_FOLLOWS = { transcript: 'ui', terminal: 'code' }`：`same` 模式下不是复制一份字体列表，而是在 `effectiveFontPrefs()` 里实时取被跟随作用域当前生效的字体列表。
- 全新配置里 `ui`、`code` 取 `DEFAULT_FONT_MODE = 'kimi'`，`transcript`、`terminal` 初始为 `same`，所以开箱即得表中的默认栈。

### 3.2 自定义规则与持久化

- 模式：`kimi`、`system`、`custom`，可跟随的作用域多一个 `same`。
- 自定义字体栈：最多 16 个家族；每项去掉 `"` 和 `\`、trim、截断到 100 字符；去重保序；遇到 `serif`、`sans-serif`、`monospace`、`cursive`、`fantasy`、`ui-serif`、`ui-rounded`、`emoji`、`math`、`fangsong` 等通用族名时**从该处截断**（不允许用通用族偷渡到栈里）。
- `-apple-system` 归一化为 `system-ui`；`BlinkMacSystemFont` 等系统关键字可直接识别。
- 只有 `terminal` 作用域接受单独字号：取整后夹到 **9–32px**，非数字或非有限值回落为默认；其它作用域字号恒为 `null`，交给全局 `data-font-scale`。设置页里的输入文案也区分「Kimi Code default / System default / Custom」。
- 存储键 `localStorage['kimi-web.fonts']`，结构为 `{ ui, transcript, code, terminal } → { mode, families, size }`；解析时容错，坏值按空配置处理。监听 `storage` 事件，多窗口同步。
- 生效方式：`applyFontPrefs()` 把结果写到根元素的内联 CSS 变量。每次变更先触发 `loadBundledFonts()`，再写变量：

| target | 字体族变量 | 字号变量 |
|---|---|---|
| `ui` | `--user-font-ui` | —（由 `--base-font` 体系控制） |
| `transcript` | `--user-font-transcript` | — |
| `code` | `--user-font-mono` | — |
| `terminal` | `--user-font-terminal` | `--user-terminal-size`（仅用户显式设置时写为 `Npx`） |

- 值为空时 `removeProperty`，回落到 CSS 系统栈。系统模式下 `modeFamilies()` 返回空列表，因此等价于清空用户字体变量。

### 3.3 系统字体模式如何挑字

`packages/app-core/src/composables/defaultFontFamilies.ts` 不只是拿系统栈的第一个字体名，而是实测：

- `ui` / `transcript` 读 `--font-ui-system`，`code` / `terminal` 读 `--font-mono-system`，解析成去重后的候选列表。
- 用离屏 `<canvas>` 的 `measureText`，以 48px 为基准，分别把每个候选与 `monospace`、`serif` 两个基线对比宽度；宽度与基线不同才认为该字体真的存在并能渲染。
- 两段探针文字：拉丁 `mmmmmmmmmmlli WQ@#0123`，CJK `永和九年岁在癸丑暮春之初`。
- 结果分别挑出「首个能渲染拉丁的候选」和「首个能渲染 CJK 的非通用候选」作为主字体；同一字体两者都能画则只保留一个。这些主字体用于字体列表里的标签/预览。

### 3.4 本机已安装字体

`packages/app-core/src/composables/useLocalFonts.ts`、`packages/app-client/src/composables/useFontMetadata.ts`：

- 通过 Chromium 的 Local Font Access API `window.queryLocalFonts()` 枚举本机字体；不支持或拒绝授权时状态为 `unavailable`，设置页提示改为手动输入家族名。
- 每个家族只留一个代表 face，优先选 `regular / normal / roman / book` 的正体；同时记录 `fullName` 小写后的搜索名。
- 列表里的本机字体预览按可见性（`IntersectionObserver`）惰性读取字体文件并解析元数据（本地化名称、自带 sample 文本），读取队列最多 2 个并发、可见项优先；读取失败标 `unavailable` 并回落显示家族名。默认示例文字为 `The Dark Side of the Moon 江月何年初照人 3.1415926`。

## 4. CSS 字体栈与全局渲染开关

### 4.1 字族变量

`packages/app-ui/src/style.css:485` 起定义（下文为便于阅读合并了换行）：

```css
--font-ui-system: -apple-system, BlinkMacSystemFont, "Segoe UI Variable Text",
  "Segoe UI", system-ui, "Ubuntu Sans", Ubuntu, "Adwaita Sans", Cantarell,
  "Noto Sans", "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei UI",
  "Microsoft YaHei", "Noto Sans CJK SC", "Source Han Sans SC",
  "WenQuanYi Micro Hei", sans-serif, "Apple Color Emoji", "Segoe UI Emoji",
  "Segoe UI Symbol", "Noto Color Emoji";
--font-mono-system: ui-monospace, "SF Mono", SFMono-Regular, Menlo,
  "Cascadia Mono", Consolas, monospace;

--font-ui:         var(--user-font-ui, -apple-system), var(--font-ui-system);
--font-mono:       var(--user-font-mono, ui-monospace), var(--font-mono-system);
--font-terminal:   var(--user-font-terminal, ui-monospace), var(--font-mono-system);
--font-transcript: var(--user-font-transcript, -apple-system), var(--font-ui-system);
--font-kbd:        var(--font-ui);
```

- 结构统一是「用户字体（缺省时一个系统关键字）+ 完整系统回退栈」。
- `quoteFontFamily()`（`useFontPrefs.ts`）负责加引号：`ui-monospace` 展开为 `ui-monospace, "SF Mono", SFMono-Regular, Menlo, "Cascadia Mono", Consolas`；系统关键字和通用族名原样输出；普通家族名包双引号。
- 实际使用：`body` 用 `--font-ui`；聊天消息正文 `.u-bub .u-text`、`.a-msg .msg` 与 Markdown 用 `--font-transcript`；Markdown 里的代码用 `--font-mono`；集成终端用 `--font-terminal`；键帽 `<kbd>` 跟随 UI 字体。

### 4.2 body 基线

`apps/desktop/src/renderer/style.css:318`：

```css
body {
  font-family: var(--font-ui);
  color: var(--color-text);
  background: var(--color-bg);
  font-size: var(--text-base);   /* Medium 下 14px */
  font-weight: 400;
  line-height: 1.6;
  font-optical-sizing: auto;
  -webkit-font-smoothing: antialiased;
  -moz-osx-font-smoothing: grayscale;
  text-rendering: auto;
  font-synthesis: none;
  text-size-adjust: 100%;
  -webkit-hyphens: none;
  hyphens: none;
}
html { -webkit-text-size-adjust: 100%; tab-size: 4; }
```

要点：

- **灰度抗锯齿**（`antialiased` / `grayscale`）而不是浏览器默认的亚像素渲染；`text-rendering: auto` 交给引擎做字距与连字优化。
- `font-optical-sizing: auto` 允许带 `opsz` 轴的可变字体自动切光学尺寸（三款内置变量字体是否有 opsz 轴未逐一核实，属性本身已声明）。
- `font-synthesis: none` 禁止浏览器合成粗体/斜体；再配合 `b, strong { font-weight: var(--weight-medium) }` 把 UA 的 `bolder` 固定到设计 token，避免加粗时字重跳级。
- `hyphens: none`：换行不会凭空插入连字符，折行仍由 `word-break` / `overflow-wrap` 决定。
- `html` 没有改根字号，`rem` 按浏览器默认 16px 计算；Markdown token 的 rem 换算依赖这一点。

### 4.3 禁用连字

`apps/desktop/src/renderer/style.css:217` 的全局规则：

```css
/* Render code literally: disable the ligatures coding fonts enable by default
   (e.g. `!=` collapsing to `≠`, `=>` to `⇒`). */
code, pre, samp, tt {
  font-feature-settings: "liga" 0, "calt" 0, "ss01" 0;
  font-variant-ligatures: none;
}
```

- JetBrains Mono 默认会把 `!=`、`=>` 等合成连字；桌面端在代码语义元素上一律关闭，并同时关掉 `calt`（上下文替换）和 `ss01`（风格集 1）。
- 多个独立组件不依赖这条全局规则也能自保，重复声明同一组属性：`HighlightedCode.vue`、工具输出 `OutputPanel.vue`、`GrepTool.vue`、`GlobTool.vue`、`BashTaskPanel.vue`、Markdown 渲染的代码区等。
- 这是有变更记录回归过的点：上游 changelog 里既有「修复 Markdown 渲染器升级后聊天代码块以 UI 字体、错误字号渲染」，也有「渲染代码时不使用字体连字」。

### 4.4 中西文混排与数字

- **CJK / 拉丁自动间距**：桌面渲染层注释写明「Transcript prose uses Chromium's CJK/Latin spacing for mixed-language text」；`.md`、`.u-bub .u-text`、`.a-msg .msg`、`.chat` 以及部分 dock 文本用 `text-autospace: normal`；`.chat` 和 Markdown 的 `pre`、`code`、`diffs-container`、浏览器/工具值视图等用 `text-autospace: no-autospace`，避免代码、URL、diff 因自动加宽而错列（`apps/desktop/src/renderer/style.css:431`、`packages/app-components/src/chat/ChatPane.vue:2100`、`packages/app-markdown/src/Markdown.vue:1097`）。
- **等宽数字**：`font-variant-numeric: tabular-nums` 覆盖大量计时、计数、坐标、页码、表格、状态栏、有序列表 marker 等，例如 `ChatPane.vue` 的运行计时、`SessionRow.vue`、`TasksPane.vue`、`SubagentGrid.vue`、`BrowserControlSurface.vue`、`ScreenshotOverlay.vue`、`InspectorPane.vue`，以及 `.md :deep(ol > li::marker)`。目的很明显：数字跳动时宽度不抖。
- **比例数字**：token 组成统计一类需要紧凑排版的数字显式用 `proportional-nums`（`ContextComposition.vue`、`SessionInfoContext.vue`）。
- 显式 `letter-spacing` 很少：全局字体栈不做负字距；零散值只有 `0.02em`、`0.04em`、移动端 `-0.3px` 之类个别装饰/标题场景。Markdown 正文明确 `--markdown-letter-spacing: 0`。

## 5. 字号、字重与行高体系

### 5.1 全局四档字号

`packages/app-ui/src/style.css:730`：

| `html[data-font-scale]` | 界面文案 | `--base-font` | `--ui-shift` | `--markdown-font-scale` |
|---|---|---|---|---|
| `small` | 小 | 12px | -2px | `12 / 14` |
| `medium`（也作 `:root` 缺省） | 标准 | 14px | 0 | `1` |
| `large` | 大 | 16px | +2px | `16 / 14` |
| `xlarge` | 特大 | 18px | +4px | `18 / 14` |

- 外观状态由 `packages/app-core/src/composables/useAppearance.ts` 管理：存储键 `kimi-web.font-scale`，写入 `document.documentElement.dataset.fontScale`，未知值退化到 medium。
- 旧 `--text-*` 尺寸全部别名到新 token：`--text-2xs = --ui-c1 - 1px`、`--text-xs = --ui-c1`、`--text-sm = --ui-b2 - 1px`、`--text-base = --ui-b2`、`--text-lg = --ui-t2`、`--text-xl = --ui-t1`、`--text-2xl = --ui-t0`。

### 5.2 UI 级 `--ui-*`（chrome，不用于 Markdown 正文）

定义（`packages/app-ui/src/style.css:538`）：

```css
--ui-shift: calc(var(--base-font, 14px) - 14px);
--ui-t0: min(calc(20px + var(--ui-shift)), 24px);
--ui-t1: min(calc(18px + var(--ui-shift)), 22px);
--ui-t2: calc(16px + var(--ui-shift));
--ui-b1: calc(15px + var(--ui-shift));
--ui-b2: calc(14px + var(--ui-shift));
--ui-c1: calc(12px + var(--ui-shift));
--ui-c2: calc(10px + var(--ui-shift));
```

| token | small | medium | large | xlarge |
|---|---|---|---|---|
| `--ui-t0`（受 24px 上限约束） | 18px | 20px | 22px | 24px |
| `--ui-t1`（受 22px 上限约束） | 16px | 18px | 20px | 22px |
| `--ui-t2` | 14px | 16px | 18px | 20px |
| `--ui-b1` | 13px | 15px | 17px | 19px |
| `--ui-b2`（= `--text-base`） | 12px | 14px | 16px | 18px |
| `--ui-c1`（= `--text-xs`） | 10px | 12px | 14px | 16px |
| `--ui-c2` | 8px | 10px | 12px | 14px |

配套工具类把行高锁定为整数像素：`line-height: round(calc(token × ratio), 1px)`，UI 组比例为 t0 1.40、t1 1.44、t2 1.50、b1 1.47、b2 1.42、c1 1.50、c2 1.40（`.text-ui-t0` … `.text-ui-c2`）。例：Medium 下 `--text-base` 14px 对应行高 `round(14 × 1.42) = 20px`，与 body 的 1.6 只在个别直接继承处不同。

### 5.3 Markdown 字体 token

`packages/app-ui/src/markdown-tokens.css` 是聊天 Markdown 的真实来源，随 `data-font-scale` 整体乘 `--markdown-font-scale`。默认 Medium 下（rem 按 16px）：

| 元素 | token | 计算 | Medium 实际值 |
|---|---|---|---|
| 正文 | `--markdown-body-font-size` / `-line-height` | `0.875rem` / `22/14` | 14px / 22px（≈1.571） |
| h1 | `--markdown-h1-font-size` / `-line-height` | `1.25rem` / `1.6` | 20px / 1.6 |
| h2 | `--markdown-h2-font-size` / `-line-height` | `1.125rem` / `28/18` | 18px / 1.556 |
| h3–h6 | `--markdown-h3-font-size` / `-line-height` | `1rem` / `1.625` | 16px / 1.625 |
| 引用、表格 | `--markdown-quote-*`、`--markdown-table-*` | `0.875rem` / `22/14` | 14px / 22px，与正文同阶 |
| 代码块正文 | `--markdown-code-font-size` / `-line-height` | `0.875rem` / `22/14` | 14px / 22px |
| 代码块标题栏 | `--markdown-code-header-font-size` / `-line-height` | `0.875rem` / `20/14` | 14px / ≈1.429 |
| 图片说明 | `--markdown-image-caption-font-size` / `-line-height` | `0.75rem` / `1.5` | 12px / 1.5 |

- 字重：`--markdown-font-weight-regular: 400`，`--markdown-font-weight-emphasis: 600`。Markdown 内 `strong`、`b`、所有标题都用 600；粗体行内代码也提到 600。标题颜色与正文相同，不加下边框、不改字距。
- 字族：正文 `--markdown-font-family` 默认取 `var(--font-transcript, …系统 UI 栈…)`；代码 `--markdown-code-font-family` 取 `var(--font-mono, …系统等宽栈…)`。
- 注意区分：`packages/app-ui/src/style.css:538` 附近还有一组 `--md-h1/h2/h3`（Medium 22/20/18px）和 `--md-b1/b2/b3`（14/13/13px），它们是 UI token 层的别名，供内容字号 `--content-font-size`、终端默认字号、移动壳等使用；聊天 Markdown 组件实际读取的是 `--markdown-*` 这一组，标题比那组别名略小。
- 窄屏微调：`apps/desktop/src/renderer/style.css:478` 在 `@media (max-width: 640px)` 下把 `--content-font-size` 提到 `calc(var(--md-b1) + 2px)`，移动壳里的旧消息内容会大 2px；Markdown token 本身不参与这个媒体查询。

### 5.4 Markdown 组件里的具体排版（`packages/app-markdown/src/Markdown.vue`）

- 根规则：`font: 400 var(--markdown-body-font-size)/var(--markdown-body-line-height) var(--markdown-font-family); letter-spacing: 0; word-break: break-word;`。
- 标题 `h1`–`h6`：`font-weight: 600`、正文同色、margin/padding/border 全为 0；字号行高见上表；标题内的行内代码字号 `inherit`。
- 行内代码（非 `pre` 内）：`font: 400 code-size/code-line-height var(--markdown-code-font-family); font-size-adjust: ex-height 0.5;`。**用 `ex-height 0.5` 校正 JetBrains Mono 与比例正文字体的 x 高度差**，让代码不显得忽大忽小；背景是 `--markdown-inline-code-background`（映射 `--color-selected`），圆角 `0.25rem`、水平内边距 `0.25rem`、`box-decoration-break: clone` 让跨行代码每段都保留圆角背景。
- 代码块正文：`font: 400 var(--markdown-code-font-size)/var(--markdown-code-line-height) var(--markdown-code-font-family)`，并由 `--vscode-editor-font-size` / `--vscode-editor-line-height` 把同一组值传给内部代码/diff 渲染器；diff 的 `--diffs-font-size`、`--diffs-font-family`、`--diffs-line-height` 同样取自这组 token。
- 代码块标题栏/语言标签/复制等按钮：故意用 **UI 无衬线** `var(--markdown-font-family)`，14px/≈1.43、字重 400、次级图标色；只有代码体用等宽。这就是「标题栏像界面、代码像代码」的来源。
- 可达性/交互文字：链接下划线偏移等交给 `text-decoration: underline`，引用左边线 `--markdown-quote-rule-width: 0.125rem`、颜色随正文缩进，任务列表复选框相关字号不参与正文阶梯。
- 文字颜色（`markdown-tokens.css`）：正文浅色 `rgb(0 0 0 / 90%)`、深色 `rgb(255 255 255 / 84%)`；链接沿用 `--color-link`（浅 `#0a5ad0` / 深 `#47a0ff`）；代码块底色浅 `#ffffff` / 深 `#292929`。语法色为浅/深两套，如 heading/property/function `#2f6fc4` / `#5397e6`，string `#22863a` / `#98c379`，keyword `#a500b5` / `#d876e3`，number `#8b6b00` / `#d5a700`，comment `#737373` / `#909090`。

## 6. 集成终端：xterm.js + WebGL

`apps/desktop/src/renderer/composables/terminalStartup.ts` 与 `components/terminal/TerminalView.vue`。它是桌面端唯一完全不走 CSS 排版的文字区域。

### 6.1 依赖与初始化

- `@xterm/xterm` 6.0.0、`@xterm/addon-fit` 0.11.0、`@xterm/addon-web-links` 0.12.0、`@xterm/addon-webgl` 0.19.0（`pnpm-lock.yaml`）。四个包全部动态 `import()`，只有第一次打开终端才加载。
- `loadTerminal()` 先 `await document.fonts?.ready`，确保 WebFont 就绪后再创建终端，避免 xterm 提前按回退字体测量字符宽度导致列数错乱。
- `next.open(host)` 之后在 `try/catch` 里加载 `WebglAddon`，并挂 `onContextLoss(() => webgl.dispose())`；WebGL 不可用或抛错时 xterm 保留默认渲染器。

### 6.2 传给 xterm 的选项

```ts
new XTerm({
  cursorBlink: true,
  convertEol: true,
  fontFamily: terminalFontFamily(), // 用户栈 + 终端专用回退栈
  fontSize: terminalFontSize(),     // 用户设置的 9–32px；未设置取 --md-b2，Medium 下 13px
  lineHeight: 1.1,
  letterSpacing: 0,
  scrollback: 4000,
  screenReaderMode: terminalScreenReader.value,
  minimumContrastRatio: TERMINAL_MINIMUM_CONTRAST_RATIO, // 4.5
  theme: readTerminalTheme(useIsDark().value),
})
```

- `terminalFontFamily()`：若终端有生效字体，返回 `families.map(quoteFontFamily).join(', ') + ', ' + TERMINAL_FONT`；否则只返回 `TERMINAL_FONT`：

  ```text
  ui-monospace, "SF Mono", SFMono-Regular, Menlo, "Cascadia Mono", Consolas,
  "Symbols Nerd Font Mono", "MesloLGS NF", "MesloLGS Nerd Font Mono",
  "JetBrainsMono Nerd Font Mono", "Hack Nerd Font Mono", "FiraCode Nerd Font Mono", monospace
  ```

  相比普通 UI 等宽栈，这里追加了多款 Nerd Font 的 Mono 变体，专门给提示符、文件图标等 Powerline/Nerd Font 字形兜底。
- `terminalFontSize()`：`terminalPrefs.value.size ?? tokenPx('--md-b2', 13)`；用一个隐藏探针读取真实计算值，读不到用 13。所以用户未单独设终端字号时，它跟随全局字号档（Medium 13px）。
- 行高固定为无单位数 **1.1**（CSS 侧 `--terminal-line-height: 1.1`、预览同用此 token），字间距 **0**；终端刻意保持紧凑的逐行网格，与正文的 1.6 行高形成对比。
- `minimumContrastRatio: 4.5` 即 WCAG AA 正文对比度，xterm 会在必要时自动调亮/调暗前景；主题色从应用 CSS 变量读取（`packages/app-ui/src/lib/terminalTheme.ts`），含 ANSI 16 色、cursor、selection，取不到时用内置 light/dark fallback。
- 字号热更新：`TerminalView.vue` 监听 `terminalPrefs`；若用户没设固定 px，还 `MutationObserver` 监听根元素 `data-font-scale` 变化，更新 `term.options.fontSize` 后重新 `fit()` 并把新行列数通知 PTY。

### 6.3 终端字体预览

设置页的 `TerminalFontPreview.vue` 复用同一个 `useTerminalFonts()` 和 xterm：读 `--font-terminal` 与探针解析出的 `--terminal-font-size`，在根元素 `style` 或 `data-font-scale` 变化以及 `document.fonts` 的 `loadingdone` 时同步 `term.options`。预览实例额外 `disableStdin: true`、`cursorBlink: false`、`cursorStyle: 'bar'`、`scrollback: 0`，用真实终端引擎画样例，不是拿普通 `<pre>` 仿的。

## 7. 设置界面里的字体预览细节

- 字族列表项 `packages/app-components/src/settings/FontOptionPreview.vue`：右侧示例文字的行内字体栈是 `所选字族, "Adobe Blank 2"`。`Adobe Blank 2` 是随组件打包的 `AdobeBlank2.otf.woff`（`font-display: block`），所有码位都映射到空白字形。这样所选字体缺失某个字符时，渲染落到“空白”而不是悄悄回退到系统字体——列表里看到缺字就是真的缺字。内置字体则直接加载对应 @fontsource CSS。
- 列表高度锁 `1lh`、`overflow: clip` 配合 `overflow-clip-margin: var(--space-1)`，字形下伸部不被裁掉又不撑高行。
- 字体来源用芯片区分：`System default`（系统默认，中性色）、`Bundled`（内置，信息色）、`Installed`（本机已安装，成功色）、`Manual`（手动输入但未在安装列表匹配到，警告色）。
- 设置页标题「Typefaces and Fonts / 字体与排版」；四项字体的说明分别是：UI font「会话之外的界面文字」、Transcript font「对话中的消息正文」、Code font「代码块、diff 与文件预览」、Terminal font「集成终端里的文字」。列表可拖动排序，提示文案明确「靠前的字体缺字时由后面的字体渲染；全部缺失时才落到系统字体」。

## 8. 复刻桌面效果的最小清单

1. 打包或加载三款可变字体：Schibsted Grotesk（400–900，含斜体）、Noto Sans SC（100–900）、JetBrains Mono（100–800，含斜体）；按作用域给栈，拉丁走 Grotesk、CJK 回退 Noto、代码/终端走 JetBrains Mono。
2. body 设 `font-weight: 400; line-height: 1.6; -webkit-font-smoothing: antialiased; font-synthesis: none; text-rendering: auto; hyphens: none;`。
3. 所有代码语义元素关连字：`font-feature-settings: "liga" 0, "calt" 0, "ss01" 0; font-variant-ligatures: none;`。
4. 正文 14px/22px、强调 600；标题 20/18/16px、600；代码 14px/22px，标题栏用无衬线 14px/20px；行内代码加 `font-size-adjust: ex-height 0.5`。
5. 计时器、计数、表格、有序列表 marker 用 `tabular-nums`；正文 `text-autospace: normal`，代码/diff 显式 `no-autospace`。
6. 要嵌终端就用 xterm.js + WebGL，`lineHeight: 1.1`、`letterSpacing: 0`、最小对比度 4.5，等 `document.fonts.ready` 再初始化，并准备 Nerd Font 等宽回退栈。
7. 提供全局四档字号（12/14/16/18px）而不是散落的字号；让正文、标题、代码和终端默认字号跟着同一档位走，同时保留终端单独 9–32px 的覆盖。

## 9. 源码索引

| 主题 | 文件 |
|---|---|
| 内置字体清单、别名、可变字重范围 | `packages/app-core/src/lib/bundledFonts.ts` |
| 按需加载 @fontsource 字体 | `packages/app-core/src/composables/loadBundledFonts.ts` |
| 字体偏好、模式、校验、CSS 变量注入 | `packages/app-core/src/composables/useFontPrefs.ts` |
| 系统字体探测与拉丁/CJK 主字体选择 | `packages/app-core/src/composables/defaultFontFamilies.ts` |
| Local Font Access 枚举 | `packages/app-core/src/composables/useLocalFonts.ts` |
| 本机字体元数据队列 | `packages/app-client/src/composables/useFontMetadata.ts` |
| 字号档位持久化 | `packages/app-core/src/composables/useAppearance.ts` |
| 字族变量、UI 字阶、颜色 token | `packages/app-ui/src/style.css` |
| Markdown 字号/行高/颜色 token | `packages/app-ui/src/markdown-tokens.css` |
| 桌面全局 reset、body、禁连字 | `apps/desktop/src/renderer/style.css` |
| Markdown 组件排版规则 | `packages/app-markdown/src/Markdown.vue` |
| xterm 创建、终端字体栈与选项 | `apps/desktop/src/renderer/composables/terminalStartup.ts` |
| 终端视图字号热更新 | `apps/desktop/src/renderer/components/terminal/TerminalView.vue` |
| 终端主题与对比度 token | `packages/app-ui/src/lib/terminalTheme.ts` |
| 终端字体同步 composable | `packages/app-client/src/composables/useTerminalFonts.ts` |
| 字体设置页、预览、空白字体技巧 | `packages/app-components/src/settings/FontSettingsPage.vue`、`FontOptionPreview.vue`、`TerminalFontPreview.vue`、`FontUiPreview.vue`、`fontSettingsLabels.ts` |
| 字体设置中英文文案 | `packages/app-i18n/src/locales/en/settings.ts`、`zh/settings.ts` |