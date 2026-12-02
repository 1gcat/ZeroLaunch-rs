# ZeroLaunch GPUI 0.12 升级、主题系统与 UI/UX 重设计规格

日期：2026-12-02
状态：待最终审批（Builder Check 完成，已合入全部决策）
适用范围：`app/`（`zerolaunch-gpui`）、`crates/zerolaunch-rs/src/builtin_plugin/config/appearance_config.rs`、`crates/zerolaunch-rs/locales/`

---

## 1. 意图与背景（Intent & Why）

ZeroLaunch-rs 已拆除旧 Tauri 外壳并收敛为原生 GPUI 桌面应用，但当前前端存在三个结构性短板：

1. **依赖滞后**：`app/Cargo.toml` 仍锁定 `gpui-kit = "0.9.1"` 与 `gpui-shell = "0.9.1"`，上游最新稳定版已到 `0.12.0`（包含 `gpui-pre 0.3.15` 对齐、组件修复与依赖清理）。
2. **主题链路未打通**：`app/src/main.rs` 在启动时写死 `ThemeMode::Light` 和旧 NaiveUI 翠绿配色（`#18a058`）。尽管后端 `appearance-config` 已定义 `theme`（`system` / `light` / `dark`）与明暗色板，`crates/platform-windows/src/theme.rs` 也已实现 `WindowsThemeProvider` 与 `start_system_theme_monitor`，但 GPUI 前端完全未接入，设置窗原生标题栏在深色下也会出现「白顶黑身」。
3. **视觉与交互粗糙**：唤醒搜索窗缺乏精密命令面板的排版、选中层级、内联参数提示与底栏清晰度，且未消费 `appearance-config` 的配色/字体/副标题/背景图配置；设置窗存在顶栏冗余堆叠、表单全部垂直堆满全宽、按钮硬编码像素宽度截断译文、次级页面粗糙以及残留多个 GPUI 无法生效的旧 Tauri/CSS 配置项。

本次工作的目标是在升级到 `gpui-kit 0.12.0` / `gpui-shell 0.12.0` 的基础上，以**真实桌面工具的克制美学（方案 A：纯墨灰阶 × 朱砂红）**重设计唤醒搜索窗和设置窗口，完整实现浅色 / 深色 / 跟随系统三态主题，并彻底清理无用代码、遗留配置与废弃兼容逻辑。

---

## 2. 目标、非目标与反目标（Goals, Non-Goals, Anti-Goals）

### Goals（必须达成）
- `app` 升级到 `gpui-kit = "0.12.0"` 与 `gpui-shell = "0.12.0"`，全工作区编译、clippy 与单元测试通过。
- 完整实现 **浅色（Light）/ 深色（Dark）/ 跟随系统（System）** 三态主题：
  - `theme` 模式同步作用于**搜索窗与设置窗双窗**；
  - 启动即按配置生效，避免启动白屏闪烁；
  - 处于 `system` 模式时，通过 `start_system_theme_monitor` 监听 Windows 注册表 `AppsUseLightTheme` 变更并实时同步双窗；
  - 同步调用 Win32 DWM 深色模式属性，确保窗口边框、阴影与标题栏在深浅色下完全一致。
- **双窗配色边界清晰**：
  - **设置窗**（以及 GPUI 全局 `Theme`）始终锁定严谨的**纯墨灰阶 × 朱砂红（Monochrome Ink & Vermilion）**明暗双模；
  - **唤醒搜索窗**通过独立 `SearchPalette` 消费 `appearance-config` 的 14 项浅/深自定义配色（默认值同步为纯墨灰阶 × 朱砂红），以及字体、字号比例、副标题开关、圆角、尺寸与背景图片配置。
- 按纯墨灰阶 × 朱砂红体系重设计唤醒搜索窗与全部 8 个设置页视图，保留全部现有核心业务能力（快捷键、搜索/参数/排除/插件面板、`gpui-shell` 宿主、托盘、深链接、多语言）。
- **彻底清理无用代码与遗留项（无需任何历史兼容行为）**：移除旧 `apply_legacy_theme`、移除 `appearance-config` 中 4 个 GPUI 无法原生支持的旧 CSS 字段及其校验/i18n/测试，收窄 `bg_size` 仅保留原生支持项，不做旧配置默认色迁移垫片。

