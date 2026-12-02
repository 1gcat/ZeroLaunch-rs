# ZeroLaunch GPUI 0.12 Upgrade, Theming & UI/UX Redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Upgrade `gpui-kit` and `gpui-shell` from `0.9.1` to `0.12.0`, implement a dual-layer reactive Light/Dark/System theme system (with Win32 DWM dark mode & OS theme monitoring), clean obsolete CSS-era appearance config fields, and redesign both the wake-up launcher window and all settings window views in the **Monochrome Ink & Vermilion** desktop aesthetic.

**Architecture:** `app/src/theme.rs` establishes two strictly separated visual layers: (1) a fixed Light/Dark **Monochrome Ink & Vermilion** global `gpui-kit::Theme` that governs the Settings window and shared GPUI components, and (2) an independent `SearchPalette` resolved from `appearance-config`'s 14 light/dark color fields exclusively for `SearchView`. Both layers react instantaneously to `appearance-config` updates and Windows registry theme change events (`start_system_theme_monitor` → `HostEvent::SystemThemeChanged`), while `GpuiHost` asynchronously syncs Win32 `DWMWA_USE_IMMERSIVE_DARK_MODE` on both HWNDs. Settings rendering is decomposed into `render.rs` (window chrome, sidebar, borderless horizontal-rule schema form) and `pages.rs` (Pipeline, Plugins, Market, About, AI Assistant, Debug).

**Tech Stack:** Rust 2021 workspace, `gpui-kit 0.12.0` (`gpui-pre`), `gpui-shell 0.12.0` (`gpui-pre`, `quickjs`), `windows 0.62.2` (`Win32_Graphics_Dwm`), `zerolaunch-platform-windows` (`WindowsThemeProvider`, `start_system_theme_monitor`), `tokio`, `serde_json`.

**Spec:** [docs/superpowers/specs/2026-12-02-gpui-redesign-and-theming-design.md](../../specs/2026-12-02-gpui-redesign-and-theming-design.md)

## Global Constraints

- **Dependencies:** `gpui-kit = "0.12.0"`; `gpui-shell = { version = "0.12.0", default-features = false, features = ["gpui-pre", "quickjs"] }`; `windows` adds `"Win32_Graphics_Dwm"`.
- **Zero backward-compatibility shims:** Delete `apply_legacy_theme`, remove the 4 dead CSS-era appearance fields (`search_bar_placeholder_align`, `search_bar_input_follow_align`, `bg_position`, `bg_repeat`) and `"100% auto"` from `bg_size` along with their validations and locale keys; add no legacy-default color migration code.
- **Strict dual-layer theme boundary:** `theme` (`"system" | "light" | "dark"`) applies to both windows; `appearance-config`'s 14 custom color fields apply **only** to the launcher (`SearchView` via `SearchPalette`). Global `gpui-kit::Theme` (Settings window) stays locked to **Monochrome Ink & Vermilion**:
  - Light: `background #FFFFFF`, `secondary/sidebar #F4F4F4`, `ctrl/popover #FFFFFF`, `list_hover #F0F0F2`, `list_active/sidebar_accent #EBEBED`, `border #DFDFDF`, `input #C8C8CC`, `foreground #141414`, `muted_foreground #6E6E73`, `primary/switch/caret/ring #D94826` (`hover #C53E1E`, `active #AE3519`, `fg #FFFFFF`), `danger #C62828`, `warning #B45309`.
  - Dark: `background #181818`, `secondary/sidebar #121212`, `ctrl/popover #212121`, `list_hover #222222`, `list_active/sidebar_accent #282828`, `border #2B2B2B`, `input #3D3D3D`, `foreground #ECECEC`, `muted_foreground #8A8A8E`, `primary/switch/caret/ring #E55934` (`hover #EC6D4B`, `active #CF4D2B`, `fg #FFFFFF`), `danger #E5484D`, `warning #E5933A`.
- **Anti-AI-slop rules:** Zero emerald green (`#18a058`), zero indigo/violet/cyan gradients, zero blue-tinted Slate dark mode, zero translucent accent selection fills (`rgba(accent, ...)`), zero left-edge vertical colored stripes, zero decorative glowing dots or pastel icon squares, zero nested bordered card cages around setting rows, zero hardcoded button widths (`w(px(64.0))`, etc.), `theme.shadow = false`, tight desktop radii (`4px` controls, `5px` rows, `6px` popovers, `8px` default launcher corner radius).
- **Concurrency & Reentrancy:** All Win32 HWND calls in `GpuiHost` MUST dispatch through `run_on_foreground`; never call synchronous Win32 window APIs while GPUI `App` is mutably borrowed.
- **i18n completeness:** No bare hardcoded UI strings; every added or removed locale key MUST stay synchronized across `crates/zerolaunch-rs/locales/{zh-Hans,zh-Hant,en}.json`.

## Review Focus

