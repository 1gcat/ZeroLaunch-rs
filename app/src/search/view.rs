//! 搜索视图的保留状态与异步流程。

use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    px, size, App, AppContext as _, Context, Entity, Focusable as _, Image, KeyDownEvent,
    Keystroke, ObjectFit, ScrollHandle, Subscription, Task, Window,
};
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use zerolaunch_plugin_api::common::ImageUtils;
use zerolaunch_plugin_api::host::CacheLevel;
use zerolaunch_plugin_api::plugin::PluginKind;
use zerolaunch_plugin_api::PluginHost as _;
use zerolaunch_plugin_api::{
    PanelInteraction, PanelKeyAction, PanelQueryTrigger, Query, QueryResponse,
};
use zerolaunch_rs_lib::core::config::exclusion_settings::ExclusionKind;
use zerolaunch_rs_lib::core::config::ConfigManager;
use zerolaunch_rs_lib::core::host::Host as _;
use zerolaunch_rs_lib::kernel;
use zerolaunch_rs_lib::plugin_framework::{
    ConfirmOutcome, ConfirmRequest, RoutedConfirm, SessionDispatcher,
};
use zerolaunch_rs_lib::runtime;
use zerolaunch_rs_lib::state::app_state::AppState;
use zerolaunch_rs_lib::utils::trace_id::generate_trace_id;

use crate::host::{GpuiHost, HostCommand, HostEvent};
use crate::shell::{session_snapshot, PluginUiHost, PluginView, Surface};
use crate::theme::{self, SearchPalette};

use super::model::{
    available_exclude_kinds, decode_icon, decode_image_bytes, parse_inline_args, ActionInfo,
    ExcludeState, InlineState, Mode, PanelInputMatch, PanelState, ParamField, ParamState,
    QueryOutcome, SearchItem,
};

/// 外观与窗口尺寸参数。
#[derive(Clone)]
pub struct Metrics {
    /// 窗口逻辑宽度。
    pub width: f32,
    /// 搜索栏高度。
    pub search_bar_height: f32,
    /// 搜索栏字号。
    pub search_bar_font_size: f32,
    /// 搜索栏输入行高（与光标高度 0.85x 精确匹配并垂直居中）。
    pub search_bar_line_height: f32,
    /// 搜索栏字体（空字符串表示跟随系统）。
    pub search_bar_font_family: String,
    /// 单条候选高度。
    pub item_height: f32,
    /// 最多可见候选数。
    pub max_visible_results: usize,
    /// 是否显示候选副标题。
    pub show_subtitle: bool,
    /// 底栏高度。
    pub footer_height: f32,
    /// 底栏字号。
    pub footer_font_size: f32,
    /// 底栏字体（空字符串表示跟随系统）。
    pub footer_font_family: String,
    /// 候选图标边长。
    pub icon_size: f32,
    /// 窗口圆角。
    pub corner_radius: f32,
    /// 候选标题字号。
    pub title_size: f32,
    /// 候选副标题字号。
    pub subtitle_size: f32,
    /// 结果栏字体（空字符串表示跟随系统）。
    pub result_item_font_family: String,
    /// 背景图片缩放方式（cover / contain / auto）。
    pub bg_size: String,
    /// 背景图片不透明度。
    pub bg_opacity: f32,
    /// 浅色模式背景图片资源 ID 或 data URL。
    pub bg_image_light: String,
    /// 深色模式背景图片资源 ID 或 data URL。
    pub bg_image_dark: String,
}

/// 将 `search_bar_height * search_bar_font_ratio` 折算为 GPUI 清晰字号（步进 0.5px）并钳位到 `[14, 26]`。
pub(super) fn compute_search_bar_font_size(height: f64, ratio: f64) -> f32 {
    let raw = ((height * ratio * 0.56) as f32).clamp(14.0, 26.0);
    (raw * 2.0).round() * 0.5
}

/// 计算单行搜索输入框行高，确保字体与 `0.85 * line_height` 光标和谐居中且不被裁切。
pub(super) fn compute_search_bar_line_height(font_size: f32, search_bar_height: f32) -> f32 {
    let ideal = (font_size * 1.35).round();
    let max_h = (search_bar_height - 10.0).max(font_size + 2.0);
    ideal.clamp(font_size + 4.0, max_h)
}

/// 将 `bg_size` 配置值映射为 GPUI `ObjectFit`。
pub(super) fn parse_bg_fit(value: &str) -> ObjectFit {
    match value {
        "contain" => ObjectFit::Contain,
        "auto" => ObjectFit::None,
        _ => ObjectFit::Cover,
    }
}

/// 按模式与内容精确计算搜索窗口高度（不含任何冗余留白或裁切）。
pub(super) fn compute_window_height(
    mode: Mode,
    metrics: &Metrics,
    result_count: usize,
    query_empty: bool,
    home_enabled: bool,
    has_exclude: bool,
    param_fields: usize,
) -> f32 {
    let min_height = metrics.search_bar_height + 2.0;
    if has_exclude {
        return (2.0 + metrics.search_bar_height + 1.0 + 236.0).max(min_height);
    }
    let show_footer = mode == Mode::Search
        && metrics.footer_height > 0.0
        && (!query_empty || home_enabled || result_count > 0);
    let footer_block = if show_footer {
        1.0 + metrics.footer_height
    } else {
        0.0
    };
    let height = match mode {
        Mode::Search => {
            if result_count == 0 && query_empty && !home_enabled {
                min_height
            } else if result_count == 0 {
                // 1px 顶底边框 + 搜索栏 + 1px 分隔线 + 紧凑空态 + 底栏
                2.0 + metrics.search_bar_height + 1.0 + 72.0 + footer_block
            } else {
                let rows = result_count.min(metrics.max_visible_results);
                // 1px 顶底边框 + 搜索栏 + 1px 分隔线 + 列表上下 6px 内边距 + 行高与 2px 间距 + 底栏
                2.0 + metrics.search_bar_height
                    + 1.0
                    + 12.0
                    + rows as f32 * (metrics.item_height + 2.0)
                    + footer_block
            }
        }
        Mode::InlineParam => 2.0 + metrics.search_bar_height + 1.0 + 84.0,
        Mode::ParamPanel => {
            let fields = param_fields.max(1);
            2.0 + metrics.search_bar_height + 1.0 + fields as f32 * 62.0 + 78.0
        }
        Mode::PluginPanel => 2.0 + metrics.search_bar_height + 1.0 + 360.0 + footer_block,
        Mode::PluginImmersive => {
            2.0 + metrics.max_visible_results as f32 * (metrics.item_height + 2.0) + footer_block
        }
    };
    height.max(min_height)
}

impl Metrics {
    /// 从配置读取界面尺寸，缺失或越界时回落默认值。
    /// 参数：config - 配置管理器。
    /// 返回：视图使用的固定尺寸快照。
    pub fn from_config(config: &ConfigManager) -> Self {
        let width = metric(config, "appearance-config", "window_width", 680.0).clamp(400.0, 1200.0);
        let search_bar_height =
            metric(config, "appearance-config", "search_bar_height", 58.0).clamp(40.0, 120.0);
        let search_bar_font_ratio =
            metric(config, "appearance-config", "search_bar_font_ratio", 0.56).clamp(0.3, 0.8);
        let item_height =
            metric(config, "appearance-config", "result_item_height", 48.0).clamp(36.0, 80.0);
        let max_visible = metric(config, "appearance-config", "max_visible_results", 8.0)
            .clamp(3.0, 20.0) as usize;
        let show_subtitle = config
            .get_component_setting("appearance-config", "show_subtitle")
            .and_then(|value| value.as_bool())
            .unwrap_or(true);
        let footer_height =
            metric(config, "appearance-config", "footer_height", 36.0).clamp(0.0, 60.0);
        let footer_font_ratio =
            metric(config, "appearance-config", "footer_font_ratio", 0.32).clamp(0.15, 0.35);
        let icon_ratio =
            metric(config, "appearance-config", "result_item_icon_ratio", 0.58).clamp(0.3, 0.9);
        let title_ratio =
            metric(config, "appearance-config", "result_item_font_ratio", 0.29).clamp(0.2, 0.5);
        let subtitle_ratio = metric(
            config,
            "appearance-config",
            "result_item_subtitle_font_ratio",
            0.24,
        )
        .clamp(0.15, 0.4);
        let corner_radius =
            metric(config, "appearance-config", "window_corner_radius", 12.0).clamp(0.0, 24.0);
        let bg_size = string_setting(config, "appearance-config", "bg_size")
            .unwrap_or_else(|| "cover".to_string());
        let bg_opacity =
            metric(config, "appearance-config", "bg_opacity", 1.0).clamp(0.0, 1.0) as f32;
        let search_bar_font_size =
            compute_search_bar_font_size(search_bar_height, search_bar_font_ratio);
        let search_bar_line_height =
            compute_search_bar_line_height(search_bar_font_size, search_bar_height as f32);
        let icon_max = (item_height as f32 - 14.0).max(16.0);
        Self {
            width: width as f32,
            search_bar_height: search_bar_height as f32,
            search_bar_font_size,
            search_bar_line_height,
            search_bar_font_family: string_setting(
                config,
                "appearance-config",
                "search_bar_font_family",
            )
            .unwrap_or_default(),
            item_height: item_height as f32,
            max_visible_results: max_visible,
            show_subtitle,
            footer_height: footer_height as f32,
            footer_font_size: ((footer_height * footer_font_ratio) as f32).clamp(10.5, 13.0),
            footer_font_family: string_setting(config, "appearance-config", "footer_font_family")
                .unwrap_or_default(),
            icon_size: ((item_height * icon_ratio) as f32)
                .round()
                .clamp(16.0, icon_max),
            corner_radius: corner_radius as f32,
            title_size: ((item_height * title_ratio) as f32).clamp(12.0, 18.0),
            subtitle_size: ((item_height * subtitle_ratio) as f32).clamp(10.5, 14.0),
            result_item_font_family: string_setting(
                config,
                "appearance-config",
                "result_item_font_family",
            )
            .unwrap_or_default(),
            bg_size,
            bg_opacity,
            bg_image_light: string_setting(config, "appearance-config", "bg_image")
                .unwrap_or_default(),
            bg_image_dark: string_setting(config, "appearance-config", "bg_image_dark")
                .unwrap_or_default(),
        }
    }