### Non-Goals（不在本次范围）
- 不修改 `zerolaunch-rs` 搜索引擎排序逻辑、插件通信协议（`plugin-protocol`）、系统托盘业务菜单项或深链接协议语义。
- 不重写第三方 `gpui-shell` 插件的 JS 脚本内部 UI（仅确保宿主挂载容器、尺寸与主题色协调，以及 `gpui-shell 0.12.0` 兼容）。
- 不新增复杂动画引擎、模糊亚克力/Mica 透明特效或皮肤商店系统。

### Anti-Goals（绝对禁止的「AI 味 UI」反模式）
即使功能全部通过，只要出现以下视觉特征即视为设计失败：
- **禁止翠绿色（`#18a058` 等）以及蓝紫/青绿荧光渐变**。
- **禁止深色模式带蓝偏的 Slate 科技黑**（如 `#0f172a` / `#101216`），必须保持零色偏纯中性石墨灰。
- **禁止在列表选中项或导航选中项上使用半透明彩色染色底块**（如 `rgba(accent, 0.12)`）或**左侧彩色装饰竖条纹**；启动器中应用图标自带丰富色彩，选中行必须使用纯净高对比中性灰。
- **禁止无意义的装饰元素**：彩色发光小圆点、随机淡彩方块图标底、无实际交互意义的装饰性胶囊徽章。
- **禁止「卡片套卡片 / 框套框」笼子感**：设置页表单不得把每个设置组和每个字段都关进带粗阴影的大圆角卡片中，改用字阶、对齐与 `1px` 细横线建立秩序。
- **禁止硬编码按钮像素宽度**（如 `w(px(64.0))`、`w(px(68.0))`）导致多语言文案截断；按钮必须按内容自适应内边距。

---

## 3. 方案对比与决策记录（Approaches）

探索了两个阶段的设计方向：

1. **初版三方案（已否决）**：包含「Raycast × Linear 冷灰荧光绿」「Win11 Fluent 原生蓝」「暖白翡翠绿」。用户明确指出存在明显 AI 味（蓝偏深色底、半透明彩色选区、左竖条纹、卡片套娃与渐变底图），且要求彻底弃用翠绿色。
2. **去 AI 味重构三方案（均在无渐变纯灰底面实测明暗双模）**：
   - **方案 A：纯墨灰阶 × 朱砂红（工业仪器感）— 已选定**
     - 纯零色偏中性灰阶（浅 `#FFFFFF / #F4F4F4`，深 `#181818 / #121212`）+ 克制朱砂红（`#D94826` / `#E55934`）。
     - 选中行采用纯中性灰，朱砂红仅用于光标、开关开启态、主提交按钮与焦点提示；设置页采用无卡片套娃的水平细线清单。
     - **取舍**：风格克制硬朗、久看不腻，对边框对比度、间距精度和字阶拉开要求极高。
   - **方案 B：石墨灰 × 克制钢蓝（经典原生桌面感）**
     - 实色蓝选中行 + 右对齐标签经典桌面表单。耐看但偏传统系统工具气质。
   - **方案 C：暖石纸面 × 焦糖琥珀（温润人文工具感）**
     - 象牙纸感 + 烘焙可可炭 + 焦糖琥珀。阅读柔和，但工具锐度略弱于方案 A。

### 用户已确认的关键产品决策
- **视觉方向**：选定 **方案 A（纯墨灰阶 × 朱砂红）**。
- **配色作用域**：`theme`（跟随系统 / 浅色 / 深色）同步双窗；`appearance-config` 的 14 项自定义配色**仅作用于唤醒搜索窗**，设置窗始终锁定严谨的「纯墨灰阶 × 朱砂红」明暗双模。
- **清理策略**：**无需进行任何兼容行为，无用代码和文件都清理掉**（不做老默认色迁移脚本；直接删除旧 CSS 遗留字段与无用兼容代码）。