1. **Malformed or legacy CSS color strings in `appearance-config`** (e.g., `rgba(0,0,0,0.04)`, `#fff`, empty string, garbage text): `parse_css_color` must parse valid `#RGB`/`#RRGGBB`/`#RRGGBBAA`/`rgb(...)`/`rgba(...)` safely and fall back to the active Ink & Vermilion default without panicking or yielding invisible text. *(Pinned by Task 3 tests)*
2. **Sidebar theme quick-switch while editing `appearance-config`**: Clicking `系统 | 浅色 | 深色` in the sidebar must persist `appearance-config.theme` and sync `draft["theme"]` + `saved["theme"]` without clobbering other unsaved edits in `draft` or leaving a clean page falsely dirty. *(Pinned by Task 5 tests)*
3. **Boundary layout metrics in `SearchView`** (`footer_height == 0`, empty query with `home_enabled == false`, non-empty query with 0 results, `show_subtitle == false`): Window height calculation must collapse cleanly to `search_bar_height + 2.0` on idle empty search, omit footer height when `footer_height == 0`, and never clip rows. *(Pinned by Task 4 tests)*
4. **Win32 DWM dark mode reentrancy**: Calling `GpuiHost::sync_window_dark_mode` while `App` is mutably borrowed must queue asynchronously onto `SendForegroundExecutor` and never invoke synchronous WndProc messages during the borrow. *(Pinned by Task 1 tests)*
5. **Locale key parity after cleanup & additions**: All 3 locale files (`zh-Hans.json`, `zh-Hant.json`, `en.json`) must contain every new UI key and zero references to the 4 removed CSS-era fields or `width100`. *(Pinned by Task 2 tests)*

---

## File Structure

| File | Action | Responsibility |
|---|---|---|
| `app/Cargo.toml` | Modify | Upgrade `gpui-kit` & `gpui-shell` to `0.12.0` (`gpui-pre`), add `Win32_Graphics_Dwm` feature |
| `app/src/platform.rs` | Modify | Add `set_window_dark_mode(hwnd, dark)` via `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)` |
| `app/src/host.rs` | Modify | Add `HostEvent::SystemThemeChanged`, `notify_system_theme_changed()`, `sync_window_dark_mode(dark)` |
| `app/src/theme.rs` | Create | Fixed Ink & Vermilion global theme (`apply_global_theme`), CSS color parser, `SearchPalette` for launcher |
| `app/src/main.rs` | Modify | Remove `apply_legacy_theme`, wire `theme::apply_global_theme` after `init_kernel`, start `start_system_theme_monitor`, configure client-decorated Settings window |
| `crates/zerolaunch-rs/src/builtin_plugin/config/appearance_config.rs` | Modify | Update color & corner radius defaults to Ink & Vermilion (`8.0`), delete 4 dead CSS fields and `"100% auto"` option + unit tests |
| `crates/zerolaunch-rs/locales/{zh-Hans,zh-Hant,en}.json` | Modify | Delete obsolete CSS appearance keys; add sidebar filter, theme quick-switcher, and dirty-bar keys |
| `app/src/search/view.rs` | Modify | Expand `Metrics` (fonts, `show_subtitle`, `bg_size`, `bg_opacity`), hold `SearchPalette` & bg image cache, react to theme/config events, extract testable `compute_window_height` |
| `app/src/search/render.rs` | Modify | Monochrome Ink & Vermilion launcher UI driven by `SearchPalette` & `Metrics` (bg image layer, inline trigger pill, neutral selection, refined sub-panels & footer) |
| `app/src/settings/view.rs` | Modify | Add sidebar filter input & `matches_field_filter`, sidebar theme switcher (`current_theme_mode`, `set_theme_mode`), theme event refresh, window control helpers |
| `app/src/settings/render.rs` | Modify | Integrated 34px custom titlebar, 196px rule-based sidebar with filter & theme switcher, borderless horizontal-rule schema form, sticky dirty bar |
| `app/src/settings/pages.rs` | Create | Redesigned secondary pages (`render_pipeline`, `render_plugins`, `render_plugin_settings`, `render_market`, `render_about`, `render_assistant`, `render_debug`) |
| `app/src/settings/mod.rs` | Modify | Register `mod pages;` |

---

### Task 1: Upgrade `gpui-kit` & `gpui-shell` to `0.12.0` + Win32 DWM Dark Mode Hook

**Files:**
- Modify: `app/Cargo.toml:14-35`
- Modify: `app/src/platform.rs`
- Modify: `app/src/host.rs`
- Modify: any `app/src/**/*.rs` files affected by `0.9.1 -> 0.12.0` API breaking changes

**Interfaces:**
- Produces:
  - `platform::set_window_dark_mode(hwnd: isize, dark: bool)`
  - `HostEvent::SystemThemeChanged`
  - `GpuiHost::notify_system_theme_changed(&self)`
  - `GpuiHost::sync_window_dark_mode(&self, dark: bool)`

- [ ] **Step 1: Update `app/Cargo.toml` dependencies to `0.12.0` and enable `Win32_Graphics_Dwm`**

In `app/Cargo.toml`:
- `gpui-kit = "0.12.0"`
- `gpui-shell = { version = "0.12.0", default-features = false, features = ["gpui-pre", "quickjs"] }`
- Add `"Win32_Graphics_Dwm"` to `windows.features`.

- [ ] **Step 2: Run workspace check and migrate any `0.9.1 -> 0.12.0` compile errors**

Run: `cargo check --workspace --all-targets`
Fix any breaking API changes surfaced by the compiler in `app/src/` (e.g. `gpui-kit`, `gpui-component`, `gpui-shell` method signatures or imports).
Expected: `cargo check --workspace --all-targets` exits 0 with zero errors.

- [ ] **Step 3: Write failing tests for `HostEvent::SystemThemeChanged` and asynchronous `sync_window_dark_mode`**