    /// 取当前明暗模式对应的背景图资源键（深色缺失时回退至浅色）。
    pub fn active_bg_image(&self, is_dark: bool) -> &str {
        if is_dark && !self.bg_image_dark.is_empty() {
            &self.bg_image_dark
        } else {
            &self.bg_image_light
        }
    }

    /// 取背景图对应的 GPUI `ObjectFit`。
    pub fn bg_object_fit(&self) -> ObjectFit {
        parse_bg_fit(&self.bg_size)
    }
}

/// 搜索主视图。
pub struct SearchView {
    /// 内核状态。
    pub(super) state: Arc<AppState>,
    /// 宿主实现。
    pub(super) host: Arc<GpuiHost>,
    /// 主输入框。
    pub(super) input: Entity<InputState>,
    /// 当前查询文本。
    pub(super) query: String,
    /// 当前候选列表。
    pub(super) results: Vec<SearchItem>,
    /// 选中候选下标。
    pub(super) selected: usize,
    /// 选中动作下标。
    pub(super) selected_action: usize,
    /// 当前会话形态。
    pub(super) mode: Mode,
    /// 行内参数状态。
    pub(super) inline: Option<InlineState>,
    /// 参数面板状态。
    pub(super) params: Option<ParamState>,
    /// 插件面板状态。
    pub(super) panel: Option<PanelState>,
    /// 当前插件面板的交互契约（由 `SessionStateEvent::Plugin` 下发）。
    panel_interaction: Option<PanelInteraction>,
    /// 当前插件面板的本地输入匹配模型（由 `SessionStateEvent::Plugin` 下发）。
    panel_input_match: Option<PanelInputMatch>,
    /// `OnEnter` 模式下输入已变更、尚未发起确认查询的标记。
    panel_query_dirty: bool,
    /// 插件面板输入防抖任务（新输入替换并取消旧任务）。
    panel_debounce_task: Option<Task<()>>,
    /// 第三方插件脚本视图。
    pub(super) plugin_view: Option<PluginView>,
    /// 插件脚本加载错误。
    pub(super) plugin_view_error: Option<String>,
    /// 插件脚本宿主。
    plugin_ui: Option<Rc<PluginUiHost>>,
    /// 隐藏方式选择面板状态。
    pub(super) exclude: Option<ExcludeState>,
    /// 最近会话代际。
    pub(super) generation: u64,
    /// 最近候选缓存世代。
    pub(super) candidate_generation: u64,
    /// 查询序号（丢弃过期响应）。
    pub(super) query_seq: u64,
    /// 确认请求是否在途。
    pub(super) confirm_in_flight: bool,
    /// 最近错误提示。
    pub(super) status: Option<String>,
    /// 空查询是否加载主页。
    pub(super) home_enabled: bool,
    /// 空格是否等同 Enter。
    pub(super) space_is_enter: bool,
    /// Esc 是否优先隐藏而非清空。
    pub(super) esc_hide_priority: bool,
    /// 向上选择键配置。
    pub(super) move_up_key: String,
    /// 向下选择键配置。
    pub(super) move_down_key: String,
    /// 当前尺寸参数。
    pub(super) metrics: Metrics,
    /// 搜索窗独立色板（消费 `appearance-config` 14 项自定义配色）。
    pub(super) palette: SearchPalette,
    /// 当前生效的深浅模式。
    pub(super) is_dark: bool,
    /// 已解码的背景图片。
    pub(super) bg_image: Option<Arc<Image>>,
    /// 当前背景图片对应的资源键，用于变更去重。
    bg_image_source: String,
    /// 背景图片异步加载序号，丢弃过期结果。
    bg_image_seq: u64,
    /// 候选列表滚动状态。
    pub(super) scroll: ScrollHandle,
    /// 窗口是否处于用户可见激活态。
    pub(super) active: bool,
    /// 当前查询任务（新查询取消旧任务）。
    query_task: Option<Task<()>>,
    /// 当前确认任务。
    confirm_task: Option<Task<()>>,
    /// 输入与窗口激活订阅。
    _subscriptions: Vec<Subscription>,
    /// 宿主事件/命令消费任务。
    _task: Task<()>,
}