---

## 4. 技术约束（Constraints）

- **单进程多窗口与防重入**：`app/src/host.rs` 中所有 Win32 窗口调用必须继续经 `SendForegroundExecutor` 异步投递，绝不在持有 GPUI `App` 可变借用时同步调用会触发 `WndProc` 重入的 Win32 API（现有 `show_settings_window_does_not_reenter_wndproc_synchronously` 测试必须保持通过）。
- **Schema 唯一契约**：设置页表单继续由 `ComponentSchema` + `FieldUiMetadata` 驱动（`app/src/settings/schema.rs`），按 `WidgetHint` 与通用元数据自动排布，不针对某个内置组件写死私有表单布局。
- **全语言覆盖**：新增或清理的 UI 文案键必须同步更新 `crates/zerolaunch-rs/locales/{zh-Hans,zh-Hant,en}.json` 三个语言文件，禁止硬编码裸中文或裸英文。
- **Windows 平台目标**：主平台为 Windows 10/11，兼容 100%–200% DPI 缩放。

---

## 5. 详细设计规格

### 5.1 依赖升级（`gpui-kit` & `gpui-shell` `0.12.0`）

- 修改 `app/Cargo.toml`：
  - `gpui-kit = "0.12.0"`（默认 features：`gpui-pre`, `component`, `assets` 等）。
  - `gpui-shell = { version = "0.12.0", default-features = false, features = ["gpui-pre", "quickjs"] }`（`0.12.0` 中 `gpui-shell` 关闭默认 features 后必须显式启用 `gpui-pre` 以对齐 `gpui-kit` 后端）。
  - `windows` 依赖追加 `"Win32_Graphics_Dwm"` feature，用于调用 `DwmSetWindowAttribute`。
- 适配 `0.9.1 -> 0.12.0` 期间的所有 API 变化，确保工作区零错误编译并通过 clippy 与测试。

---

### 5.2 纯墨灰阶 × 朱砂红设计系统与双层主题架构（`app/src/theme.rs`）

#### 5.2.1 设置窗与全局 `gpui-kit` 固定色板（Monochrome Ink & Vermilion）

| 语义角色 | 浅色 Light | 深色 Dark | 使用约束 |
|---|---|---|---|
| 主表面 `background` | `#FFFFFF` | `#181818` | 设置内容区、弹出层基础面 |
| 次表面 `secondary` / `sidebar` / `tab_bar` | `#F4F4F4` | `#121212` | 设置侧栏、标题栏、表头、脏状态栏 |
| 控件表面 `ctrl` / `popover` | `#FFFFFF` | `#212121` | 输入框底色、下拉弹层、快捷键录制框 |
| 悬停态 `list_hover` / `button_hover` | `#F0F0F2` | `#222222` | 非选中项鼠标悬停 |
| 选中态 `list_active` / `sidebar_accent` | `#EBEBED` | `#282828` | 侧栏当前项、主从列表选中行（**纯中性灰，禁止彩色染色**） |
| 细分隔线 `border` / `sidebar_border` | `#DFDFDF` | `#2B2B2B` | 1px 窗口轮廓、水平列表分隔线、侧栏竖线 |
| 强边框 `input` / `border_strong` | `#C8C8CC` | `#3D3D3D` | 输入框、分段控件、描边按钮边框 |
| 主文字 `foreground` | `#141414` | `#ECECEC` | 标题、正文、选中项文字 |
| 次文字 `muted_foreground` | `#6E6E73` | `#8A8A8E` | 副标题、说明文案、快捷键提示、分组小标 |
| 功能强调色 `primary` / `switch` / `caret` / `ring` | `#D94826` | `#E55934` | **仅限**：输入光标、开启态开关、主保存按钮、焦点环、关键功能激活态 |
| 强调色悬停 / 按下 (`primary_hover` / `primary_active`) | `#C53E1E` / `#AE3519` | `#EC6D4B` / `#CF4D2B` | 固定校准色阶 |
| 强调色前景 `primary_foreground` | `#FFFFFF` | `#FFFFFF` | 主按钮文字 |
| 危险 / 警告 (`danger` / `warning`) | `#C62828` / `#B45309` | `#E5484D` / `#E5933A` | 错误提示、卸载/重置二次确认、安装风险提示 |