In `app/src/host.rs` inside `#[cfg(test)] mod tests`:
```rust
#[test]
fn sync_window_dark_mode_queues_on_foreground_and_broadcasts_theme_event() {
    let dispatcher = QueueDispatcher::new();
    let foreground = ForegroundExecutor::new(dispatcher.clone()).to_send();
    let (command_tx, _command_rx) = mpsc::unbounded_channel();
    let host = GpuiHost::new(command_tx, foreground);
    let mut events = host.subscribe();

    host.notify_system_theme_changed();
    assert!(matches!(events.try_recv(), Ok(HostEvent::SystemThemeChanged)));

    let probe = Box::new(ProbeWindowState {
        app: RefCell::new(()),
        borrow_conflicts: AtomicUsize::new(0),
        clean_messages: AtomicUsize::new(0),
    });
    let hwnd = create_probe_window(&probe);
    host.attach_settings(hwnd.0 as isize);
    {
        let _app_borrow = probe.app.borrow_mut();
        host.sync_window_dark_mode(true);
    }
    assert_eq!(probe.borrow_conflicts.load(Ordering::Relaxed), 0);
    dispatcher.drain_main_thread();
    assert_eq!(probe.borrow_conflicts.load(Ordering::Relaxed), 0);

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
    }
}
```

- [ ] **Step 4: Run test to verify it fails**

Run: `cargo test -p zerolaunch-gpui sync_window_dark_mode_queues_on_foreground_and_broadcasts_theme_event`
Expected: FAIL (missing `SystemThemeChanged`, `notify_system_theme_changed`, `sync_window_dark_mode`).

- [ ] **Step 5: Implement `platform::set_window_dark_mode` and `GpuiHost` theme hooks**

- In `app/src/platform.rs`, add `pub fn set_window_dark_mode(hwnd: isize, dark: bool)`:
  - Early return if `hwnd == 0`.
  - Call `DwmSetWindowAttribute(HWND(hwnd as *mut _), DWMWA_USE_IMMERSIVE_DARK_MODE, &BOOL::from(dark) as *const BOOL as *const c_void, size_of::<BOOL>() as u32)` (ignoring error cleanly on older Windows builds).
- In `app/src/host.rs`:
  - Add `HostEvent::SystemThemeChanged` variant (and add no-op match arms in `search/view.rs` & `settings/view.rs` until Task 4/5 wire full handling).
  - Track `dark_mode: Arc<AtomicBool>` on `GpuiHost` so `attach()` and `attach_settings()` also apply the current dark mode once HWNDs are bound.
  - Implement `pub fn notify_system_theme_changed(&self)` publishing `HostEvent::SystemThemeChanged`.
  - Implement `pub fn sync_window_dark_mode(&self, dark: bool)` storing `dark` and dispatching `platform::set_window_dark_mode` for both `hwnd` and `settings_hwnd` via `self.run_on_foreground(...)`.

- [ ] **Step 6: Verify tests and clippy pass**

Run: `cargo test -p zerolaunch-gpui && cargo clippy -p zerolaunch-gpui --all-targets`
Expected: All tests PASS, clippy passes cleanly.

- [ ] **Step 7: Commit Task 1**

```bash
git add Cargo.lock app/Cargo.toml app/src/
git commit -m "chore(gpui): 升级 gpui-kit 与 gpui-shell 至 0.12.0 并接入 Win32 DWM 深色模式钩子"
```

---

### Task 2: Clean Obsolete CSS Appearance Config & Update Defaults and Locales

**Files:**
- Modify: `crates/zerolaunch-rs/src/builtin_plugin/config/appearance_config.rs`
- Modify: `crates/zerolaunch-rs/locales/zh-Hans.json`
- Modify: `crates/zerolaunch-rs/locales/zh-Hant.json`
- Modify: `crates/zerolaunch-rs/locales/en.json`

**Interfaces:**
- Produces:
  - Updated `AppearanceSettings::default()` with Monochrome Ink & Vermilion light/dark defaults and `window_corner_radius = 8.0`.
  - Schema & validation without `search_bar_placeholder_align`, `search_bar_input_follow_align`, `bg_position`, `bg_repeat`, or `bg_size: "100% auto"`.
  - Synchronized i18n keys across `zh-Hans`, `zh-Hant`, `en`:
    - `settings.filterPlaceholder` (`"筛选设置…"` / `"篩選設定…"` / `"Filter settings…"`)
    - `settings.unsavedIndicator` (`"有未保存的更改"` / `"有未儲存的變更"` / `"Unsaved changes"`)
    - `settings.themeShort.system` (`"系统"` / `"系統"` / `"System"`)
    - `settings.themeShort.light` (`"浅色"` / `"淺色"` / `"Light"`)
    - `settings.themeShort.dark` (`"深色"` / `"深色"` / `"Dark"`)
    - `settings.sidebar.groupCore` (`"基础"` / `"基礎"` / `"Core"`)
    - `settings.sidebar.groupExtensions` (`"扩展"` / `"擴充"` / `"Extensions"`)
    - `settings.sidebar.groupSystem` (`"系统"` / `"系統"` / `"System"`)

- [ ] **Step 1: Write failing unit tests in `appearance_config.rs`**