impl SearchView {
    /// 创建搜索视图并启动会话事件订阅。
    /// 参数：state - 内核状态；host - 宿主；window/cx - GPUI 上下文。
    /// 返回：已聚焦输入框的视图。
    pub fn new(
        state: Arc<AppState>,
        host: Arc<GpuiHost>,
        commands: mpsc::UnboundedReceiver<HostCommand>,
        plugin_ui: Option<Rc<PluginUiHost>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = state.get_config_manager();
        let metrics = Metrics::from_config(&config);
        let is_dark = theme::resolve_current_is_dark(&state);
        let palette = SearchPalette::from_config(&config, is_dark);
        let placeholder = search_placeholder(&state, &config);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));

        let input_subscription =
            cx.subscribe_in(&input, window, |this, input, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.on_input_changed(input, window, cx);
                }
            });

        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.on_activated(window, cx);
            } else {
                this.on_deactivated(window, cx);
            }
        });

        let event_receiver = host.subscribe();
        let mut command_receiver = commands;
        let task = cx.spawn_in(window, async move |this, cx| {
            let mut receiver = event_receiver;
            loop {
                tokio::select! {
                    event = receiver.recv() => match event {
                        Ok(event) => {
                            let _ = this.update_in(cx, |this, window, cx| {
                                this.on_host_event(event, window, cx);
                            });
                        }
                        Err(broadcast::error::RecvError::Lagged(skipped)) => {
                            tracing::warn!("宿主事件积压，跳过 {skipped} 条");
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    },
                    command = command_receiver.recv() => match command {
                        Some(HostCommand::Exit) => {
                            let _ = this.update_in(cx, |this, _, cx| {
                                runtime::block_on(kernel::do_cleanup_before_exit(this.state.clone()));
                                cx.quit();
                            });
                            break;
                        }
                        None => break,
                    },
                }
            }
        });

        let state_close = state.clone();
        window.on_window_should_close(cx, {
            let host = host.clone();
            move |_window, _cx| {
                host.hide_main_window();
                state_close.get_session_dispatcher().reset_session(true);
                false
            }
        });

        let mut view = Self {
            state,
            host,
            input,
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            selected_action: 0,
            mode: Mode::Search,
            inline: None,
            params: None,
            panel: None,
            panel_interaction: None,
            panel_input_match: None,
            panel_query_dirty: false,
            panel_debounce_task: None,
            plugin_view: None,
            plugin_view_error: None,
            plugin_ui,
            exclude: None,
            generation: 0,
            candidate_generation: 0,
            query_seq: 0,
            confirm_in_flight: false,
            status: None,
            home_enabled: false,
            space_is_enter: false,
            esc_hide_priority: false,
            move_up_key: String::new(),
            move_down_key: String::new(),
            metrics,
            palette,
            is_dark,
            bg_image: None,
            bg_image_source: String::new(),
            bg_image_seq: 0,
            scroll: ScrollHandle::new(),
            active: false,
            query_task: None,
            confirm_task: None,
            _subscriptions: vec![input_subscription, activation],
            _task: task,
        };
        view.reload_settings();
        view.sync_bg_image(window, cx);
        view.focus_input(window, cx);
        view.resize(window);
        cx.defer_in(window, |this, window, cx| {
            this.submit_query(String::new(), false, window, cx);
        });
        view
    }

    /// 读取窗口行为与常驻结果框设置。
    fn reload_settings(&mut self) {
        let config = self.state.get_config_manager();
        self.home_enabled = bool_setting(
            &config,
            "window-behavior-config",
            "is_show_home_on_empty_query",
        );
        self.space_is_enter = bool_setting(&config, "window-behavior-config", "space_is_enter");
        self.esc_hide_priority = bool_setting(
            &config,
            "window-behavior-config",
            "is_esc_hide_window_priority",
        );
        self.move_up_key = string_setting(&config, "window-behavior-config", "move_up_key")
            .unwrap_or_else(|| "Ctrl+K".to_string());
        self.move_down_key = string_setting(&config, "window-behavior-config", "move_down_key")
            .unwrap_or_else(|| "Ctrl+J".to_string());
    }

    /// 输入框文本变化后的查询入口。
    fn on_input_changed(
        &mut self,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.mode, Mode::InlineParam | Mode::ParamPanel) {
            return;
        }
        let raw = input.read(cx).value().to_string();
        if self.mode == Mode::PluginPanel && self.input_belongs_to_panel(&raw) {
            if let Some(interaction) = self.panel_interaction.clone() {
                match interaction.query_trigger {
                    PanelQueryTrigger::OnEnter => {
                        self.query = raw;
                        self.query_seq = self.query_seq.wrapping_add(1);
                        self.query_task = None;
                        self.confirm_in_flight = false;
                        self.panel_query_dirty = true;
                        self.panel_debounce_task = None;
                        cx.notify();
                        return;
                    }
                    PanelQueryTrigger::OnInput if interaction.query_debounce_ms > 0 => {
                        self.query = raw.clone();
                        self.query_seq = self.query_seq.wrapping_add(1);
                        self.query_task = None;
                        self.confirm_in_flight = false;
                        self.panel_query_dirty = true;
                        let delay = Duration::from_millis(interaction.query_debounce_ms);
                        self.panel_debounce_task =
                            Some(cx.spawn_in(window, async move |this, cx| {
                                cx.background_executor().timer(delay).await;
                                let _ = this.update_in(cx, |this, window, cx| {
                                    this.panel_debounce_task = None;
                                    this.submit_query(raw, false, window, cx);
                                });
                            }));
                        cx.notify();
                        return;
                    }
                    PanelQueryTrigger::OnInput => {}
                }
            }
        }
        self.panel_debounce_task = None;
        self.panel_query_dirty = false;
        self.submit_query(raw, false, window, cx);
    }

    /// 判断输入文本是否仍归属当前插件面板（用于决定是否应用防抖或 OnEnter 拦截）。
    /// 参数：raw - 搜索框当前原文。
    /// 返回：无本地谓词或谓词命中时返回 true；明确脱离面板触发条件时返回 false。
    fn input_belongs_to_panel(&self, raw: &str) -> bool {
        self.panel_input_match
            .as_ref()
            .is_none_or(|matcher| matcher.matches(raw))
    }

    /// 发起一次 UI 查询并丢弃过期响应。
    fn submit_query(
        &mut self,
        raw: String,
        confirm: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.query = raw.clone();
        self.query_seq = self.query_seq.wrapping_add(1);
        let seq = self.query_seq;
        self.status = None;
        if !confirm {
            self.confirm_in_flight = false;
        }
        if raw.is_empty() && !self.home_enabled {
            self.results.clear();
            self.selected = 0;
            self.selected_action = 0;
        }
        self.resize(window);
        cx.notify();

        let state = self.state.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = run_on_backend(query_backend(state, raw, confirm))
                .await
                .unwrap_or_else(Err);
            let _ = this.update_in(cx, |this, window, cx| {
                this.apply_query_result(seq, outcome, window, cx);
            });
        });
        self.query_task = Some(task);
    }

    /// 应用后台查询结果。
    fn apply_query_result(
        &mut self,
        seq: u64,
        outcome: Result<QueryOutcome, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if seq != self.query_seq {
            return;
        }
        self.confirm_in_flight = false;
        match outcome {
            Ok(outcome) => {
                self.generation = self.generation.max(outcome.generation);
                self.candidate_generation =
                    self.candidate_generation.max(outcome.candidate_generation);
                self.mode = outcome.mode;
                self.results = outcome.results;
                self.inline = outcome.inline;
                self.panel = outcome.panel;
                self.panel_query_dirty = false;
                if !matches!(self.mode, Mode::PluginPanel | Mode::PluginImmersive) {
                    self.panel_interaction = None;
                    self.panel_input_match = None;
                    self.panel_debounce_task = None;
                }
                self.params = None;
                self.exclude = None;
                self.selected = 0;
                self.selected_action = 0;
                self.sync_plugin_view(window, cx);
                if self.mode == Mode::InlineParam {
                    self.query.clear();
                    self.set_input_text("", window, cx);
                    self.focus_input(window, cx);
                }
                for (id, request) in outcome.pending_icons {
                    let host = self.host.clone();
                    let core = self.state.get_core_handle();
                    let generation = self.candidate_generation;
                    runtime::spawn(async move {
                        let data = core.get_icon_or_default(request).await;
                        let icon = ImageUtils::to_data_url(&data);
                        host.emit_icon_updated(generation, id, &icon);
                    });
                }
            }
            Err(error) => {
                tracing::warn!("查询失败: {error}");
                self.status = Some(error);
            }
        }
        self.resize(window);
        cx.notify();
    }

    /// 应用确认结果：进入参数面板则建立字段；执行完成的窗口隐藏由调用方负责。
    fn apply_confirm_result(
        &mut self,
        outcome: Result<RoutedConfirm, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match outcome {
            Ok(routed) => {
                self.generation = self.generation.max(routed.generation);
                self.candidate_generation = self.candidate_generation.max(
                    self.state
                        .get_session_dispatcher()
                        .get_candidates_generation(),
                );
                match routed.outcome {
                    ConfirmOutcome::Executed => {}
                    ConfirmOutcome::EnterParamPanel {
                        candidate_id,
                        user_arg_count,
                    } => {
                        let title = self
                            .results
                            .get(self.selected)
                            .map(|item| item.title.clone())
                            .unwrap_or_default();
                        let mut fields = Vec::with_capacity(user_arg_count);
                        for index in 0..user_arg_count {
                            let label = tr(&self.state, "search.paramLabel")
                                .replace("{n}", &(index + 1).to_string());
                            let placeholder = tr(&self.state, "search.paramPlaceholder")
                                .replace("{n}", &(index + 1).to_string());
                            let input =
                                cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
                            fields.push(ParamField { label, input });
                        }
                        self.mode = Mode::ParamPanel;
                        self.params = Some(ParamState {
                            candidate_id,
                            candidate_title: title,
                            fields,
                            focused: 0,
                            invalid: false,
                        });
                        self.focus_param_field(window, cx);
                        self.resize(window);
                    }
                }
            }
            Err(error) => {
                tracing::warn!("确认失败: {error}");
                self.status = Some(error.clone());
                self.host
                    .notify("ZeroLaunch", &format!("执行失败: {error}"));
            }
        }
        cx.notify();
    }

    /// 触发确认执行。
    pub(super) fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.confirm_in_flight {
            return;
        }
        match self.mode {
            Mode::Search => self.confirm_search(window, cx),
            Mode::InlineParam => self.confirm_inline(window, cx),
            Mode::ParamPanel => self.confirm_param(window, cx),
            Mode::PluginPanel | Mode::PluginImmersive => self.confirm_panel(window, cx),
        }
    }

    /// 普通搜索结果确认。
    fn confirm_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.results.get(self.selected) else {
            return;
        };
        let Some(action_id) = item.action_id(self.selected_action).map(str::to_string) else {
            return;
        };
        let candidate_id = item.id;
        let target_is_plugin = item.target_type == "Plugin";
        let needs_params = item.user_arg_count > 0;
        let payload = ConfirmRequest::Candidate {
            candidate_id,
            action_id,
            query_text: self.query.clone(),
            user_args: Vec::new(),
            generation: self.generation,
            candidate_generation: self.candidate_generation,
        };

        if !needs_params && !target_is_plugin {
            self.reset_local(window, cx);
            self.host.hide_main_window();
        }
        self.confirm_in_flight = true;
        let state = self.state.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = run_on_backend(confirm_backend(state, payload))
                .await
                .unwrap_or_else(Err);
            let _ = this.update_in(cx, |this, window, cx| {
                this.confirm_in_flight = false;
                this.apply_confirm_result(outcome, window, cx);
            });
        });
        self.confirm_task = Some(task);
    }

    /// 行内参数确认。
    fn confirm_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inline) = self.inline.clone() else {
            return;
        };
        let args = parse_inline_args(self.input.read(cx).value().as_ref());
        if args.len() < inline.user_arg_count {
            self.status = Some(
                tr(&self.state, "search.paramCountHint")
                    .replace("{n}", &inline.user_arg_count.to_string()),
            );
            cx.notify();
            return;
        }
        let payload = ConfirmRequest::Candidate {
            candidate_id: inline.candidate_id,
            action_id: "execute".to_string(),
            query_text: inline.trigger_keyword,
            user_args: args,
            generation: self.generation,
            candidate_generation: self.candidate_generation,
        };
        self.reset_local(window, cx);
        self.host.hide_main_window();
        self.confirm_in_flight = true;
        let state = self.state.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = run_on_backend(confirm_backend(state, payload))
                .await
                .unwrap_or_else(Err);
            let _ = this.update_in(cx, |this, window, cx| {
                this.confirm_in_flight = false;
                this.apply_confirm_result(outcome, window, cx);
            });
        });
        self.confirm_task = Some(task);
    }

    /// 参数面板确认：末字段提交，否则聚焦下一字段。
    fn confirm_param(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(params) = self.params.as_mut() else {
            return;
        };
        if params.focused + 1 < params.fields.len() {
            params.focused += 1;
            self.focus_param_field(window, cx);
            cx.notify();
            return;
        }
        let values: Vec<String> = params
            .fields
            .iter()
            .map(|field| field.input.read(cx).value().to_string())
            .collect();
        let first_empty = values.iter().position(|value| value.trim().is_empty());
        if let Some(index) = first_empty {
            params.focused = index;
            params.invalid = true;
            self.focus_param_field(window, cx);
            cx.notify();
            return;
        }
        let candidate_id = params.candidate_id;
        let payload = ConfirmRequest::Candidate {
            candidate_id,
            action_id: "execute".to_string(),
            query_text: self.query.clone(),
            user_args: values,
            generation: self.generation,
            candidate_generation: self.candidate_generation,
        };
        self.reset_local(window, cx);
        self.host.hide_main_window();
        self.confirm_in_flight = true;
        let state = self.state.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = run_on_backend(confirm_backend(state, payload))
                .await
                .unwrap_or_else(Err);
            let _ = this.update_in(cx, |this, window, cx| {
                this.confirm_in_flight = false;
                this.apply_confirm_result(outcome, window, cx);
            });
        });
        self.confirm_task = Some(task);
    }

    /// 插件面板确认：输入待确认或无动作时发起确认查询，否则执行选中/默认动作。
    fn confirm_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.as_ref() else {
            return;
        };
        self.panel_debounce_task = None;
        if self.panel_query_dirty {
            self.panel_query_dirty = false;
            self.confirm_in_flight = true;
            self.submit_query(self.query.clone(), true, window, cx);
            return;
        }
        let action = panel
            .actions
            .get(
                self.selected_action
                    .min(panel.actions.len().saturating_sub(1)),
            )
            .or_else(|| panel.actions.iter().find(|action| action.is_default))
            .map(|action| action.id.clone());
        if let Some(action_id) = action {
            self.confirm_panel_action(action_id, window, cx);
        } else {
            self.confirm_in_flight = true;
            self.submit_query(self.query.clone(), true, window, cx);
        }
    }

    /// 键盘入口：搜索/参数/面板/排除面板共用。
    pub(super) fn handle_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_lowercase();
        let mods = event.keystroke.modifiers;

        if mods.control && key == "," {
            self.host.hide_main_window();
            self.host.show_settings_window();
            cx.stop_propagation();
            return;
        }

        if self.exclude.is_some() {
            match key.as_str() {
                "up" | "down" => {
                    self.move_exclude_kind(if key == "up" { -1 } else { 1 }, cx);
                    cx.stop_propagation();
                }
                "enter" => {
                    self.apply_exclude(window, cx);
                    cx.stop_propagation();
                }
                "escape" => {
                    self.exclude = None;
                    self.focus_input(window, cx);
                    cx.notify();
                    cx.stop_propagation();
                }
                _ => {}
            }
            return;
        }

        if matches!(self.mode, Mode::PluginPanel | Mode::PluginImmersive) {
            self.handle_plugin_key(event, window, cx);
            return;
        }

        if key == "escape" {
            self.on_escape(window, cx);
            cx.stop_propagation();
            return;
        }
        if key == "enter" && !mods.alt && !mods.shift {
            self.confirm(window, cx);
            cx.stop_propagation();
            return;
        }
        if key == "space" && self.space_is_enter && !mods.modified() && self.mode == Mode::Search {
            self.confirm(window, cx);
            cx.stop_propagation();
            return;
        }
        if key == "backspace"
            && self.mode == Mode::InlineParam
            && self.input.read(cx).value().is_empty()
        {
            self.exit_inline(window, cx);
            cx.stop_propagation();
            return;
        }
        if key == "tab" {
            if self.mode == Mode::ParamPanel {
                self.move_param_focus(if mods.shift { -1 } else { 1 }, window, cx);
            } else {
                self.cycle_action(if mods.shift { -1 } else { 1 }, cx);
            }
            cx.stop_propagation();
            return;
        }

        match self.mode {
            Mode::Search => {
                if (key == "down" && !mods.modified())
                    || self.matches_spec(&self.move_down_key, event)
                {
                    self.select_next(cx);
                    cx.stop_propagation();
                } else if (key == "up" && !mods.modified())
                    || self.matches_spec(&self.move_up_key, event)
                {
                    self.select_prev(cx);
                    cx.stop_propagation();
                } else if let Some(action_id) =
                    self.quick_action(&event.keystroke.key, mods.control || mods.platform)
                {
                    self.confirm_with_action(action_id, window, cx);
                    cx.stop_propagation();
                } else if let Some(action_id) = self.action_shortcut(event) {
                    self.confirm_with_action(action_id, window, cx);
                    cx.stop_propagation();
                }
            }
            Mode::InlineParam | Mode::ParamPanel => {
                if self.matches_spec(&self.move_down_key, event) {
                    self.select_next(cx);
                    cx.stop_propagation();
                } else if self.matches_spec(&self.move_up_key, event) {
                    self.select_prev(cx);
                    cx.stop_propagation();
                }
            }
            Mode::PluginPanel | Mode::PluginImmersive => {}
        }
    }

    /// 插件面板按键分派：按 `PanelInteraction.bindings` 声明即接管，未声明按键放行给子视图（含 `gpui-shell`）。
    /// 参数：event - 键盘事件；window/cx - GPUI 上下文。
    /// 返回：无；仅命中已声明绑定或兜底条件时调用 `stop_propagation`。
    fn handle_plugin_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.to_lowercase();
        let mods = event.keystroke.modifiers;

        if let Some(action) = self
            .panel_interaction
            .as_ref()
            .and_then(|interaction| find_panel_key_action(interaction, &event.keystroke).cloned())
        {
            self.execute_panel_key_action(action, window, cx);
            cx.stop_propagation();
            return;
        }

        // 第三方脚本加载失败时允许 Escape 兜底退出，避免沉浸式错误页无法离开。
        if self.plugin_view_error.is_some() && key == "escape" {
            self.exit_plugin_panel(window, cx);
            cx.stop_propagation();
            return;
        }

        // 内置非脚本面板：多动作栏允许 Tab 切换；尚无交互策略到达时的短暂窗口期兜底 Escape/Enter。
        if self.plugin_view.is_none() {
            if key == "tab" && self.panel.as_ref().is_some_and(|p| p.actions.len() > 1) {
                self.cycle_action(if mods.shift { -1 } else { 1 }, cx);
                cx.stop_propagation();
                return;
            }
            if self.panel_interaction.is_none() {
                if key == "escape" {
                    self.exit_plugin_panel(window, cx);
                    cx.stop_propagation();
                } else if key == "enter" && !mods.alt && !mods.shift {
                    self.confirm_panel(window, cx);
                    cx.stop_propagation();
                }
            }
        }
    }

    /// 执行命中的插件面板声明式按键动作。
    /// 参数：action - 命中的按键语义；window/cx - GPUI 上下文。
    /// 返回：无。
    fn execute_panel_key_action(
        &mut self,
        action: PanelKeyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PanelKeyAction::Confirm => self.confirm_panel(window, cx),
            PanelKeyAction::ExecuteAction { action_id } => {
                let resolved = action_id.or_else(|| {
                    self.panel.as_ref().and_then(|panel| {
                        panel
                            .actions
                            .get(
                                self.selected_action
                                    .min(panel.actions.len().saturating_sub(1)),
                            )
                            .or_else(|| panel.actions.iter().find(|item| item.is_default))
                            .map(|item| item.id.clone())
                    })
                });
                if let Some(id) = resolved {
                    self.confirm_panel_action(id, window, cx);
                }
            }
            PanelKeyAction::GoBack => self.exit_plugin_panel(window, cx),
            PanelKeyAction::GotoPanel { panel_id } => {
                self.send_plugin_custom_action(
                    "goto_panel".to_string(),
                    serde_json::json!({ "panelId": panel_id }),
                    window,
                    cx,
                );
            }
            PanelKeyAction::Custom { action, args } => {
                self.send_plugin_custom_action(action, args, window, cx);
            }
        }
    }

    /// 发送插件自定义面板动作（`ConfirmRequest::PluginAction`），不自动隐藏搜索窗口。
    /// 参数：action - 插件动作 id；args - 自定义参数 JSON；window/cx - GPUI 上下文。
    /// 返回：无。
    fn send_plugin_custom_action(
        &mut self,
        action: String,
        args: serde_json::Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(plugin_id) = self
            .panel
            .as_ref()
            .and_then(|panel| panel.plugin_id.clone())
        else {
            return;
        };
        if self.confirm_in_flight {
            return;
        }
        let payload = ConfirmRequest::PluginAction {
            plugin_id,
            action,
            args,
            generation: self.generation,
        };
        self.confirm_in_flight = true;
        let state = self.state.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = run_on_backend(confirm_backend(state, payload))
                .await
                .unwrap_or_else(Err);
            let _ = this.update_in(cx, |this, window, cx| {
                this.confirm_in_flight = false;
                this.apply_confirm_result(outcome, window, cx);
            });
        });
        self.confirm_task = Some(task);
    }

    /// 退出插件面板并复位前后端插件会话。
    /// 参数：window/cx - GPUI 上下文。
    /// 返回：无。
    fn exit_plugin_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = Mode::Search;
        self.panel = None;
        self.panel_interaction = None;
        self.panel_input_match = None;
        self.panel_query_dirty = false;
        self.panel_debounce_task = None;
        self.plugin_view = None;
        self.plugin_view_error = None;
        if let Some(plugin_ui) = &self.plugin_ui {
            plugin_ui.bridge().set_session(None, None);
        }
        self.state.get_session_dispatcher().reset_session(true);
        self.query.clear();
        self.set_input_text("", window, cx);
        self.submit_query(String::new(), false, window, cx);
        self.focus_input(window, cx);
    }

    /// Escape 语义：面板/参数退出，搜索有输入则清空，否则隐藏窗口。
    fn on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            Mode::InlineParam => self.exit_inline(window, cx),
            Mode::ParamPanel => self.exit_param(window, cx),
            Mode::PluginPanel | Mode::PluginImmersive => {
                self.exit_plugin_panel(window, cx);
            }
            Mode::Search => {
                if self.esc_hide_priority || self.query.is_empty() {
                    self.reset_local(window, cx);
                    self.host.hide_main_window();
                } else {
                    self.query.clear();
                    self.set_input_text("", window, cx);
                    self.submit_query(String::new(), false, window, cx);
                    self.focus_input(window, cx);
                }
            }
        }
    }

    /// 退出行内参数模式，恢复到触发词搜索。
    fn exit_inline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let trigger = self
            .inline
            .take()
            .map(|inline| inline.trigger_keyword)
            .unwrap_or_default();
        self.mode = Mode::Search;
        self.set_input_text(&trigger, window, cx);
        self.submit_query(trigger, false, window, cx);
        self.focus_input(window, cx);
    }

    /// 退出参数面板，回到空查询。
    fn exit_param(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.params = None;
        self.mode = Mode::Search;
        self.set_input_text("", window, cx);
        self.submit_query(String::new(), false, window, cx);
        self.focus_input(window, cx);
    }

    /// 上下选择候选并滚动到可见区域。
    pub(super) fn select_next(&mut self, cx: &mut Context<Self>) {
        if self.results.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.results.len();
        self.selected_action = 0;
        self.scroll.scroll_to_item(self.selected);
        cx.notify();
    }

    /// 向上选择候选。
    pub(super) fn select_prev(&mut self, cx: &mut Context<Self>) {
        if self.results.is_empty() {
            return;
        }
        self.selected = (self.selected + self.results.len() - 1) % self.results.len();
        self.selected_action = 0;
        self.scroll.scroll_to_item(self.selected);
        cx.notify();
    }

    /// 循环切换选中项的动作。
    pub(super) fn cycle_action(&mut self, delta: i32, cx: &mut Context<Self>) {
        let actions = self
            .results
            .get(self.selected)
            .map(|item| item.actions.len())
            .unwrap_or_else(|| {
                self.panel
                    .as_ref()
                    .map(|panel| panel.actions.len())
                    .unwrap_or(0)
            });
        if actions == 0 {
            return;
        }
        let current = self.selected_action as i32;
        self.selected_action = (current + delta).rem_euclid(actions as i32) as usize;
        cx.notify();
    }

    /// 通过动作 ID 执行当前插件面板动作。
    pub(super) fn confirm_panel_action(
        &mut self,
        action_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel.is_none() {
            return;
        }
        let payload = ConfirmRequest::Candidate {
            candidate_id: 0,
            action_id,
            query_text: self.query.clone(),
            user_args: Vec::new(),
            generation: self.generation,
            candidate_generation: self.candidate_generation,
        };
        self.reset_local(window, cx);
        self.host.hide_main_window();
        self.confirm_in_flight = true;
        let state = self.state.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = run_on_backend(confirm_backend(state, payload))
                .await
                .unwrap_or_else(Err);
            let _ = this.update_in(cx, |this, window, cx| {
                this.confirm_in_flight = false;
                this.apply_confirm_result(outcome, window, cx);
            });
        });
        self.confirm_task = Some(task);
    }

    /// 通过动作 ID 执行当前候选。
    pub(super) fn confirm_with_action(
        &mut self,
        action_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.results.get(self.selected) else {
            return;
        };
        let keep_visible = item.user_arg_count > 0 || item.target_type == "Plugin";
        let payload = ConfirmRequest::Candidate {
            candidate_id: item.id,
            action_id,
            query_text: self.query.clone(),
            user_args: Vec::new(),
            generation: self.generation,
            candidate_generation: self.candidate_generation,
        };
        if !keep_visible {
            self.reset_local(window, cx);
            self.host.hide_main_window();
        }
        self.confirm_in_flight = true;
        let state = self.state.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = run_on_backend(confirm_backend(state, payload))
                .await
                .unwrap_or_else(Err);
            let _ = this.update_in(cx, |this, window, cx| {
                this.confirm_in_flight = false;
                this.apply_confirm_result(outcome, window, cx);
            });
        });
        self.confirm_task = Some(task);
    }

    /// 读取选中项的快捷动作。
    fn action_shortcut(&self, event: &KeyDownEvent) -> Option<String> {
        self.results.get(self.selected).and_then(|item| {
            item.actions
                .iter()
                .find(|action| {
                    !action.shortcut_key.is_empty()
                        && self.matches_spec(&action.shortcut_key, event)
                })
                .map(|action| action.id.clone())
        })
    }

    /// Ctrl/Meta + 1..9 快捷动作。
    fn quick_action(&self, key: &str, secondary: bool) -> Option<String> {
        if !secondary {
            return None;
        }
        let digit = key.parse::<usize>().ok()?;
        if !(1..=9).contains(&digit) {
            return None;
        }
        let item = self.results.get(self.selected)?;
        item.actions.get(digit - 1).map(|action| action.id.clone())
    }

    /// 按键说明符匹配（Ctrl/Shift/Alt/Meta + 主键）。
    fn matches_spec(&self, spec: &str, event: &KeyDownEvent) -> bool {
        key_matches_spec(spec, &event.keystroke)
    }

    /// 设置主输入框文本。
    fn set_input_text(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |state, cx| state.set_value(value, window, cx));
    }

    /// 聚焦主输入框。
    pub(super) fn focus_input(&self, window: &mut Window, cx: &mut App) {
        let handle = self.input.read(cx).focus_handle(cx).clone();
        window.focus(&handle, cx);
    }

    /// 聚焦参数面板当前字段。
    fn focus_param_field(&self, window: &mut Window, cx: &mut App) {
        if let Some(params) = &self.params {
            if let Some(field) = params.fields.get(params.focused) {
                let handle = field.input.read(cx).focus_handle(cx).clone();
                window.focus(&handle, cx);
            }
        }
    }

    /// 参数面板上下/前后移动焦点。
    fn move_param_focus(&mut self, delta: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(params) = self.params.as_mut() else {
            return;
        };
        if params.fields.is_empty() {
            return;
        }
        let next = (params.focused as i32 + delta).rem_euclid(params.fields.len() as i32) as usize;
        params.focused = next;
        self.focus_param_field(window, cx);
        cx.notify();
    }

    /// 打开隐藏方式选择面板。
    pub(super) fn open_exclude(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.results.get(self.selected) else {
            return;
        };
        let options = match self
            .state
            .get_session_dispatcher()
            .candidate_exclude_options(item.id, self.candidate_generation)
        {
            Ok(options) => options,
            Err(error) => {
                self.status = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let keyword = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr(&self.state, "search.excludeKeywordPlaceholder"))
        });
        self.exclude = Some(ExcludeState {
            candidate_id: item.id,
            title: item.title.clone(),
            options,
            kind: ExclusionKind::Exact,
            keyword,
        });
        self.resize(window);
        cx.notify();
    }

    /// 在可用的隐藏方式间循环。
    fn move_exclude_kind(&mut self, delta: i32, cx: &mut Context<Self>) {
        let Some(exclude) = self.exclude.as_mut() else {
            return;
        };
        let kinds = available_exclude_kinds(&exclude.options);
        let current = kinds
            .iter()
            .position(|kind| *kind == exclude.kind)
            .unwrap_or(0) as i32;
        let next = (current + delta).rem_euclid(kinds.len() as i32) as usize;
        exclude.kind = kinds[next];
        cx.notify();
    }

    /// 提交隐藏规则并关闭面板。
    fn apply_exclude(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(exclude) = self.exclude.as_ref() else {
            return;
        };
        let keyword = exclude.keyword.read(cx).value().to_string();
        if exclude.kind == ExclusionKind::Contains && keyword.trim().is_empty() {
            return;
        }
        let candidate_id = exclude.candidate_id;
        let kind = exclude.kind;
        let candidate_generation = self.candidate_generation;
        let dispatcher = self.state.get_session_dispatcher().clone();
        self.exclude = None;
        self.host.hide_main_window();
        self.reset_local(window, cx);
        runtime::spawn(async move {
            if let Err(error) = dispatcher
                .exclude_candidate(candidate_id, candidate_generation, kind, &keyword)
                .await
            {
                tracing::warn!("隐藏候选项失败: {error}");
            }
        });
    }

    /// 窗口失焦：隐藏并复位会话。
    fn on_deactivated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        self.active = false;
        let already_clean = self.query.is_empty()
            && self.mode == Mode::Search
            && self.results.is_empty()
            && self.panel.is_none()
            && self.params.is_none()
            && self.inline.is_none();
        self.host.hide_main_window();
        if already_clean {
            return;
        }
        self.reset_local(window, cx);
        let state = self.state.clone();
        runtime::spawn(async move {
            kernel::on_search_bar_focus_lost(&state).await;
        });
    }

    /// 窗口重新激活：恢复输入焦点并加载常驻结果框。
    fn on_activated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active {
            return;
        }
        self.active = true;
        self.focus_input(window, cx);
        cx.defer_in(window, |this, window, cx| {
            this.focus_input(window, cx);
        });
        if self.mode == Mode::Search && self.query.is_empty() {
            self.submit_query(String::new(), false, window, cx);
        }
    }

    /// 清空所有本地会话状态与输入。
    fn reset_local(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query_seq = self.query_seq.wrapping_add(1);
        self.query.clear();
        self.results.clear();
        self.selected = 0;
        self.selected_action = 0;
        self.mode = Mode::Search;
        self.inline = None;
        self.params = None;
        self.panel = None;
        self.panel_interaction = None;
        self.panel_input_match = None;
        self.panel_query_dirty = false;
        self.panel_debounce_task = None;
        self.plugin_view = None;
        self.plugin_view_error = None;
        if let Some(plugin_ui) = &self.plugin_ui {
            plugin_ui.bridge().set_session(None, None);
        }
        self.exclude = None;
        self.confirm_in_flight = false;
        self.status = None;
        self.set_input_text("", window, cx);
        self.resize(window);
        cx.notify();
    }

    /// 按当前插件面板同步脚本视图与脚本可见会话。
    /// 参数：window/cx - GPUI 上下文。
    /// 返回：无；非第三方面板清空脚本视图。
    fn sync_plugin_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plugin_ui) = self.plugin_ui.clone() else {
            return;
        };
        let Some(panel) = self.panel.as_ref() else {
            self.plugin_view = None;
            self.plugin_view_error = None;
            plugin_ui.bridge().set_session(None, None);
            return;
        };
        let Some(plugin_id) = panel.plugin_id.clone() else {
            self.plugin_view = None;
            self.plugin_view_error = None;
            plugin_ui.bridge().set_session(None, None);
            return;
        };
        if !panel.panel_type.starts_with("third-party:") {
            self.plugin_view = None;
            self.plugin_view_error = None;
            plugin_ui.bridge().set_session(None, None);
            return;
        }
        let mode = match self.mode {
            Mode::PluginImmersive => "plugin_immersive",
            _ => "plugin_panel",
        };
        let actions: Vec<serde_json::Value> = panel
            .actions
            .iter()
            .map(|action| {
                serde_json::json!({
                    "id": action.id,
                    "label": action.label,
                    "isDefault": action.is_default,
                    "shortcutKey": action.shortcut_key,
                })
            })
            .collect();
        let panel_json = serde_json::json!({
            "panelType": panel.panel_type,
            "data": panel.data,
            "actions": actions,
        });
        plugin_ui.bridge().set_session(
            Some(&plugin_id),
            Some(session_snapshot(&plugin_id, mode, &self.query, &panel_json)),
        );
        if self
            .plugin_view
            .as_ref()
            .is_some_and(|view| view.plugin_id == plugin_id)
        {
            if let Some(view) = &self.plugin_view {
                view.refresh(cx);
            }
            return;
        }
        match plugin_ui.load_view(&plugin_id, Surface::Panel, window, cx) {
            Ok(view) => {
                self.plugin_view = Some(PluginView { plugin_id, view });
                self.plugin_view_error = None;
                cx.notify();
            }
            Err(error) => {
                self.plugin_view = None;
                self.plugin_view_error = Some(error);
                cx.notify();
            }
        }
    }

    /// 处理宿主事件。
    fn on_host_event(&mut self, event: HostEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            HostEvent::IconUpdated {
                candidate_generation,
                id,
                icon,
            } => {
                if candidate_generation != self.candidate_generation {
                    return;
                }
                if let Some(item) = self.results.iter_mut().find(|item| item.id == id) {
                    item.icon = decode_icon(&icon);
                    cx.notify();
                }
            }
            HostEvent::CandidatesReady => {
                if self.mode == Mode::Search {
                    self.submit_query(self.query.clone(), false, window, cx);
                }
            }
            HostEvent::MainWindowShown => {
                self.active = true;
                self.focus_input(window, cx);
                cx.defer_in(window, |this, window, cx| {
                    this.focus_input(window, cx);
                });
                if self.mode == Mode::Search && self.query.is_empty() {
                    self.submit_query(String::new(), false, window, cx);
                }
            }
            HostEvent::ConfigChanged {
                component_id,
                component_type,
            } => {
                if component_id == "window-behavior-config" {
                    self.reload_settings();
                }
                if component_id == "appearance-config" {
                    self.sync_appearance(window, cx);
                }
                if component_type == "ExclusionRule" && self.mode == Mode::Search {
                    self.submit_query(self.query.clone(), false, window, cx);
                }
            }
            HostEvent::SessionState(event) => {
                if let Some(generation) = event.get("generation").and_then(|value| value.as_u64()) {
                    self.generation = self.generation.max(generation);
                }
                let kind = event.get("kind").and_then(|value| value.as_str());
                let view = event.get("view").and_then(|value| value.as_str());
                if kind == Some("host") && view == Some("none") {
                    self.reset_local(window, cx);
                    return;
                }
                if kind == Some("plugin") {
                    self.panel_interaction = event
                        .get("interaction")
                        .cloned()
                        .and_then(|value| serde_json::from_value::<PanelInteraction>(value).ok());
                    self.panel_input_match = PanelInputMatch::from_json(event.get("inputMatch"));
                    if let Some(content) =
                        event.get("panelContent").filter(|value| !value.is_null())
                    {
                        let panel_type = content
                            .get("panelType")
                            .and_then(|value| value.as_str())
                            .unwrap_or_default()
                            .to_string();
                        let data = content
                            .get("data")
                            .cloned()
                            .unwrap_or(serde_json::Value::Null);
                        let icon = PanelState::decode_panel_icon(&data);
                        let mut actions = actions_from_json(content.get("actions"));
                        for action in &mut actions {
                            action.label = tr(&self.state, &action.label);
                        }
                        let plugin_id = event
                            .get("pluginId")
                            .and_then(|value| value.as_str())
                            .map(str::to_string);
                        self.mode = if view == Some("pluginImmersive") {
                            Mode::PluginImmersive
                        } else {
                            Mode::PluginPanel
                        };
                        self.panel = Some(PanelState {
                            panel_type,
                            data,
                            actions,
                            plugin_id,
                            icon,
                        });
                        self.panel_query_dirty = false;
                        self.panel_debounce_task = None;
                        self.results.clear();
                        self.query.clear();
                        self.set_input_text("", window, cx);
                        self.selected = 0;
                        self.selected_action = 0;
                        self.sync_plugin_view(window, cx);
                        self.resize(window);
                        cx.notify();
                    }
                }
            }
            HostEvent::PluginInstalled {
                plugin_id,
                name,
                version,
            } => {
                tracing::debug!("插件已安装: {plugin_id} {name} {version}");
                let matches_current = self
                    .plugin_view
                    .as_ref()
                    .is_some_and(|view| view.plugin_id == plugin_id)
                    || self
                        .panel
                        .as_ref()
                        .and_then(|panel| panel.plugin_id.as_deref())
                        == Some(plugin_id.as_str());
                if matches_current {
                    self.plugin_view = None;
                    self.plugin_view_error = None;
                    self.sync_plugin_view(window, cx);
                }
            }
            HostEvent::PluginUninstalled { plugin_id } => {
                tracing::debug!("插件已卸载: {plugin_id}");
                let matches_current = self
                    .plugin_view
                    .as_ref()
                    .is_some_and(|view| view.plugin_id == plugin_id)
                    || self
                        .panel
                        .as_ref()
                        .and_then(|panel| panel.plugin_id.as_deref())
                        == Some(plugin_id.as_str());
                if matches_current {
                    self.plugin_view = None;
                    self.plugin_view_error = Some(tr(&self.state, "search.pluginUninstalled"));
                    if let Some(plugin_ui) = &self.plugin_ui {
                        plugin_ui.bridge().set_session(None, None);
                    }
                    cx.notify();
                }
            }
            HostEvent::PluginAction {
                plugin_id,
                action_id,
            } => {
                if self
                    .panel
                    .as_ref()
                    .and_then(|panel| panel.plugin_id.as_deref())
                    == Some(plugin_id.as_str())
                {
                    self.confirm_panel_action(action_id, window, cx);
                }
            }
            HostEvent::InspectorStateUpdated => {}
            HostEvent::SystemThemeChanged => {
                self.sync_appearance(window, cx);
            }
        }
    }

    /// 同步全局主题、搜索窗独立配色、尺寸、占位符与背景图片缓存。
    fn sync_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_dark = theme::apply_global_theme(&self.state, &self.host, cx);
        let config = self.state.get_config_manager();
        self.metrics = Metrics::from_config(&config);
        self.palette = SearchPalette::from_config(&config, self.is_dark);
        let placeholder = search_placeholder(&self.state, &config);
        self.input.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx)
        });
        self.sync_bg_image(window, cx);
        self.resize(window);
        cx.notify();
    }

    /// 按当前明暗模式同步加载搜索窗背景图；为空时清空，路径未变时跳过重复解码。
    fn sync_bg_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.metrics.active_bg_image(self.is_dark).to_string();
        if source == self.bg_image_source {
            return;
        }
        self.bg_image_source = source.clone();
        self.bg_image_seq = self.bg_image_seq.wrapping_add(1);
        let seq = self.bg_image_seq;
        if source.is_empty() {
            self.bg_image = None;
            return;
        }
        if source.starts_with("data:") {
            self.bg_image = decode_icon(&source);
            return;
        }
        if source.starts_with("http://") || source.starts_with("https://") {
            self.bg_image = None;
            return;
        }
        let handle = self.state.get_core_handle();
        let (sender, receiver) = oneshot::channel();
        runtime::spawn(async move {
            let image = handle
                .resource_get(&source)
                .await
                .ok()
                .and_then(decode_image_bytes);
            let _ = sender.send(image);
        });
        cx.spawn_in(window, async move |this, cx| {
            let image = receiver.await.ok().flatten();
            let _ = this.update_in(cx, |this, _window, cx| {
                if this.bg_image_seq != seq {
                    return;
                }
                this.bg_image = image;
                cx.notify();
            });
        })
        .detach();
    }

    /// 当前是否处于无内容折叠态（空查询、未开主页且无结果/排除面板）。
    pub(super) fn is_collapsed(&self) -> bool {
        self.mode == Mode::Search
            && self.exclude.is_none()
            && self.results.is_empty()
            && self.query.is_empty()
            && !self.home_enabled
    }

    /// 当前是否应渲染底栏（与 G2 底部色带共享唯一判定）。
    pub(super) fn should_show_footer(&self) -> bool {
        self.mode == Mode::Search
            && self.exclude.is_none()
            && self.metrics.footer_height > 0.0
            && !(self.query.is_empty() && !self.home_enabled && self.results.is_empty())
    }

    /// 是否启用了窗口拖拽定位模式。
    pub(super) fn drag_window_enabled(&self) -> bool {
        bool_setting(
            &self.state.get_config_manager(),
            "window-behavior-config",
            "is_enable_drag_window",
        )
    }

    /// 按内容计算窗口高度并下发尺寸。
    pub(super) fn resize(&mut self, window: &mut Window) {
        let param_fields = self
            .params
            .as_ref()
            .map(|params| params.fields.len())
            .unwrap_or(0);
        let height = compute_window_height(
            self.mode,
            &self.metrics,
            self.results.len(),
            self.query.is_empty(),
            self.home_enabled,
            self.exclude.is_some(),
            param_fields,
        );
        window.resize(size(px(self.metrics.width), px(height)));
    }
}