#### 5.2.2 几何与排版规范（[设计决策]）
- **圆角**：基础控件 / 输入框 / 按钮 `4px`；列表项 / 侧栏选中项 `5px`；弹出菜单 / 对话区块 `6px`；搜索窗默认 `window_corner_radius = 8px`（仍可在 `appearance-config` 中 `0..24` 自定义）。
- **阴影**：`theme.shadow = false`（GPUI 组件内部不做大面积模糊阴影，依靠精准明度阶梯与 `1px` 发丝线建立清晰层次）。
- **字阶**：
  - 分组小标：`11px` `SEMIBOLD` 次文字色；
  - 辅助注释 / 快捷键 / 表格元数据：`11.5px`–`12px`（快捷键与数值使用 `Consolas`）；
  - 正文 / 设置项标签 / 导航项：`13px`–`13.5px`；
  - 页面主标题：`16px`–`18px` `SEMIBOLD`。

#### 5.2.3 双层主题分离与实时响应（`app/src/theme.rs`）
新增独立模块 `app/src/theme.rs`，彻底删除 `main.rs` 中的 `apply_legacy_theme`：

1. **模式解析**：
   - 读取 `appearance-config.theme`：`"light"` -> `ThemeMode::Light`；`"dark"` -> `ThemeMode::Dark`；`"system"`（或缺失） -> 调用 `WindowsThemeProvider.current_system_theme()`。
2. **第一层：全局 `gpui-kit::Theme`（锁定 Ink & Vermilion，驱动设置窗与通用组件）**：
   - `apply_global_theme(state: &AppState, host: &GpuiHost, cx: &mut App) -> bool`（返回 `is_dark`）；
   - 调用 `Theme::change(mode, None, cx)` + `Theme::update(cx, ...)` 写入 5.2.1 固定的浅色或深色色板；
   - 通过 `GpuiHost` 同步更新搜索窗与设置窗的 Win32 DWM 属性 `DWMWA_USE_IMMERSIVE_DARK_MODE`。
3. **第二层：搜索窗专属 `SearchPalette`（消费 `appearance-config` 14 项自定义配色）**：
   - `SearchPalette::from_config(config: &ConfigManager, is_dark: bool)`：
     - 根据 `is_dark` 选择浅色 7 项（`bg_primary`, `bg_secondary`, `text_primary`, `text_secondary`, `border_color`, `accent_color`, `hover_color`）或深色 7 项（`dark_*`）；
     - 解析 `#RGB` / `#RRGGBB` / `#RRGGBBAA` 及 `rgba(r,g,b,a)`（若非法则回退至对应深/浅 Ink & Vermilion 默认值）；
     - 派生 `list_hover`、`accent_foreground` 等辅助色供 `SearchView` 所有渲染区域使用；
     - **说明（[实现边界决策]）**：`SearchView` 中所有容器背景、边框、主次文字、选中行、底栏、参数/排除面板全部直接使用 `self.palette`；`Input` 控件设置文字色匹配 `palette.text_primary`，光标色优先使用 `gpui-kit 0.12` 支持的实例级覆写，若框架仅读全局 `Theme::caret` 则保持朱砂红光标（绝不为此污染全局 `Theme` 影响设置窗）。
4. **系统主题实时监听与配置热刷新**：
   - `main.rs` 在 `init_kernel` 完成后立即调用首次 `apply_global_theme`，再打开双窗，消除首帧闪烁；
   - 启动 `zerolaunch_platform_windows::start_system_theme_monitor(...)`，回调经 `GpuiHost` 广播 `HostEvent::SystemThemeChanged`；
   - `SearchView` 与 `SettingsView` 收到 `HostEvent::SystemThemeChanged` 或 `HostEvent::ConfigChanged { component_id: "appearance-config", .. }` 后：
     - 在 GPUI 前台重新执行 `apply_global_theme` 并刷新全部窗口（`cx.refresh_windows()`）；
     - `SearchView` 同步重算 `self.palette`、`self.metrics`、占位符文案和背景图缓存。