Add `#[cfg(test)] mod tests` at bottom of `crates/zerolaunch-rs/src/builtin_plugin/config/appearance_config.rs`:
- `defaults_use_monochrome_ink_and_vermilion_palette`: assert `window_corner_radius == 8.0`, light defaults (`#ffffff`, `#f4f4f4`, `#141414`, `#6e6e73`, `#dfdfdf`, `#d94826`, `#ebebed`), dark defaults (`#181818`, `#121212`, `#ececec`, `#8a8a8e`, `#2b2b2b`, `#e55934`, `#282828`).
- `schema_excludes_removed_css_fields_and_width100`: assert none of `search_bar_placeholder_align`, `search_bar_input_follow_align`, `bg_position`, `bg_repeat` appear in `AppearanceConfigComponent::new().setting_schema()`; assert `bg_size` options are strictly `["cover", "contain", "auto"]`.
- `validation_rejects_removed_bg_size_option`: assert `validate_settings(&json!({"bg_size": "100% auto"})).await.is_err()` and `"cover"` / `"contain"` / `"auto"` succeed.
- `locale_files_have_new_settings_keys_and_no_removed_appearance_keys`: parse `locales/{zh-Hans,zh-Hant,en}.json`, assert all 8 new keys exist and are non-empty strings, and assert none of the 4 removed field keys or `options.bg_size.width100` exist in any locale file.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p zerolaunch-rs appearance_config::tests`
Expected: FAIL on old defaults, legacy schema fields, and missing locale keys.

- [ ] **Step 3: Update `appearance_config.rs` defaults, struct, schema, and validation**

In `crates/zerolaunch-rs/src/builtin_plugin/config/appearance_config.rs`:
- Update `default_window_corner_radius` -> `8.0`, and all 14 `default_*` / `default_dark_*` color functions + their schema `.default(...)` calls to the exact Ink & Vermilion hex values from Global Constraints.
- Remove `search_bar_placeholder_align`, `search_bar_input_follow_align`, `bg_position`, `bg_repeat` from defaults, `AppearanceSettings`, `Default`, `setting_schema()`, and `validate_settings()`.
- Remove `"100% auto"` from `bg_size` options and `bg_size_opts` validation.

- [ ] **Step 4: Update all 3 locale JSON files**

In `crates/zerolaunch-rs/locales/{zh-Hans,zh-Hant,en}.json`:
- Remove `components.appearance-config.options.{search_bar_placeholder_align,bg_position,bg_repeat}`, `components.appearance-config.options.bg_size.width100`, and `components.appearance-config.fields.{search_bar_placeholder_align,search_bar_input_follow_align,bg_position,bg_repeat}`.
- Add the 8 new `settings.*` keys listed in Interfaces above to all 3 locale files.

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p zerolaunch-rs appearance_config::tests`
Expected: All 4 tests PASS.

- [ ] **Step 6: Commit Task 2**

```bash
git add crates/zerolaunch-rs/src/builtin_plugin/config/appearance_config.rs crates/zerolaunch-rs/locales/
git commit -m "refactor(config): 更新外观默认配色为纯墨朱砂红并清理旧版 CSS 遗留项"
```

---

### Task 3: Dual-Layer Reactive Theme Engine (`app/src/theme.rs`) & System Monitor Wiring

**Files:**
- Create: `app/src/theme.rs`
- Modify: `app/src/main.rs`

**Interfaces:**
- Consumes:
  - `GpuiHost::sync_window_dark_mode(&self, dark: bool)` (Task 1)
  - `GpuiHost::notify_system_theme_changed(&self)` (Task 1)
  - `zerolaunch_platform_windows::{WindowsThemeProvider, start_system_theme_monitor}`
  - Updated `appearance-config` fields (Task 2)
- Produces:
  - `pub struct SearchPalette { pub bg_primary: Hsla, pub bg_secondary: Hsla, pub text_primary: Hsla, pub text_secondary: Hsla, pub border: Hsla, pub accent: Hsla, pub accent_foreground: Hsla, pub hover_bg: Hsla, pub row_hover: Hsla, pub danger: Hsla }`
  - `pub fn parse_css_color(text: &str) -> Option<Hsla>`
  - `pub fn resolve_is_dark(mode: &str, system_is_dark: impl FnOnce() -> bool) -> bool`
  - `pub fn contrast_foreground(bg: Hsla) -> Hsla`
  - `impl SearchPalette { pub fn defaults(is_dark: bool) -> Self; pub fn from_config(config: &ConfigManager, is_dark: bool) -> Self; }`
  - `pub fn resolve_current_is_dark(state: &AppState) -> bool`
  - `pub fn apply_global_theme(state: &AppState, host: &GpuiHost, cx: &mut App) -> bool`

- [ ] **Step 1: Write `app/src/theme.rs` with failing unit tests first**

Create `app/src/theme.rs` containing stub signatures and `#[cfg(test)] mod tests`:
- `parse_css_color_supports_hex_rgb_and_rgba`: verify `#fff`, `#d94826`, `#181818cc`, `rgb(20, 20, 20)`, `rgba(0, 0, 0, 0.04)`, `rgba(255, 255, 255, 0.06)`, and verify `""`, `"invalid"`, `"#12345"` return `None`.
- `resolve_is_dark_handles_all_modes`: verify `"dark"` -> `true` (ignores system), `"light"` -> `false` (ignores system), `"system"` and unknown strings delegate to `system_is_dark`.
- `search_palette_uses_ink_defaults_and_falls_back_on_invalid_config`: verify `SearchPalette::defaults(false)` matches `#FFFFFF / #F4F4F4 / #141414 / #6E6E73 / #DFDFDF / #D94826 / #EBEBED`, `SearchPalette::defaults(true)` matches `#181818 / #121212 / #ECECEC / #8A8A8E / #2B2B2B / #E55934 / #282828`, and invalid hex in config safely falls back to defaults.
- `contrast_foreground_picks_readable_text_color`: verify dark vermilion (`#D94826`) returns white and bright yellow (`#FFEE58`) returns dark ink.

