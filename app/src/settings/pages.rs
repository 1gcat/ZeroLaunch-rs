//! 设置次级页面渲染：搜索管道、插件管理、插件设置、插件市场、关于、AI 助手、调试检查器。
//!
//! 统一遵循「纯墨灰阶 × 朱砂红」与 GPUI Kit 桌面规范：
//! - 全部间距、尺寸与字阶基于 `rem` 与主题语义 token；
//! - 零卡片套娃与彩色糖果胶囊，用 1px 细线与清晰字阶建立层次；
//! - 应用内动作使用 `Button`，外部 URL 使用 `Link`，选中态纯中性灰。

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::link::Link;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, rems, AnyElement, Context, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement as _, Styled, Window,
};
use zerolaunch_plugin_api::plugin::PluginKind;

use super::view::{pipeline_type_key, Category, SettingsView};

impl SettingsView {
    /// 搜索管道：可折叠细线步骤带 + 底线分组页签 + 左右主从面板。
    pub(super) fn render_pipeline(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const GROUPS: [(&str, &str); 8] = [
            ("DataSource", "settings.dataSource"),
            ("KeywordOptimizer", "settings.contentProcessor"),
            ("KeywordInjector", "settings.keywordInjector"),
            ("BiasRule", "settings.biasRule"),
            ("ExclusionRule", "settings.exclusionRule"),
            ("SearchEngine", "settings.searchEngine"),
            ("ScoreBooster", "settings.scoreBooster"),
            ("ActionExecutor", "settings.actionExecutor"),
        ];
        const STEPS: [(&str, &str); 8] = [
            (
                "settings.dataSource",
                "settings.pipelineFlow.steps.dataSource",
            ),
            (
                "settings.contentProcessor",
                "settings.pipelineFlow.steps.contentProcessor",
            ),
            (
                "settings.keywordInjector",
                "settings.pipelineFlow.steps.keywordInjector",
            ),
            ("settings.biasRule", "settings.pipelineFlow.steps.biasRule"),
            (
                "settings.exclusionRule",
                "settings.pipelineFlow.steps.exclusionRule",
            ),
            (
                "settings.searchEngine",
                "settings.pipelineFlow.steps.searchEngine",
            ),
            (
                "settings.scoreBooster",
                "settings.pipelineFlow.steps.scoreBooster",
            ),
            (
                "settings.actionExecutor",
                "settings.pipelineFlow.steps.actionExecutor",
            ),
        ];

        let active = self.pipeline_group().to_string();
        let items = self
            .category_components(Category::Pipeline)
            .into_iter()
            .filter(|item| pipeline_type_key(&item.component_type) == active)
            .collect::<Vec<_>>();
        let selected_in_group = self
            .selected_component()
            .is_some_and(|id| items.iter().any(|item| item.component_id == id));
        let expanded = self.pipeline_flow_expanded();
        let groups = GROUPS
            .into_iter()
            .map(|(key, label)| (key, self.tr(label)))
            .collect::<Vec<_>>();
        let steps = STEPS
            .into_iter()
            .map(|(label, desc)| (self.tr(label), self.tr(desc)))
            .collect::<Vec<_>>();
        let title = self.tr("settings.sidebar.pipeline");
        let flow_title = self.tr("settings.pipelineFlow.title");
        let empty_text = self.tr("settings.selectComponent");
        let group_label = groups
            .iter()
            .find(|(key, _)| *key == active)
            .map(|(_, label)| label.clone())
            .unwrap_or_default();

        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let secondary = cx.theme().secondary;
        let list_hover = cx.theme().list_hover;
        let sidebar_accent = cx.theme().sidebar_accent;
        let radius = cx.theme().radius;
        let radius_lg = cx.theme().radius_lg;
        let mono = cx.theme().mono_font_family.clone();

        let detail = if selected_in_group {
            self.render_component_page_with_chrome(window, cx, false)
        } else {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .p_6()
                .child(div().text_sm().text_color(muted).child(empty_text))
                .into_any_element()
        };

        let flow = v_flex()
            .border_1()
            .border_color(border)
            .rounded(radius_lg)
            .bg(secondary)
            .child(
                h_flex()
                    .id("pipeline-flow-toggle")
                    .px_3()
                    .py_2p5()
                    .gap_2()
                    .items_center()
                    .rounded(radius_lg)
                    .hover(move |style| style.bg(list_hover))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_pipeline_flow(cx)))
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .small()
                        .text_color(muted),
                    )
                    .child(div().text_sm().font_medium().child(flow_title)),
            )
            .when(expanded, |this| {
                this.child(
                    h_flex()
                        .flex_wrap()
                        .items_start()
                        .gap_x_4()
                        .gap_y_3()
                        .px_3()
                        .py_3()
                        .border_t_1()
                        .border_color(border)
                        .children(steps.into_iter().enumerate().map(|(index, (label, desc))| {
                            v_flex()
                                .gap_1()
                                .w_48()
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_baseline()
                                        .child(
                                            div()
                                                .font_family(mono.clone())
                                                .text_xs()
                                                .text_color(muted)
                                                .child(format!("{:02}", index + 1)),
                                        )
                                        .child(div().text_sm().font_medium().child(label)),
                                )
                                .child(div().text_xs().text_color(muted).child(desc))
                                .into_any_element()
                        })),
                )
            });

        let group_keys: Vec<&'static str> = groups.iter().map(|(key, _)| *key).collect();
        let active_ix = group_keys
            .iter()
            .position(|key| *key == active)
            .unwrap_or(0);
        let tabs = TabBar::new("pipeline-group-tabs")
            .underline()
            .menu(true)
            .w_full()
            .selected_index(active_ix)
            .children(groups.into_iter().map(|(_, label)| Tab::new().label(label)))
            .on_click(cx.listener(move |this, ix: &usize, _, cx| {
                if let Some(key) = group_keys.get(*ix) {
                    this.set_pipeline_group(key, cx);
                }
            }));

        let mut list = v_flex().gap_0p5().p_1p5();
        for item in &items {
            let id = item.component_id.clone();
            let name = self.tr(&item.component_name);
            let enabled = item.enabled;
            let selected = self.selected_component() == Some(id.as_str());
            let switch_id = id.clone();
            list = list.child(
                h_flex()
                    .id(format!("pipeline-item-{id}"))
                    .min_h_12()
                    .px_2p5()
                    .py_2()
                    .gap_2p5()
                    .items_center()
                    .rounded(radius)
                    .when(selected, |this| this.bg(sidebar_accent))
                    .when(!selected, |this| {
                        this.hover(move |style| style.bg(list_hover))
                    })
                    .when(!enabled, |this| this.opacity(0.55))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.select_component(&id, None, window, cx);
                        }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .when(selected, |this| this.font_semibold())
                                    .when(!selected, |this| this.font_medium())
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .font_family(mono.clone())
                                    .text_xs()
                                    .text_color(muted)
                                    .child(item.component_id.clone()),
                            ),
                    )
                    .child(
                        Switch::new(format!("pipeline-switch-{switch_id}"))
                            .checked(enabled)
                            .small()
                            .accessibility_label(name)
                            .on_change(cx.listener(move |this, checked, _, cx| {
                                this.set_component_enabled(&switch_id, *checked, cx);
                            })),
                    ),
            );
        }

        v_flex()
            .size_full()
            .min_h_0()
            .px_6()
            .pt_5()
            .pb_5()
            .gap_4()
            .child(div().text_lg().font_semibold().child(title))
            .child(flow)
            .child(tabs)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .border_1()
                    .border_color(border)
                    .rounded(radius_lg)
                    .overflow_hidden()
                    .child(
                        v_flex()
                            .w_56()
                            .flex_shrink_0()
                            .h_full()
                            .min_h_0()
                            .border_r_1()
                            .border_color(border)
                            .child(
                                h_flex()
                                    .h_9()
                                    .px_3()
                                    .items_center()
                                    .bg(secondary)
                                    .border_b_1()
                                    .border_color(border)
                                    .child(div().text_xs().font_semibold().child(group_label))
                                    .child(div().flex_1())
                                    .child(
                                        div()
                                            .font_family(mono)
                                            .text_xs()
                                            .text_color(muted)
                                            .child(items.len().to_string()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scrollbar()
                                    .id("pipeline-list")
                                    .child(list),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .h_full()
                            .overflow_y_scrollbar()
                            .child(detail),
                    ),
            )
            .into_any_element()
    }

    /// 插件管理页：自适应按钮 + 细线表格 + 等宽日志抽屉。
    pub(super) fn render_plugins(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let fg = cx.theme().foreground;
        let secondary = cx.theme().secondary;
        let radius_lg = cx.theme().radius_lg;
        let mono = cx.theme().mono_font_family.clone();

        let mut page = v_flex().w_full().px_6().pt_5().pb_6().gap_4().child(
            h_flex()
                .pb_3()
                .border_b_1()
                .border_color(border)
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_lg()
                        .font_semibold()
                        .child(self.tr("settings.thirdPartyPlugins.title")),
                )
                .child(div().flex_1())
                .child(
                    Button::new("settings-plugin-install")
                        .label(self.tr("settings.thirdPartyPlugins.installFromFile"))
                        .outline()
                        .on_click(cx.listener(|this, _, window, cx| this.pick_plugin(window, cx))),
                )
                .child(
                    Button::new("settings-plugin-refresh")
                        .label(self.tr("settings.retry"))
                        .outline()
                        .on_click(cx.listener(|this, _, _, cx| this.reload_plugins(cx))),
                ),
        );

        if let Some((plugin_id, text)) = self.plugin_logs() {
            page = page.child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .rounded(radius_lg)
                    .bg(secondary)
                    .border_1()
                    .border_color(border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_xs()
                                    .font_medium()
                                    .child(format!(
                                        "{}: {plugin_id}",
                                        self.tr("settings.thirdPartyPlugins.logsTitle")
                                    )),
                            )
                            .child(div().flex_1())
                            .child(
                                Button::new("settings-close-logs")
                                    .label(self.tr("settings.cancel"))
                                    .outline()
                                    .small()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.close_plugin_logs(cx)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .max_h_48()
                            .overflow_y_scrollbar()
                            .font_family(mono.clone())
                            .text_xs()
                            .text_color(muted)
                            .child(text.clone()),
                    ),
            );
        }

        if self.plugins().is_empty() {
            return page
                .child(
                    div()
                        .py_6()
                        .text_sm()
                        .text_color(muted)
                        .child(self.tr("settings.thirdPartyPlugins.empty")),
                )
                .into_any_element();
        }

        let mut table = v_flex()
            .border_1()
            .border_color(border)
            .rounded(radius_lg)
            .overflow_hidden()
            .child(
                h_flex()
                    .h_9()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .bg(secondary)
                    .border_b_1()
                    .border_color(border)
                    .text_xs()
                    .font_semibold()
                    .text_color(muted)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.tr("settings.thirdPartyPlugins.colName")),
                    )
                    .child(
                        div()
                            .w(rems(3.5))
                            .flex_shrink_0()
                            .truncate()
                            .child(self.tr("settings.thirdPartyPlugins.colVersion")),
                    )
                    .child(
                        div()
                            .w_16()
                            .flex_shrink_0()
                            .truncate()
                            .child(self.tr("settings.thirdPartyPlugins.colAuthor")),
                    )
                    .child(
                        div()
                            .w(rems(3.5))
                            .flex_shrink_0()
                            .truncate()
                            .child(self.tr("settings.thirdPartyPlugins.colState")),
                    )
                    .child(
                        div()
                            .w_12()
                            .flex_shrink_0()
                            .truncate()
                            .child(self.tr("settings.thirdPartyPlugins.colEnabled")),
                    )
                    .child(div().w(rems(14.)).flex_shrink_0()),
            );

        let plugins = self.plugins().to_vec();
        let total = plugins.len();
        for (idx, plugin) in plugins.into_iter().enumerate() {
            let id = plugin.plugin_id.clone();
            let is_third_party = plugin.kind == PluginKind::ThirdParty;
            let pending_uninstall = self.pending_uninstall() == Some(id.as_str());
            let name = self.tr(&plugin.name);
            let description = self.tr(&plugin.description);
            let version = if plugin.version.is_empty() {
                String::new()
            } else {
                format!("v{}", plugin.version)
            };
            let author = if is_third_party {
                plugin.author.clone()
            } else {
                self.tr("settings.thirdPartyPlugins.builtin")
            };
            let state_text = if is_third_party {
                plugin_state_label(&plugin.state, self)
            } else {
                self.tr(if plugin.enabled {
                    "settings.enabled"
                } else {
                    "settings.disabled"
                })
            };
            let state_fg = if plugin.enabled { fg } else { muted };
            let mut actions = h_flex()
                .w(rems(14.))
                .flex_shrink_0()
                .flex_wrap()
                .gap_1p5()
                .items_center()
                .justify_end();
            if is_third_party {
                actions = actions
                    .child(
                        Button::new(format!("plugin-settings-{id}"))
                            .label(self.tr("settings.thirdPartyPlugins.settings"))
                            .outline()
                            .small()
                            .compact()
                            .on_click(cx.listener({
                                let plugin = plugin.clone();
                                move |this, _, window, cx| {
                                    this.open_plugin_settings(plugin.clone(), window, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new(format!("plugin-logs-{id}"))
                            .label(self.tr("settings.thirdPartyPlugins.logs"))
                            .outline()
                            .small()
                            .compact()
                            .on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, _, cx| this.show_plugin_logs(&id, cx)
                            })),
                    )
                    .child(
                        Button::new(format!("plugin-reload-{id}"))
                            .label(self.tr("settings.thirdPartyPlugins.reload"))
                            .outline()
                            .small()
                            .compact()
                            .on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, window, cx| {
                                    this.reload_plugin(id.clone(), window, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new(format!("plugin-uninstall-{id}"))
                            .label(if pending_uninstall {
                                self.tr("settings.resetConfirmPositive")
                            } else {
                                self.tr("settings.thirdPartyPlugins.uninstall")
                            })
                            .small()
                            .compact()
                            .when(pending_uninstall, |this| this.danger())
                            .when(!pending_uninstall, |this| this.outline())
                            .on_click(cx.listener({
                                let id = id.clone();
                                move |this, _, window, cx| {
                                    this.uninstall_plugin(id.clone(), window, cx)
                                }
                            })),
                    );
            }

            table = table.child(
                h_flex()
                    .min_h_12()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .when(idx + 1 < total, |this| {
                        this.border_b_1().border_color(border)
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(div().truncate().text_sm().font_medium().child(name.clone()))
                            .child(div().truncate().text_xs().text_color(muted).child(
                                if description.is_empty() {
                                    id.clone()
                                } else {
                                    description
                                },
                            )),
                    )
                    .child(
                        div()
                            .w(rems(3.5))
                            .flex_shrink_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_xs()
                            .text_color(muted)
                            .child(version),
                    )
                    .child(
                        div()
                            .w_16()
                            .flex_shrink_0()
                            .truncate()
                            .text_xs()
                            .text_color(muted)
                            .child(author),
                    )
                    .child(
                        div()
                            .w(rems(3.5))
                            .flex_shrink_0()
                            .truncate()
                            .text_xs()
                            .text_color(state_fg)
                            .child(state_text),
                    )
                    .child(
                        div().w_12().flex_shrink_0().child(
                            Switch::new(format!("plugin-enabled-{id}"))
                                .checked(plugin.enabled)
                                .small()
                                .accessibility_label(name)
                                .on_change(cx.listener({
                                    let plugin = plugin.clone();
                                    move |this, checked, window, cx| {
                                        this.toggle_plugin(plugin.clone(), *checked, window, cx);
                                    }
                                })),
                        ),
                    )
                    .child(actions),
            );
        }

        page.child(table).into_any_element()
    }

    /// 第三方插件脚本设置页。
    pub(super) fn render_plugin_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let Some(state) = self.plugin_settings() else {
            return div()
                .p_6()
                .text_sm()
                .text_color(muted)
                .child(self.tr("settings.thirdPartyPlugins.noSettings"))
                .into_any_element();
        };
        let header = h_flex()
            .flex_shrink_0()
            .px_6()
            .py_3p5()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(border)
            .child(
                Button::new("plugin-settings-back")
                    .icon(IconName::ArrowLeft)
                    .label(self.tr("settings.cancel"))
                    .outline()
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.close_plugin_settings(cx))),
            )
            .child(div().text_lg().font_semibold().child(state.name.clone()))
            .child(
                div()
                    .font_family(mono)
                    .text_xs()
                    .text_color(muted)
                    .child(state.plugin_id.clone()),
            );

        if let Some(view) = &state.view {
            return v_flex()
                .size_full()
                .min_h_0()
                .child(header)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .p_5()
                        .overflow_y_scrollbar()
                        .child(view.view.clone()),
                )
                .into_any_element();
        }

        v_flex()
            .size_full()
            .child(header)
            .child(
                div()
                    .px_6()
                    .py_5()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(state.error.clone().unwrap_or_else(|| {
                        self.tr("settings.thirdPartyPlugins.settingsLoadFailed")
                    })),
            )
            .into_any_element()
    }

    /// 插件市场页：细线仓库列表 + 顶部风险确认条。
    pub(super) fn render_market(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let secondary = cx.theme().secondary;
        let radius_lg = cx.theme().radius_lg;
        let mono = cx.theme().mono_font_family.clone();

        let mut page = v_flex()
            .w_full()
            .max_w(rems(52.))
            .px_6()
            .pt_5()
            .pb_6()
            .gap_4()
            .child(
                h_flex()
                    .pb_3()
                    .border_b_1()
                    .border_color(border)
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .text_lg()
                            .font_semibold()
                            .child(self.tr("settings.pluginMarket.title")),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("settings-market-refresh")
                            .label(self.tr("settings.pluginMarket.refresh"))
                            .outline()
                            .loading(self.market_loading())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.load_market(window, cx)),
                            ),
                    ),
            );

        if let Some(preview) = self.market_preview() {
            let installed = preview.installed_version.as_deref();
            let content = match installed {
                Some(version) => self
                    .tr("settings.pluginMarket.overwriteConfirmContent")
                    .replace("{name}", &preview.name)
                    .replace("{version}", version),
                None => self.tr("settings.pluginMarket.installRiskContent"),
            };
            let confirm_label = if preview.overwrite {
                self.tr("settings.pluginMarket.overwriteConfirmPositive")
            } else {
                self.tr("settings.pluginMarket.installConfirmPositive")
            };
            page =
                page.child(
                    v_flex()
                        .gap_2()
                        .p_4()
                        .rounded(radius_lg)
                        .bg(secondary)
                        .border_1()
                        .border_color(cx.theme().warning)
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    Icon::new(IconName::TriangleAlert)
                                        .size_4()
                                        .text_color(cx.theme().warning),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .child(self.tr("settings.pluginMarket.installRiskTitle")),
                                ),
                        )
                        .child(div().text_sm().child(content))
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_xs()
                                .text_color(muted)
                                .child(format!(
                                    "{} · {} v{} · {}",
                                    preview.repo.full_name,
                                    preview.plugin_id,
                                    preview.version,
                                    match installed {
                                        Some(version) => self
                                            .tr("settings.pluginMarket.installedVersion")
                                            .replace("{version}", version),
                                        None => self.tr("settings.pluginMarket.install"),
                                    }
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .pt_1()
                                .justify_end()
                                .child(
                                    Button::new("market-preview-cancel")
                                        .label(self.tr("settings.cancel"))
                                        .outline()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_market_preview(cx)
                                        })),
                                )
                                .child(
                                    Button::new("market-preview-confirm")
                                        .label(confirm_label)
                                        .primary()
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.confirm_market_install(window, cx)
                                        })),
                                ),
                        ),
                );
        }

        if self.market_preview_loading() || self.market_loading() {
            page = page.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new().small())
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(self.tr("settings.loading")),
                    ),
            );
        }
        if let Some(error) = self.market_error() {
            page = page.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.to_string()),
            );
        }
        if self.market_repos().is_empty() && !self.market_loading() {
            return page
                .child(
                    div()
                        .py_4()
                        .text_sm()
                        .text_color(muted)
                        .child(self.tr("settings.pluginMarket.empty")),
                )
                .into_any_element();
        }

        let repos = self.market_repos().to_vec();
        let total = repos.len();
        let mut list = v_flex().w_full();
        for (idx, repo) in repos.into_iter().enumerate() {
            let repo_for_install = repo.clone();
            list = list.child(
                h_flex()
                    .py_3p5()
                    .gap_4()
                    .items_center()
                    .when(idx + 1 < total, |this| {
                        this.border_b_1().border_color(border)
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_baseline()
                                    .child(div().text_sm().font_medium().child(repo.name.clone()))
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_xs()
                                            .text_color(muted)
                                            .child(repo.full_name.clone()),
                                    ),
                            )
                            .when(!repo.description.is_empty(), |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(repo.description.clone()),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_3()
                            .items_center()
                            .child(
                                Link::new(format!("market-open-{}", repo.full_name))
                                    .text_sm()
                                    .on_click(cx.listener({
                                        let url = repo.html_url.clone();
                                        move |this, _, _, _| this.open_url(&url)
                                    }))
                                    .child(self.tr("settings.pluginMarket.viewOnGithub")),
                            )
                            .child(
                                Button::new(format!("market-install-{}", repo.full_name))
                                    .label(self.tr("settings.pluginMarket.install"))
                                    .outline()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.preview_market(
                                            repo_for_install.clone(),
                                            false,
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            );
        }

        page.child(list).into_any_element()
    }

    /// 关于页：印刷风头部 + 水平细线操作行 + 元数据与外部链接组。
    pub(super) fn render_about(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let links = [
            (
                "settings.aboutPage.website",
                "https://zerolaunch.ghost-him.com",
            ),
            (
                "settings.aboutPage.github",
                "https://github.com/ghost-him/ZeroLaunch-rs",
            ),
            (
                "settings.aboutPage.gitee",
                "https://gitee.com/ghost-him/ZeroLaunch-rs",
            ),
            (
                "settings.aboutPage.wiki",
                "https://github.com/ghost-him/ZeroLaunch-rs/wiki",
            ),
            (
                "settings.aboutPage.issues",
                "https://github.com/ghost-him/ZeroLaunch-rs/issues",
            ),
        ];
        let mut link_row = h_flex().flex_wrap().gap_5().items_center();
        for (label, url) in links {
            link_row = link_row.child(
                Link::new(format!("about-link-{url}"))
                    .text_sm()
                    .on_click(cx.listener(move |this, _, _, _| this.open_url(url)))
                    .child(self.tr(label)),
            );
        }

        v_flex()
            .w_full()
            .max_w(rems(52.))
            .px_6()
            .pt_6()
            .pb_6()
            .gap_5()
            .child(
                v_flex()
                    .pb_4()
                    .border_b_1()
                    .border_color(border)
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2p5()
                            .items_baseline()
                            .child(div().text_xl().font_semibold().child("ZeroLaunch-rs"))
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_xs()
                                    .text_color(muted)
                                    .child(format!("v{}", self.version())),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(self.tr("settings.aboutPage.tagline")),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .child(self.render_update_row(cx))
                    .child(self.render_log_row(cx)),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_6()
                    .text_xs()
                    .text_color(muted)
                    .child(format!(
                        "{}: {}",
                        self.tr("settings.aboutPage.stackLabel"),
                        self.tr("settings.aboutPage.stackValue")
                    ))
                    .child(format!(
                        "{}: {}",
                        self.tr("settings.aboutPage.licenseLabel"),
                        self.tr("settings.aboutPage.licenseValue")
                    ))
                    .child(format!(
                        "{}: {}",
                        self.tr("settings.aboutPage.authorLabel"),
                        self.tr("settings.aboutPage.authorValue")
                    )),
            )
            .child(link_row)
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(self.tr("settings.aboutPage.copyright")),
            )
            .into_any_element()
    }

    /// 关于页版本更新水平细线行。
    fn render_update_row(&self, cx: &mut Context<Self>) -> AnyElement {
        let checking = self.update_checking();
        let status = self.update_status();
        let hint = if checking {
            self.tr("settings.aboutPage.checking")
        } else {
            match status {
                Some(status) if status.has_update => {
                    self.tr("settings.aboutPage.updateAvailable").replace(
                        "{version}",
                        status.latest_version.as_deref().unwrap_or_default(),
                    )
                }
                Some(status) if status.error.is_some() => self.tr("settings.aboutPage.checkFailed"),
                Some(status) if status.checked_at.is_some() => self
                    .tr("settings.aboutPage.upToDate")
                    .replace("{version}", &status.current_version),
                _ => String::new(),
            }
        };
        let release_url = status
            .filter(|status| status.has_update)
            .and_then(|status| status.release_url.clone());

        h_flex()
            .py_3()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .child(self.tr("settings.aboutPage.updateTitle")),
                    )
                    .when(!hint.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(hint),
                        )
                    }),
            )
            .when_some(release_url, |this, url| {
                this.child(
                    Link::new("about-view-release")
                        .text_sm()
                        .on_click(cx.listener(move |this, _, _, _| this.open_url(&url)))
                        .child(self.tr("settings.aboutPage.viewRelease")),
                )
            })
            .child(
                Button::new("about-check-update")
                    .label(self.tr("settings.aboutPage.checkUpdate"))
                    .outline()
                    .loading(checking)
                    .on_click(cx.listener(|this, _, window, cx| this.check_update(window, cx))),
            )
            .into_any_element()
    }

    /// 关于页日志导出水平细线行。
    fn render_log_row(&self, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .py_3()
            .gap_3()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .child(self.tr("settings.aboutPage.logsTitle")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.tr("settings.aboutPage.exportLogsHint")),
                    ),
            )
            .child(
                Button::new("about-export-logs")
                    .label(self.tr("settings.aboutPage.exportLogs"))
                    .outline()
                    .loading(self.log_exporting())
                    .on_click(cx.listener(|this, _, window, cx| this.export_logs(window, cx))),
            )
            .into_any_element()
    }

    /// AI 助手页：全高弹性布局，消息独立滚动，提问栏固定吸附底部。
    pub(super) fn render_assistant(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let secondary = cx.theme().secondary;
        let background = cx.theme().background;
        let radius_lg = cx.theme().radius_lg;

        let mut messages = v_flex()
            .flex_1()
            .min_h_0()
            .px_6()
            .py_4()
            .gap_3()
            .overflow_y_scrollbar()
            .id("assistant-messages");

        if self.assistant_messages().is_empty() {
            messages = messages.child(
                div()
                    .py_3()
                    .text_sm()
                    .text_color(muted)
                    .child(self.tr("settings.assistant.empty")),
            );
        }

        for (message_index, message) in self.assistant_messages().iter().enumerate() {
            let mut bubble = v_flex()
                .gap_2()
                .px_4()
                .py_2p5()
                .rounded(radius_lg)
                .max_w(rems(40.))
                .child(div().text_sm().child(message.text.clone()));
            if !message.references.is_empty() {
                let mut refs = h_flex().flex_wrap().gap_1p5();
                for (index, reference) in message.references.iter().enumerate() {
                    let label = if reference.field_label.is_empty() {
                        reference.component_name.clone()
                    } else {
                        format!("{} · {}", reference.component_name, reference.field_label)
                    };
                    let reference = reference.clone();
                    refs = refs.child(
                        Button::new(format!(
                            "assistant-ref-{message_index}-{index}-{}",
                            reference.component_id
                        ))
                        .label(label)
                        .outline()
                        .small()
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.jump_to_reference(&reference, window, cx)
                            },
                        )),
                    );
                }
                bubble = bubble.child(refs);
            }
            let bubble = if message.user {
                bubble.bg(secondary)
            } else {
                bubble.bg(background).border_1().border_color(border)
            };
            messages = messages.child(
                h_flex()
                    .w_full()
                    .when(message.user, |this| this.justify_end())
                    .child(bubble),
            );
        }

        if self.assistant_asking() {
            messages = messages.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Spinner::new().small())
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(self.tr("settings.assistant.thinking")),
                    ),
            );
        }

        v_flex()
            .size_full()
            .min_h_0()
            .child(
                v_flex()
                    .flex_shrink_0()
                    .px_6()
                    .pt_5()
                    .pb_3()
                    .gap_1()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        div()
                            .text_lg()
                            .font_semibold()
                            .child(self.tr("settings.assistant.title")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(self.tr("settings.assistant.subtitle")),
                    ),
            )
            .child(messages)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px_6()
                    .py_3()
                    .gap_2()
                    .items_center()
                    .bg(secondary)
                    .border_t_1()
                    .border_color(border)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(self.assistant_input()).w_full()),
                    )
                    .child(
                        Button::new("assistant-send")
                            .label(self.tr("settings.assistant.send"))
                            .primary()
                            .loading(self.assistant_asking())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.ask_assistant(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// 调试检查器页：紧凑等宽细线表格（数值列右对齐）。
    pub(super) fn render_debug(&self, cx: &mut Context<Self>) -> AnyElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let fg = cx.theme().foreground;
        let secondary = cx.theme().secondary;
        let radius_lg = cx.theme().radius_lg;
        let mono = cx.theme().mono_font_family.clone();

        let mut page = v_flex().w_full().px_6().pt_5().pb_6().gap_4().child(
            h_flex()
                .pb_3()
                .border_b_1()
                .border_color(border)
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_lg()
                        .font_semibold()
                        .child(self.tr("inspector.title")),
                )
                .child(div().flex_1())
                .child(
                    Button::new("inspector-refresh")
                        .label(self.tr("inspector.refresh"))
                        .outline()
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_inspector(cx))),
                ),
        );

        if !self.debug_enabled() {
            return page
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(self.tr("inspector.disabledTag")),
                )
                .into_any_element();
        }
        let Some(inspector) = self.inspector() else {
            return page
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(Spinner::new().small())
                        .child(
                            div()
                                .text_sm()
                                .text_color(muted)
                                .child(self.tr("settings.loading")),
                        ),
                )
                .into_any_element();
        };

        let mut plugins = inspector.registered_plugins.clone();
        plugins.sort_by(|a, b| a.component_id.cmp(&b.component_id));
        let mut plugin_table = v_flex()
            .border_1()
            .border_color(border)
            .rounded(radius_lg)
            .overflow_hidden()
            .child(
                h_flex()
                    .h_8()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .bg(secondary)
                    .border_b_1()
                    .border_color(border)
                    .text_xs()
                    .font_semibold()
                    .text_color(muted)
                    .child(div().flex_1().min_w_0().child(self.tr("inspector.colId")))
                    .child(
                        div()
                            .w(rems(9.))
                            .flex_shrink_0()
                            .child(self.tr("inspector.colType")),
                    )
                    .child(
                        div()
                            .w_20()
                            .flex_shrink_0()
                            .child(self.tr("inspector.colStatus")),
                    ),
            );

        let total_plugins = plugins.len();
        for (idx, plugin) in plugins.iter().enumerate() {
            plugin_table = plugin_table.child(
                h_flex()
                    .min_h_8()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .when(idx + 1 < total_plugins, |this| {
                        this.border_b_1().border_color(border)
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_xs()
                            .child(plugin.component_id.clone()),
                    )
                    .child(
                        div()
                            .w(rems(9.))
                            .flex_shrink_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_xs()
                            .text_color(muted)
                            .child(plugin.component_type.clone()),
                    )
                    .child(
                        div()
                            .w_20()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(if plugin.enabled { fg } else { muted })
                            .child(if plugin.enabled {
                                self.tr("inspector.enabled")
                            } else {
                                self.tr("inspector.disabled")
                            }),
                    ),
            );
        }

        page = page
            .child(
                div().text_xs().font_semibold().text_color(muted).child(
                    self.tr("inspector.pluginsTitle")
                        .replace("{count}", &inspector.registered_plugins.len().to_string()),
                ),
            )
            .child(plugin_table)
            .child(
                div()
                    .pt_2()
                    .text_xs()
                    .font_semibold()
                    .text_color(muted)
                    .child(
                        self.tr("inspector.queriesTitle")
                            .replace("{count}", &inspector.recent_queries.len().to_string())
                            .replace("{total}", &inspector.total_queries_logged.to_string()),
                    ),
            );

        if inspector.recent_queries.is_empty() {
            page = page.child(
                div()
                    .text_sm()
                    .text_color(muted)
                    .child(self.tr("inspector.emptyQueries")),
            );
        } else {
            let mut query_table = v_flex()
                .border_1()
                .border_color(border)
                .rounded(radius_lg)
                .overflow_hidden()
                .child(
                    h_flex()
                        .h_8()
                        .px_3()
                        .gap_2()
                        .items_center()
                        .bg(secondary)
                        .border_b_1()
                        .border_color(border)
                        .text_xs()
                        .font_semibold()
                        .text_color(muted)
                        .child(
                            div()
                                .w(rems(11.))
                                .flex_shrink_0()
                                .child(self.tr("inspector.time")),
                        )
                        .child(div().flex_1().min_w_0().child(self.tr("inspector.query")))
                        .child(
                            div()
                                .w_20()
                                .flex_shrink_0()
                                .text_right()
                                .child(self.tr("inspector.durationMs")),
                        )
                        .child(
                            div()
                                .w_20()
                                .flex_shrink_0()
                                .text_right()
                                .child(self.tr("inspector.resultCount")),
                        ),
                );

            let recent: Vec<_> = inspector.recent_queries.iter().rev().take(80).collect();
            let total_q = recent.len();
            for (idx, query) in recent.into_iter().enumerate() {
                query_table = query_table.child(
                    h_flex()
                        .min_h_8()
                        .px_3()
                        .gap_2()
                        .items_center()
                        .when(idx + 1 < total_q, |this| {
                            this.border_b_1().border_color(border)
                        })
                        .font_family(mono.clone())
                        .text_xs()
                        .child(
                            div()
                                .w(rems(11.))
                                .flex_shrink_0()
                                .text_color(muted)
                                .child(query.timestamp.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(query.raw_query.clone()),
                        )
                        .child(
                            div()
                                .w_20()
                                .flex_shrink_0()
                                .text_right()
                                .text_color(muted)
                                .child(format!("{} ms", query.duration_ms)),
                        )
                        .child(
                            div()
                                .w_20()
                                .flex_shrink_0()
                                .text_right()
                                .text_color(muted)
                                .child(query.result_count.to_string()),
                        ),
                );
            }
            page = page.child(query_table);
        }
        page.into_any_element()
    }
}

/// 插件运行状态的本地化文案。
fn plugin_state_label(
    state: &zerolaunch_plugin_host::manager::PluginRuntimeState,
    view: &SettingsView,
) -> String {
    use zerolaunch_plugin_host::manager::PluginRuntimeState;
    view.tr(match state {
        PluginRuntimeState::Starting => "settings.thirdPartyPlugins.stateStarting",
        PluginRuntimeState::Running => "settings.thirdPartyPlugins.stateRunning",
        PluginRuntimeState::Stopped => "settings.thirdPartyPlugins.stateStopped",
        PluginRuntimeState::Crashed => "settings.thirdPartyPlugins.stateCrashed",
        PluginRuntimeState::Error => "settings.thirdPartyPlugins.stateError",
        PluginRuntimeState::Unknown => "settings.thirdPartyPlugins.stateUnknown",
    })
}