#### 5.2.4 `appearance-config` 清理与默认值重塑
在 `crates/zerolaunch-rs/src/builtin_plugin/config/appearance_config.rs` 中直接清理并更新（无历史兼容包袱）：
- **更新默认值**：
  - `window_corner_radius`: `8.0`；
  - 浅色 7 项：`bg_primary = "#ffffff"`, `bg_secondary = "#f4f4f4"`, `text_primary = "#141414"`, `text_secondary = "#6e6e73"`, `border_color = "#dfdfdf"`, `accent_color = "#d94826"`, `hover_color = "#ebebed"`；
  - 深色 7 项：`dark_bg_primary = "#181818"`, `dark_bg_secondary = "#121212"`, `dark_text_primary = "#ececec"`, `dark_text_secondary = "#8a8a8e"`, `dark_border_color = "#2b2b2b"`, `dark_accent_color = "#e55934"`, `dark_hover_color = "#282828"`；
- **删除 4 个 GPUI 不原生支持的旧 CSS 字段**（从 `AppearanceSettings`、schema、校验、默认值函数及 3 份 locale 文件一并清理）：
  - `search_bar_placeholder_align`
  - `search_bar_input_follow_align`
  - `bg_position`
  - `bg_repeat`
- **收窄 `bg_size` 选项**：仅保留 GPUI `ObjectFit` 原生可映射的 `cover` / `contain` / `auto`（删除 `"100% auto"` 选项及对应 locale 键）。

---

### 5.3 唤醒搜索窗重设计（`app/src/search/`）

#### 5.3.1 窗口外框与背景图
- 外框：`bg(palette.bg_primary)` + `border_1().border_color(palette.border)` + `rounded(px(metrics.corner_radius))`。
- 背景图：根据当前明暗模式读取 `bg_image`（浅）或 `bg_image_dark`（深，空时回退 `bg_image`），按 `bg_size` 映射为 `ObjectFit::Cover / Contain / None` 并应用 `bg_opacity`，渲染在内容层下方。
- 折叠态：当 `mode == Mode::Search`、查询为空、未开启 `home_enabled`、结果为空且无 `exclude` 面板时，窗口精确收起为**纯单行搜索条高度**（`search_bar_height + 2.0`，无分隔线、无空列表、无底栏）。

#### 5.3.2 顶部输入区（`render_search_bar`）
- 高度 `metrics.search_bar_height`，左右内边距 `16px`，元素垂直居中。
- 仅在 `Mode::InlineParam` 时在左侧显示紧凑等宽触发词标签（`bg(palette.bg_secondary)` + `border_1().border_color(palette.border)` + `rounded(px(4.0))`），日常搜索不放装饰图标或无意义徽章。
- 主 `Input`：`appearance(false)`，应用 `search_bar_font_family`（非空时）与字号 `(search_bar_height * search_bar_font_ratio * 0.55).clamp(15.0, 32.0)`（[设计决策]：默认 `72 * 0.56` 落于约 `22px` 的清晰比例，避免旧 CSS `line-height` 公式在 GPUI 中字体过大），支持 `search_bar_placeholder` 热更新。
- 右侧安静信息位：有错误时显示 `theme.danger` 截断提示；否则当有搜索结果时显示等宽数字计数（`11.5px`、`palette.text_secondary`）。
- 底部 `1px` 贯通细线（仅当下方存在内容区时显示）。