Add `mod theme;` in `app/src/main.rs`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p zerolaunch-gpui theme::tests`
Expected: FAIL (unimplemented stubs).

- [ ] **Step 3: Implement `app/src/theme.rs` completely**

- Implement `parse_css_color` (trim, handle `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(...)`, `rgba(...)`, clamp channels).
- Implement `contrast_foreground` using relative luminance (`0.2126 R + 0.7152 G + 0.0722 B`).
- Implement `SearchPalette::defaults(is_dark)` and `SearchPalette::from_config(config, is_dark)` (reading light 7 keys when `!is_dark` and `dark_*` 7 keys when `is_dark`; deriving `row_hover` subtly between `bg_primary` and `hover_bg`, and `accent_foreground` via `contrast_foreground`).
- Implement `apply_global_theme(state, host, cx)`:
  - Resolve `is_dark` via `resolve_current_is_dark(state)` (using `WindowsThemeProvider.current_system_theme()` for `"system"`).
  - Call `Theme::change(if is_dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx)`.
  - Call `Theme::update(cx, |theme| ...)` setting `font_size = px(13.5)`, `radius = px(4.)`, `radius_lg = px(6.)`, `window_radius = px(8.)`, `shadow = false`, and EVERY color slot (`background`, `foreground`, `border`, `input`, `muted`, `muted_foreground`, `secondary`, `secondary_foreground`, `primary`, `primary_hover`, `primary_active`, `primary_foreground`, `button*`, `accent`, `accent_foreground`, `list*`, `sidebar*`, `tab*`, `ring`, `caret`, `switch`, `switch_thumb`, `selection`, `scrollbar*`, `popover*`, `group_box*`, `danger`, `warning`) strictly to the Global Constraints Ink & Vermilion palette.
  - Call `host.sync_window_dark_mode(is_dark)` and return `is_dark`.

- [ ] **Step 4: Wire `theme::apply_global_theme` and `start_system_theme_monitor` into `app/src/main.rs`**

In `app/src/main.rs`:
- Delete `apply_legacy_theme` completely.
- After `init_kernel(&state, path_resolver);`, call `theme::apply_global_theme(&state, &host, cx);` so both windows open with the exact resolved theme on frame 1.
- Start OS theme watcher right after `init_kernel`:
  ```rust
  let host_for_theme = host.clone();
  zerolaunch_platform_windows::start_system_theme_monitor(move |_system_theme| {
      host_for_theme.notify_system_theme_changed();
  });
  ```

- [ ] **Step 5: Run tests and clippy**

Run: `cargo test -p zerolaunch-gpui && cargo clippy -p zerolaunch-gpui --all-targets`
Expected: All tests PASS, zero warnings.

- [ ] **Step 6: Commit Task 3**

```bash
git add app/src/theme.rs app/src/main.rs
git commit -m "feat(gpui): 实现纯墨朱砂红双层响应式主题引擎并接入系统主题监听"
```

---

### Task 4: Redesign Wake-up Launcher Window (`app/src/search/`)

**Files:**
- Modify: `app/src/search/view.rs`
- Modify: `app/src/search/render.rs`

**Interfaces:**
- Consumes:
  - `theme::{SearchPalette, apply_global_theme, resolve_current_is_dark}` (Task 3)
  - `HostEvent::SystemThemeChanged` (Task 1)
- Produces:
  - Pure testable layout function `pub(super) fn compute_window_height(mode: Mode, metrics: &Metrics, result_count: usize, query_empty: bool, home_enabled: bool, has_exclude: bool, param_fields: usize) -> f32`
  - Extended `Metrics::from_config(config: &ConfigManager) -> Self` (including `search_bar_font_size`, `search_bar_font_family`, `result_item_font_family`, `footer_font_size`, `footer_font_family`, `show_subtitle`, `bg_size: ObjectFit`, `bg_opacity: f32`, `bg_image_light: String`, `bg_image_dark: String`).

- [ ] **Step 1: Write failing unit tests in `app/src/search/view.rs`**

Add `#[cfg(test)] mod tests` to `app/src/search/view.rs`:
- `metrics_computes_clamped_search_font_and_bg_fit`: verify default `72.0 * 0.56 * 0.55` yields `~22.176px` (`(21.5..=23.0)`), extreme low/high ratios clamp to `[15.0, 32.0]`, and `bg_size` maps `"cover" -> ObjectFit::Cover`, `"contain" -> ObjectFit::Contain`, `"auto" -> ObjectFit::None`.
- `window_height_collapses_on_idle_empty_query`: verify `Mode::Search` with `result_count = 0`, `query_empty = true`, `home_enabled = false`, `has_exclude = false` returns exactly `metrics.search_bar_height + 2.0`.
- `window_height_omits_footer_when_footer_height_zero`: verify `footer_height = 0.0` with `result_count = 3` equals `2.0 + search_bar_height + 1.0 + 12.0 + 3 * (item_height + 2.0)` with zero footer contribution.
- `window_height_shows_compact_empty_state_for_unmatched_query`: verify `Mode::Search` with `result_count = 0`, `query_empty = false` includes compact empty state height (`72.0`) + footer when `footer_height > 0`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p zerolaunch-gpui search::view::tests`
Expected: FAIL (missing `compute_window_height` and new `Metrics` fields).

- [ ] **Step 3: Implement `Metrics`, `compute_window_height`, `SearchPalette` state, bg image loader, and theme reactivity in `app/src/search/view.rs`**

In `app/src/search/view.rs`:
- Extend `Metrics` and `Metrics::from_config` with all active `appearance-config` layout/font/image fields (`show_subtitle`, `search_bar_font_size`, `search_bar_font_family`, `result_item_font_family`, `footer_font_size = (footer_height * footer_font_ratio).clamp(10.0, 14.0)`, `footer_font_family`, `bg_size`, `bg_opacity`, `bg_image_light`, `bg_image_dark`).
- Add `palette: SearchPalette`, `is_dark: bool`, `bg_image: Option<Arc<Image>>`, `bg_image_source: String` to `SearchView`.
- Implement `sync_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>)`:
  - Calls `theme::apply_global_theme(&self.state, &self.host, cx)` -> updates `self.is_dark`;
  - Rebuilds `self.metrics` & `self.palette = SearchPalette::from_config(&config, self.is_dark)`;
  - Updates `self.input` placeholder when `search_bar_placeholder` changed;
  - Triggers async `load_bg_image` via `core.resource_get(&id)` (or `decode_icon` for `data:` URL) when active light/dark `bg_image` source changes (clears when empty);
  - Calls `self.resize(window)` and `cx.refresh_windows()`.
- Wire `HostEvent::SystemThemeChanged` and `HostEvent::ConfigChanged { component_id: "appearance-config", .. }` to call `self.sync_appearance(window, cx)`.
- Implement `compute_window_height` and use it in `self.resize(window)`.

- [ ] **Step 4: Redesign `app/src/search/render.rs` in Monochrome Ink & Vermilion**

Implement every detail from Spec §5.3 using `self.palette` and `self.metrics`:
- Root container: `relative()`, `bg(palette.bg_primary)`, `text_color(palette.text_primary)`, `border_1().border_color(palette.border)`, `rounded(px(metrics.corner_radius))`, optional absolute background image layer (`opacity(metrics.bg_opacity)`, `object_fit(metrics.bg_size)`) behind the flex column.
- `render_search_bar`: `h(px(metrics.search_bar_height))`, `px(px(16.0))`, optional `InlineParam` monospace trigger pill (`bg(palette.bg_secondary)`, `border_1().border_color(palette.border)`, `rounded(px(4.0))`), borderless `Input` with `metrics.search_bar_font_size` & optional `search_bar_font_family`, right-side error (`palette.danger`) or quiet monospace result count (`palette.text_secondary`), bottom `1px` `palette.border` hairline only when body is visible.
- `render_results` & `render_item`: omit body completely when collapsed idle empty search; compact `p(px(6.0))` list with `gap(px(2.0))`; selected row `bg(palette.hover_bg)` (pure neutral, NO colored tint, NO left stripe) + `FontWeight::SEMIBOLD` title + right monospace `Enter`; unselected row hover `palette.row_hover`; honor `metrics.show_subtitle` and `metrics.result_item_font_family`; neutral fallback monogram icon (`bg(palette.bg_secondary)`, `border_1().border_color(palette.border)`).
- `render_params`, `render_exclude`, `render_panel` (calculator / translator / third-party): disciplined monochrome surfaces, `1px` hairlines, clean `34px` inputs, per-field danger border on invalid param, flat radio rows with right check mark in `render_exclude`, bold tabular monospace result in calculator.
- `render_footer`: hidden when `metrics.footer_height <= 0.0` or collapsed; `bg(palette.bg_secondary)`, `border_t_1().border_color(palette.border)`, `px(px(14.0))`, plain text + monospace shortcut actions (selected action `palette.text_primary` `SEMIBOLD`, others `palette.text_secondary`), right-side clickable Settings (`^,`).

- [ ] **Step 5: Run tests and clippy**

Run: `cargo test -p zerolaunch-gpui && cargo clippy -p zerolaunch-gpui --all-targets`
Expected: All tests PASS, zero warnings.

- [ ] **Step 6: Commit Task 4**

```bash
git add app/src/search/view.rs app/src/search/render.rs
git commit -m "feat(gpui): 按纯墨灰阶与朱砂红重设计唤醒搜索窗并完整消费外观配置"
```

---

### Task 5: Redesign Settings Chrome, Sidebar, Theme Switcher & Borderless Schema Form

**Files:**
- Modify: `app/src/main.rs` (`open_settings_window`)
- Modify: `app/src/settings/view.rs`
- Modify: `app/src/settings/render.rs`

**Interfaces:**
- Consumes:
  - `theme::apply_global_theme` (Task 3)
  - `HostEvent::SystemThemeChanged` (Task 1)
  - New `settings.*` locale keys (Task 2)
- Produces:
  - `SettingsView::filter_input(&self) -> &Entity<InputState>`
  - `SettingsView::filter_query(&self) -> &str`
  - `SettingsView::clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>)`
  - `SettingsView::current_theme_mode(&self) -> String`
  - `SettingsView::set_theme_mode(&mut self, mode: &str, window: &mut Window, cx: &mut Context<Self>)`
  - Pure testable helpers:
    - `pub(super) fn matches_field_filter(query: &str, key: &str, label: &str, description: &str) -> bool`
    - `pub(super) fn is_inline_row_widget(widget: &WidgetHint, option_count: usize) -> bool`
    - `pub(super) fn sync_theme_field_in_buffers(selected_component: Option<&str>, draft: &mut Value, saved: &mut Value, mode: &str) -> bool` (updates `draft["theme"]` and `saved["theme"]` when viewing `appearance-config` and returns recomputed `dirty = draft != saved`, preserving other unsaved edits!).

- [ ] **Step 1: Write failing unit tests in `app/src/settings/view.rs`**

Add unit tests in `app/src/settings/view.rs`:
- `matches_field_filter_matches_key_label_and_description_case_insensitively`: verify empty query matches all, `"theme"` matches key, `"外观"` matches label, `"Windows"` matches description case-insensitively, unmatched query returns `false`.
- `is_inline_row_widget_splits_compact_and_wide_controls`: verify `Toggle`, `Number`, `Color`, `Hotkey`, `Font`, `Text`, and `Select` with `option_count <= 4` return `true`; `Textarea`, `Path`, `Image`, `MultiSelect`, `List`, `Tags`, `Table`, `Cards`, `MasterDetail`, `SearchTable`, and `Select` with `option_count > 4` return `false`.
- `sync_theme_field_preserves_unsaved_edits_and_keeps_clean_state_clean`:
  - Case 1 (clean `appearance-config`): switching `"system"` -> `"dark"` updates both `draft["theme"]` and `saved["theme"]`, returning `dirty == false`.
  - Case 2 (dirty `appearance-config` with modified `window_width: 900.0`): switching theme updates `draft["theme"]` and `saved["theme"]` to `"dark"`, preserves `draft["window_width"] == 900.0`, and returns `dirty == true`.
  - Case 3 (viewing another component like `hotkey-config`): leaves `draft` and `saved` untouched.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p zerolaunch-gpui settings::view::tests`