/// 在全局 Tokio runtime 上执行内核异步调用，再把结果送回 GPUI 前台任务。
///
/// 参数：future - 需要 Tokio reactor 的内核 future。
/// 返回：内核结果；后台任务被取消时返回错误字符串。
async fn run_on_backend<F, T>(future: F) -> Result<T, String>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let (sender, receiver) = oneshot::channel();
    runtime::spawn(async move {
        let _ = sender.send(future.await);
    });
    receiver.await.map_err(|_| "后台内核任务已终止".to_string())
}

/// 后台执行一次查询并转换图标。
async fn query_backend(
    state: Arc<AppState>,
    raw_query: String,
    confirm: bool,
) -> Result<QueryOutcome, String> {
    let dispatcher = state.get_session_dispatcher().clone();
    let host_api = state.get_host_api();
    let trace_id = generate_trace_id();
    let query = Query {
        id: trace_id.clone(),
        raw_query: raw_query.clone(),
        search_term: raw_query.to_lowercase(),
        confirm,
    };
    let routed = dispatcher
        .route_query_ui(&trace_id, &query)
        .await
        .map_err(|error| error.to_string())?;
    let generation = routed.generation;
    let candidate_generation = dispatcher.get_candidates_generation();

    match routed.response {
        QueryResponse::List { results } => {
            let mut items = Vec::with_capacity(results.len());
            let mut pending = Vec::new();
            for item in results {
                let icon = match host_api.get_icon(&item.icon, CacheLevel::CacheOnly).await {
                    Ok(data) => decode_icon(&ImageUtils::to_data_url(&data)),
                    Err(_) => {
                        pending.push((item.id, item.icon.clone()));
                        None
                    }
                };
                let mut mapped = SearchItem::from_list_item(item, icon);
                for action in &mut mapped.actions {
                    action.label = tr(&state, &action.label);
                }
                items.push(mapped);
            }
            Ok(QueryOutcome {
                generation,
                candidate_generation,
                mode: Mode::Search,
                results: items,
                inline: None,
                panel: None,
                pending_icons: pending,
            })
        }
        QueryResponse::Empty => Ok(QueryOutcome {
            generation,
            candidate_generation,
            mode: Mode::Search,
            results: Vec::new(),
            inline: None,
            panel: None,
            pending_icons: Vec::new(),
        }),
        QueryResponse::CustomPanel {
            panel_type,
            data,
            actions,
            keep_search_bar,
        } => {
            let kind = routed
                .plugin_id
                .as_deref()
                .and_then(|id| {
                    dispatcher
                        .plugin_registry()
                        .get_metadata(id)
                        .map(|metadata| metadata.kind)
                })
                .unwrap_or(PluginKind::Builtin);
            let panel_type =
                SessionDispatcher::normalize_panel_type(&routed.plugin_id, kind, &panel_type);
            let icon = PanelState::decode_panel_icon(&data);
            Ok(QueryOutcome {
                generation,
                candidate_generation,
                mode: if keep_search_bar {
                    Mode::PluginPanel
                } else {
                    Mode::PluginImmersive
                },
                results: Vec::new(),
                inline: None,
                panel: Some(PanelState {
                    panel_type,
                    data,
                    actions: actions
                        .into_iter()
                        .map(|action| {
                            let mut info = ActionInfo::from(action);
                            info.label = tr(&state, &info.label);
                            info
                        })
                        .collect(),
                    plugin_id: routed.plugin_id,
                    icon,
                }),
                pending_icons: Vec::new(),
            })
        }
        QueryResponse::InlineParam {
            candidate_id,
            trigger_keyword,
            user_arg_count,
        } => Ok(QueryOutcome {
            generation,
            candidate_generation,
            mode: Mode::InlineParam,
            results: Vec::new(),
            inline: Some(InlineState {
                candidate_id,
                trigger_keyword,
                user_arg_count,
            }),
            panel: None,
            pending_icons: Vec::new(),
        }),
    }
}