#### 5.3.3 候选结果列表（`render_results` & `render_item`）
- 列表内边距 `p(px(6.0))`，行间距 `2px`，单行圆角 `5px`，左右内边距 `10px`，高度 `metrics.item_height`。
- **选中行**：背景 `palette.hover_color`（默认纯中性灰 `#EBEBED` / `#282828`，绝不用彩色染色底或左竖条）；标题 `FontWeight::SEMIBOLD`；右侧显示安静的等宽 `Enter` 提示（`11px`、`palette.text_secondary`）。
- **非选中行**：背景透明，悬停态柔和过渡；标题 `FontWeight::NORMAL`。
- **副标题与字体**：仅在 `metrics.show_subtitle && !item.subtitle.is_empty()` 时渲染副标题；尊重 `result_item_font_family`、`title_size`、`subtitle_size`、`icon_size`。
- **图标**：真实图标 `ObjectFit::Contain` + `rounded(px(4.0))`；缺失时的占位块使用 `palette.bg_secondary` + `1px` `palette.border` + `palette.text_secondary` 首字母。
- **空状态**：非空查询无结果时居中单行安静提示，窗口收缩为紧凑高度。

#### 5.3.4 子面板与底栏（`render_params` / `render_exclude` / `render_panel` / `render_footer`）
- **参数面板**：顶部目标名称 + `1px` 细线；逐字段清晰标签 + `34px` 输入框（非法字段仅给该输入框加 `danger` 边框）；底部一行紧凑快捷键提示。
- **排除规则面板**：标题 + 3 项平铺单选行（选中态中性灰底 + 右侧勾选符号）+ 关键词输入框（`Contains` 模式）+ 底部提示。
- **计算器 / 翻译 / 第三方插件面板**：计算器采用 muted 表达式 + 大号等宽结果；翻译突出主译文与次级说明；第三方 `gpui-shell` 面板保持干净容器挂载。
- **底栏（`render_footer`）**：`footer_height <= 0` 时隐藏；正常高度遵循 `metrics.footer_height`，背景 `palette.bg_secondary` + `border_t_1().border_color(palette.border)`，应用 `footer_font_family` 与 `footer_font_size`；左侧纯文本 + 等宽快捷键动作列表（当前动作 `palette.text_primary` `SEMIBOLD`，其余 `palette.text_secondary`），右侧「设置 `^,`」文字入口。

---

### 5.4 设置窗口重设计（`app/src/settings/`）

#### 5.4.1 窗口框架与一体化标题栏
- **彻底删除旧版 48px 冗余 `render_header` 栏**。
- 设置窗口采用一体化 34px 客户端标题栏（`WindowDecorations::Client` + `gpui-kit` `TitleBar` / 拖拽区）：
  - 背景 `theme.sidebar`（`#F4F4F4` / `#121212`），底边 `1px` `theme.border`；
  - 左侧简洁标题 `ZeroLaunch-rs · {设置}`（`12px` `SEMIBOLD`），中部仅在 `self.status` 非空时安静显示状态反馈，右侧标准 Windows 最小化 / 最大化 / 关闭控制按钮；
  - 同步在 HWND 上设置 `DWMWA_USE_IMMERSIVE_DARK_MODE`。
  - *（兜底策略，[设计决策]）*：若 `gpui-kit 0.12.0` 的客户端标题栏在 Windows 上存在边缘拖拽缩放异常，则回退为 `WindowDecorations::Server` + `DWMWA_USE_IMMERSIVE_DARK_MODE`（系统深色标题栏），依然保持删除冗余 48px 顶栏。

#### 5.4.2 左侧导航栏（`w(px(196.0))`）
- 背景 `theme.sidebar` + 右侧 `1px` `theme.border`。
- **顶部实时筛选输入框**：`h(px(28.0))` 紧凑输入框，实时按字段标签/说明/key 过滤当前组件设置项，扩展并统一现有 `field_filter` 机制。
- **三组简洁导航**（`h(px(32.0))`、`rounded(px(4.0))`、`13px`）：
  1. 基础：常规、外观、模型、搜索管道
  2. 扩展：插件、插件市场
  3. 系统：AI 助手、调试（开启时）、关于
  - 选中态：纯中性灰 `theme.sidebar_accent` + `theme.foreground` `SEMIBOLD`；未选中态：`theme.muted_foreground`，悬停 `theme.list_hover`。