Expected: FAIL (missing helpers).

- [ ] **Step 3: Implement filter, sidebar theme switcher, and theme event handling in `app/src/settings/view.rs`**

In `app/src/settings/view.rs`:
- Add `filter_input: Entity<InputState>` and `filter_query: String` to `SettingsView`; subscribe to `InputEvent::Change` to update `self.filter_query` live (and reset `self.field_filter` when user types).
- Update `field_visible` to respect both exact `self.field_filter` (from AI assistant jumps) and `matches_field_filter(&self.filter_query, key, &label, &desc)` on top-level fields.
- Implement `current_theme_mode(&self)` reading `appearance-config.theme` (falling back to `"system"`).
- Implement `set_theme_mode(&mut self, mode: &str, window: &mut Window, cx: &mut Context<Self>)`:
  - Reads current persisted `appearance-config` JSON, sets `"theme"` to `mode`, persists via `config.apply_settings("appearance-config", updated)` on backend runtime;
  - Calls `sync_theme_field_in_buffers(self.selected_component.as_deref(), &mut self.draft, &mut self.saved, mode)` and updates `self.dirty` (plus calls `self.prepare_inputs` only if needed — no rebuild needed for enum select!);
  - Immediately applies `theme::apply_global_theme(&self.state, &self.host, cx)` and `cx.refresh_windows()`.