/// 后台执行一次确认。
async fn confirm_backend(
    state: Arc<AppState>,
    request: ConfirmRequest,
) -> Result<RoutedConfirm, String> {
    let trace_id = generate_trace_id();
    state
        .get_session_dispatcher()
        .route_confirm(&trace_id, request)
        .await
        .map_err(|error| error.to_string())
}

/// 把 JSON 动作数组解析为展示动作。
fn actions_from_json(value: Option<&serde_json::Value>) -> Vec<ActionInfo> {
    value
        .and_then(|value| value.as_array())
        .map(|actions| {
            actions
                .iter()
                .filter_map(|action| {
                    Some(ActionInfo {
                        id: action.get("id")?.as_str()?.to_string(),
                        label: action.get("label")?.as_str()?.to_string(),
                        is_default: action
                            .get("isDefault")
                            .and_then(|value| value.as_bool())
                            .unwrap_or(false),
                        shortcut_key: action
                            .get("shortcutKey")
                            .and_then(|value| value.as_str())
                            .unwrap_or_default()
                            .to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 读取配置中的布尔项。
fn bool_setting(config: &ConfigManager, component: &str, key: &str) -> bool {
    config
        .get_component_setting(component, key)
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

/// 读取配置中的字符串项。
fn string_setting(config: &ConfigManager, component: &str, key: &str) -> Option<String> {
    config
        .get_component_setting(component, key)
        .and_then(|value| value.as_str().map(str::to_string))
}

/// 读取配置中的数值项。
fn metric(config: &ConfigManager, component: &str, key: &str, fallback: f64) -> f64 {
    config
        .get_component_setting(component, key)
        .and_then(|value| value.as_f64())
        .filter(|value| value.is_finite())
        .unwrap_or(fallback)
}

/// 按当前界面语言取文案。
pub(super) fn tr(state: &AppState, key: &str) -> String {
    let i18n = state.get_i18n_manager();
    i18n.t(&i18n.current_language(), key)
}

/// 读取搜索栏占位符文案，缺失或为空时回退至默认多语言提示。
fn search_placeholder(state: &AppState, config: &ConfigManager) -> String {
    config
        .get_component_setting("appearance-config", "search_bar_placeholder")
        .and_then(|value| value.as_str().map(str::to_string))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| tr(state, "search.placeholder"))
}

/// 按插件交互契约查找首个匹配当前按键的声明式动作。
/// 参数：interaction - 当前插件面板交互策略；keystroke - GPUI 按键事件。
/// 返回：命中的按键动作；未声明时返回 None（由调用方放行给子视图）。
pub(super) fn find_panel_key_action<'a>(
    interaction: &'a PanelInteraction,
    keystroke: &Keystroke,
) -> Option<&'a PanelKeyAction> {
    interaction
        .bindings
        .iter()
        .find(|binding| key_matches_spec(&binding.key, keystroke))
        .map(|binding| &binding.action)
}

/// 按键说明符匹配（Ctrl/Shift/Alt/Meta + 主键）。
/// 参数：spec - 按键规格（如 `"Enter"`、`"Ctrl+Enter"`、`"Escape"`）；keystroke - GPUI 按键。
/// 返回：修饰键与主键完全匹配时返回 true。
pub(super) fn key_matches_spec(spec: &str, keystroke: &Keystroke) -> bool {
    let mut parts: Vec<&str> = spec.split('+').collect();
    let Some(main) = parts.pop() else {
        return false;
    };
    let mut ctrl = false;
    let mut shift = false;
    let mut alt = false;
    let mut meta = false;
    for modifier in parts {
        match modifier.to_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "shift" => shift = true,
            "alt" => alt = true,
            "meta" | "super" | "cmd" | "win" => meta = true,
            _ => return false,
        }
    }
    let mods = keystroke.modifiers;
    if mods.control != ctrl || mods.shift != shift || mods.alt != alt || mods.platform != meta {
        return false;
    }
    let key = normalize_key(main);
    normalize_key(&keystroke.key) == key
        || keystroke
            .key_char
            .as_deref()
            .map(normalize_key)
            .is_some_and(|typed| typed == key)
}

/// 归一化按键名，兼容配置里的 ArrowUp/Space/Esc 写法。
fn normalize_key(key: &str) -> String {
    match key.to_lowercase().as_str() {
        "arrowup" | "up" => "up".to_string(),
        "arrowdown" | "down" => "down".to_string(),
        "arrowleft" | "left" => "left".to_string(),
        "arrowright" | "right" => "right".to_string(),
        "escape" | "esc" => "escape".to_string(),
        "space" | "spacebar" => "space".to_string(),
        "return" | "enter" => "enter".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::ObjectFit;

    #[test]
    fn metrics_computes_clamped_search_font_and_bg_fit() {
        let config = ConfigManager::new(std::path::PathBuf::new());
        let metrics = Metrics::from_config(&config);
        assert_eq!(metrics.width, 680.0);
        assert_eq!(metrics.search_bar_height, 58.0);
        assert_eq!(metrics.search_bar_font_size, 18.0);
        assert_eq!(metrics.search_bar_line_height, 24.0);
        assert_eq!(metrics.item_height, 48.0);
        assert_eq!(metrics.icon_size, 28.0);
        assert_eq!(metrics.footer_height, 36.0);
        assert!(metrics.show_subtitle);
        assert_eq!(metrics.corner_radius, 12.0);
        assert!(matches!(parse_bg_fit("cover"), ObjectFit::Cover));
        assert!(matches!(parse_bg_fit("contain"), ObjectFit::Contain));
        assert!(matches!(parse_bg_fit("auto"), ObjectFit::None));
        assert_eq!(compute_search_bar_font_size(40.0, 0.3), 14.0);
        assert_eq!(compute_search_bar_font_size(120.0, 0.8), 26.0);
        assert_eq!(compute_search_bar_line_height(18.0, 58.0), 24.0);
        assert_eq!(compute_search_bar_line_height(26.0, 40.0), 30.0);
    }

    #[test]
    fn window_height_collapses_on_idle_empty_query() {
        let config = ConfigManager::new(std::path::PathBuf::new());
        let metrics = Metrics::from_config(&config);
        let h = compute_window_height(Mode::Search, &metrics, 0, true, false, false, 0);
        assert_eq!(h, metrics.search_bar_height + 2.0);
    }

    #[test]
    fn window_height_omits_footer_when_footer_height_zero() {
        let config = ConfigManager::new(std::path::PathBuf::new());
        let mut metrics = Metrics::from_config(&config);
        metrics.footer_height = 0.0;
        let h = compute_window_height(Mode::Search, &metrics, 3, false, false, false, 0);
        let expected =
            2.0 + metrics.search_bar_height + 1.0 + 12.0 + 3.0 * (metrics.item_height + 2.0);
        assert_eq!(h, expected);
    }

    #[test]
    fn window_height_shows_compact_empty_state_for_unmatched_query() {
        let config = ConfigManager::new(std::path::PathBuf::new());
        let metrics = Metrics::from_config(&config);
        let h = compute_window_height(Mode::Search, &metrics, 0, false, false, false, 0);
        let expected = 2.0 + metrics.search_bar_height + 1.0 + 72.0 + 1.0 + metrics.footer_height;
        assert_eq!(h, expected);
    }

    #[test]
    fn panel_key_action_matches_bindings_and_propagates_undeclared_keys() {
        let interaction: PanelInteraction = serde_json::from_value(serde_json::json!({
            "queryTrigger": "onEnter",
            "queryDebounceMs": 350,
            "bindings": [
                { "key": "Enter", "action": { "kind": "confirm" } },
                { "key": "Shift+Enter", "action": { "kind": "executeAction", "actionId": "open" } },
                { "key": "Ctrl+Enter", "action": { "kind": "custom", "action": "copy_all", "args": { "format": "text" } } },
                { "key": "Escape", "action": { "kind": "goBack" } },
                { "key": "Alt+P", "action": { "kind": "gotoPanel", "panelId": "detail" } }
            ]
        }))
        .expect("deserialize PanelInteraction");
        assert_eq!(interaction.query_trigger, PanelQueryTrigger::OnEnter);
        assert_eq!(interaction.query_debounce_ms, 350);

        let enter = Keystroke::parse("enter").expect("enter keystroke");
        assert_eq!(
            find_panel_key_action(&interaction, &enter),
            Some(&PanelKeyAction::Confirm)
        );

        let shift_enter = Keystroke::parse("shift-enter").expect("shift-enter keystroke");
        assert_eq!(
            find_panel_key_action(&interaction, &shift_enter),
            Some(&PanelKeyAction::ExecuteAction {
                action_id: Some("open".to_string())
            })
        );

        let ctrl_enter = Keystroke::parse("ctrl-enter").expect("ctrl-enter keystroke");
        assert_eq!(
            find_panel_key_action(&interaction, &ctrl_enter),
            Some(&PanelKeyAction::Custom {
                action: "copy_all".to_string(),
                args: serde_json::json!({ "format": "text" }),
            })
        );

        let escape = Keystroke::parse("escape").expect("escape keystroke");
        assert_eq!(
            find_panel_key_action(&interaction, &escape),
            Some(&PanelKeyAction::GoBack)
        );

        let alt_p = Keystroke::parse("alt-p").expect("alt-p keystroke");
        assert_eq!(
            find_panel_key_action(&interaction, &alt_p),
            Some(&PanelKeyAction::GotoPanel {
                panel_id: "detail".to_string()
            })
        );

        // 未声明的按键返回 None，确保透传给 gpui-shell 脚本视图
        let tab = Keystroke::parse("tab").expect("tab keystroke");
        assert_eq!(find_panel_key_action(&interaction, &tab), None);
        let arrow_down = Keystroke::parse("down").expect("down keystroke");
        assert_eq!(find_panel_key_action(&interaction, &arrow_down), None);

        // 脚本完全接管按键时（空 bindings），Enter/Escape 也不被宿主截获
        let empty = PanelInteraction {
            bindings: Vec::new(),
            ..PanelInteraction::default()
        };
        assert_eq!(find_panel_key_action(&empty, &enter), None);
        assert_eq!(find_panel_key_action(&empty, &escape), None);
    }
}