- **底部三态主题快捷切换条**：
  - 固定在侧栏底部（上方 `1px` `theme.border`），紧凑 3 格分段控件：`系统 | 浅色 | 深色`（激活段反色 `bg(theme.foreground)` + `text_color(theme.background)`）；
  - 点击立即更新并持久化 `appearance-config.theme`（若当前正打开 `appearance-config` 页则同步刷新表单值，避免产生脏状态）。

#### 5.4.3 组件设置页：无卡片套娃的平面细线表单
- 内容区背景 `theme.background`，内部单栏限宽 `max_w(px(820.0))`，内边距 `px(28.0)` `py(px(20.0))`。
- **页头**：多组件分类顶部使用清爽底线页签（当前项 `theme.foreground` `SEMIBOLD` + `2px` 底线压在 `1px` `theme.border` 上）；同行右侧放组件启停 `Switch`、`自动保存` 轻提示与「恢复默认」文字按钮（二次确认态转朱砂红/危险色）；下方一行 `12.5px` 组件简介。不再永久渲染灰掉的保存/放弃按钮行。
- **底部脏状态操作条**：仅在 `!immediate && self.is_dirty()` 时吸附在内容区底部（`bg(theme.secondary)` + `border_t_1`），左侧「有未保存的更改」，右侧「放弃（描边）」+「保存（朱砂红主按钮）」。
- **无框分组头**：`mt(px(24.0))` + `11px` `SEMIBOLD` `theme.muted_foreground` + 底部 `1px` `theme.border`。
- **智能两类字段行**：
  1. **左右水平对齐行**（`Toggle`、`Number`、`Color`、`Hotkey`、`Font`、选项 ≤ 4 的 `Select`、单行 `Text`）：左栏 `flex_1` 放 `13px MEDIUM` 标签 + **允许换行的 `12px` 说明** + 可选 `note`；右栏放紧凑控件（`Switch`、无间隙一体化边框分段控件、`w(px(110))` 等宽数字框、`w(px(136))` 十六进制色值 + `24x24` 带边框色块、紧凑等宽热键录制框、`w(px(220))` 字体下拉、`w(px(240))` 文本框）。
  2. **上下宽幅行**（`Textarea`、`Path`、`Image`、选项 > 4 的 `Select`、`MultiSelect`、`List`、`Tags`、`Table`、`Cards`、`MasterDetail`、`SearchTable`）：顶部标签与说明，下方全宽编辑区；多选项选中态采用高对比反色（`theme.foreground` / `theme.background`），数组表格与主从编辑器统一 `1px` 细线框架与纯中性灰选区。

#### 5.4.4 其余 6 个功能页的统一重设计
- **搜索管道**：可折叠紧凑细线流程条（`01`–`08` 等宽编号，无彩色圆徽章）+ 底线分组页签 + 简洁 `1px` 边框主从面板（列表项去彩色图标方块，纯中性灰选中态）。
- **插件管理**：去除所有固定按钮宽（`w(px(60/68/132))`），改用自适应内边距按钮 + 细线表格 + 克制纯文本状态指示 + 等宽日志抽屉。
- **插件市场**：细线分隔仓库列表（去逐条外框卡片）+ 顶部 `theme.warning` 细线风险确认条。
- **关于**：简洁印刷风头部 + 与设置页一致的水平细线更新/日志导出行 + 元数据与链接组。
- **AI 助手**：全高弹性布局（`h_full()`），消息独立滚动、提问输入栏固定在底部；用户气泡 `theme.secondary`，助手回复 `theme.background` + `1px` 细边框，引用跳转按钮简洁清晰。
- **调试检查器**：紧凑等宽指标与细线表格，完整适配深浅色。

---

## 6. 留给实现阶段决定的细节（Left to the Builder）

- `gpui-kit 0.12.0` 与 `gpui-shell 0.12.0` 的具体编译期 API 迁移细节。
- 唤醒窗自定义 `accent_color` 的辅助对比度/悬停色推导算法。
- `gpui_kit::component::IconName` 具体图标映射。
- 自动化单元测试（主题解析、颜色解析、高度计算、筛选逻辑）与真实窗口明暗双模逐页截图验证。