- Handle `HostEvent::SystemThemeChanged` and `HostEvent::ConfigChanged { component_id: "appearance-config", .. }` by calling `theme::apply_global_theme(&self.state, &self.host, cx)` and `cx.refresh_windows()`.
- Update `app/src/main.rs` (`open_settings_window`): configure `WindowDecorations::Client` with `TitlebarOptions { title: None, appears_transparent: true, traffic_light_position: None }` so the integrated 34px titlebar owns the full top strip cleanly.

- [ ] **Step 4: Redesign Settings chrome, sidebar, and schema form in `app/src/settings/render.rs`**

Implement Spec §5.4.1–§5.4.3 cleanly:
- **Titlebar (`render_titlebar`)**: Delete old 48px `render_header`; build 34px integrated titlebar using `gpui-kit`'s `TitleBar` (or window drag region + Windows minimize / maximize-restore / close buttons where close hides settings window via `self.host.hide_settings_window()`), showing `ZeroLaunch-rs · {settings.title}` on left and quiet transient `self.status` in the middle.
- **Sidebar (`render_sidebar`)**: `w(px(196.0))`, `bg(theme.sidebar)`, `border_r_1().border_color(theme.border)`.
  - Top compact filter box (`h(px(28.0))`, `rounded(px(4.0))`, placeholder `settings.filterPlaceholder`) + inline clear button when non-empty.
  - 3 cleanly spaced category groups (`settings.sidebar.groupCore`, `groupExtensions`, `groupSystem`) with `h(px(32.0))`, `rounded(px(4.0))` items; active item uses pure neutral `theme.sidebar_accent` + `theme.foreground` `SEMIBOLD` (NO colored stripe, NO tinted accent fill).
  - Bottom fixed 3-way theme segmented bar (`系统 | 浅色 | 深色`, `border_t_1().border_color(theme.border)`), active segment inverted `bg(theme.foreground)` + `text_color(theme.background)`.
- **Component Settings Page (`render_component_page_with_chrome` & `render_form`)**:
  - Content canvas `bg(theme.background)`, inner measure `max_w(px(820.0))`, `px(px(28.0))`, `py(px(20.0))`.
  - Clean underline tab strip (`border_b_2` in `theme.foreground` over `1px` `theme.border`) + right-aligned enable `Switch`, `autoSave` muted text, and ghost `reset` button (two-click confirm in `theme.danger`).
  - Remove permanently disabled Save/Discard buttons; add **Sticky Bottom Dirty Bar** rendered only when `!immediate && self.is_dirty()` (`bg(theme.secondary)`, `border_t_1`, left `settings.unsavedIndicator`, right outline `discard` + Vermilion primary `save`).
  - Remove bordered group boxes; render flat section headers (`mt(px(24.0))`, `11px` `SEMIBOLD` `theme.muted_foreground`, bottom `1px` `theme.border`).
  - Dispatch fields via `is_inline_row_widget`:
    - Inline horizontal row (`py(px(12.0))`, `border_b_1`): left `flex_1` label + wrap-enabled description (NO single-line `— description` truncation!) + optional `note`; right compact control (`Switch`, unified bordered segmented control for ≤ 4 options with inverted active segment, `w(px(110.0))` monospace number input, `w(px(136.0))` hex input + `24x24` bordered swatch using `crate::theme::parse_css_color` and deleting duplicate `parse_hex_color`, compact hotkey recorder with Vermilion `border_color(theme.primary)` recording state, `w(px(220.0))` font selector, `w(px(240.0))` text input).
    - Wide stacked row (`py(px(14.0))`, `border_b_1`): label + description on top, full-width control below; high-contrast inverted selection chips for multi-option Select/MultiSelect; crisp `1px` hairline frames for array tables and master-detail lists.

- [ ] **Step 5: Run tests and clippy**

Run: `cargo test -p zerolaunch-gpui && cargo clippy -p zerolaunch-gpui --all-targets`
Expected: All tests PASS, zero warnings.

- [ ] **Step 6: Commit Task 5**

```bash
git add app/src/main.rs app/src/settings/view.rs app/src/settings/render.rs
git commit -m "feat(gpui): 重设计设置窗口一体化标题栏、侧栏筛选主题切换与细线平面表单"
```

---

### Task 6: Redesign All Secondary Settings Pages, Split `pages.rs`, Cleanup & Real-Window Verification

**Files:**
- Create: `app/src/settings/pages.rs`
- Modify: `app/src/settings/mod.rs`
- Modify: `app/src/settings/render.rs` (move secondary page renderers out into `pages.rs`)

**Interfaces:**
- Consumes:
  - `SettingsView` accessors and `render_component_page_with_chrome` from `app/src/settings/{view,render}.rs` (Task 5)
- Produces:
  - Cleanly separated `impl SettingsView` page renderers in `app/src/settings/pages.rs`: `render_pipeline`, `render_plugins`, `render_plugin_settings`, `render_market`, `render_about`, `render_assistant`, `render_debug`.

- [ ] **Step 1: Move & redesign all 6 secondary pages in `app/src/settings/pages.rs`**

Create `app/src/settings/pages.rs` (and declare `mod pages;` in `app/src/settings/mod.rs`), removing the old implementations from `render.rs`:
1. **`render_pipeline`**: Compact collapsible flow strip (`01`–`08` monospace indices, `1px` hairline, no colored circles); `foreground` underline group tabs; crisp `1px` outer split container; left list items stripped of colored icon boxes (name + monospace id + `Switch`, neutral `sidebar_accent` selection); right detail reuses borderless `render_component_page_with_chrome(..., false)`.
2. **`render_plugins`**: Content-sized header & row action buttons (zero hardcoded `w(px(60/68/132))`!); clean `1px` hairline table (`bg(theme.secondary)` header, `border_b_1` rows), quiet text status indicators (no pastel pills), monospace log drawer (`bg(theme.secondary)`).
3. **`render_plugin_settings`**: Clean back bar with `border_b_1`, full-height `gpui-shell` view container.
4. **`render_market`**: Content-sized refresh/install/GitHub buttons; hairline-separated repo rows (no per-repo card cages); top `theme.warning` `1px` confirmation strip with primary confirm + outline cancel.
5. **`render_about`**: Clean editorial header (`ZeroLaunch-rs` + monospace version + tagline); horizontal hairline rows for Update Check and Log Export (matching settings rows, no boxed cards); compact metadata strip and adaptive link buttons.
6. **`render_assistant`**: Full-height flex container (`h_full()`, updating `render_content` in `render.rs` so `Page::Assistant`, `Page::PluginSettings`, and `Pipeline` all use `overflow_hidden` with inner independent scrolling) so messages scroll independently while the bottom prompt bar stays anchored; subtle user (`theme.secondary`) vs assistant (`theme.background` + `border_1`) bubbles; clean clickable reference jump links; Vermilion send button.
7. **`render_debug`**: Compact monospace tables (`Consolas`) with `1px` hairlines, content-sized Refresh button (remove `w(px(64.0))`), clean neutral enabled/disabled text.

- [ ] **Step 2: Audit workspace for leftover dead code, emerald green hex, or fixed button widths**

Run read-only search across `app/src/`:
- Verify zero occurrences of `18a058`, `apply_legacy_theme`, or hardcoded small button widths (`w(px(60`, `w(px(64`, `w(px(68`, `w(px(96`, `w(px(120`, `w(px(132`) on `Button::new(...)`.
- Verify zero unused imports or dead functions.

- [ ] **Step 3: Run full workspace verification suite**

Run:
```powershell
cargo test --workspace
cargo clippy --workspace --all-targets
```
Expected: Every workspace crate builds with zero clippy warnings and 100% passing tests.

- [ ] **Step 4: Build and perform real-window visual verification (Light & Dark modes)**

Run: `cargo build -p zerolaunch-gpui`
Verify against a live running instance (or screenshot capture) on Windows:
1. Both Search window and Settings window launch cleanly with zero runtime panic or borrow conflict.
2. Switching Light / Dark / System from the sidebar bottom switcher immediately updates BOTH windows (including Settings titlebar, borders, inputs, switches, and Search window).
3. If `WindowDecorations::Client` + `TitleBar` has any Windows resize/drag quirk, apply the documented fallback (`WindowDecorations::Server` + `DWMWA_USE_IMMERSIVE_DARK_MODE`) and re-verify.
4. Inspect Launcher (idle empty collapse, search results, selected row, footer) and Settings (Appearance, Core, Pipeline, Plugins, Market, About, Assistant) in both Light and Dark modes against every item in Global Constraints / Anti-AI-slop rules.

- [ ] **Step 5: Commit Task 6**

```bash
git add app/src/settings/
git commit -m "feat(gpui): 拆分并重设计设置次级页面与全面清理冗余样式"
```
