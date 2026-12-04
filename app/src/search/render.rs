//! 搜索主窗口的 GPUI 渲染（纯墨灰阶 × 朱砂红，G2 曲率连续圆角轮廓，支持 `appearance-config` 独立配色与背景图）。

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex, Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    canvas, div, img, point, px, size, AnyElement, Bounds, FontWeight, ImageSource,
    InteractiveElement as _, IntoElement, MouseButton, ObjectFit, ParentElement, Render,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window,
};

use zerolaunch_rs_lib::core::config::exclusion_settings::ExclusionKind;
use zerolaunch_rs_lib::core::host::Host as _;
use zerolaunch_rs_lib::state::app_state::AppState;

use crate::squircle::{self, DEFAULT_SMOOTHING};

use super::model::{ActionInfo, ParamState, SearchItem};
use super::view::{tr, SearchView};
use super::Mode;

impl Render for SearchView {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        let palette = self.palette;
        let immersive = self.mode == Mode::PluginImmersive;
        let collapsed = self.is_collapsed();
        let show_footer = !immersive && !collapsed && self.should_show_footer();
        let footer_height = self.metrics.footer_height;
        let radius = self.metrics.corner_radius;

        let bg_fit = self.metrics.bg_object_fit();
        let bg_opacity = self.metrics.bg_opacity;

        let backdrop = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if let Some(path) =
                    squircle::build_g2_fill_path(bounds, radius, DEFAULT_SMOOTHING, true, true)
                {
                    window.paint_path(path, palette.bg_primary);
                }
                if show_footer && footer_height > 0.0 {
                    let w = (f32::from(bounds.size.width) - 2.0).max(0.0);
                    let h = footer_height.min((f32::from(bounds.size.height) - 2.0).max(0.0));
                    if w > 0.0 && h > 0.0 {
                        let y =
                            f32::from(bounds.origin.y) + f32::from(bounds.size.height) - 1.0 - h;
                        let footer_bounds = Bounds::new(
                            point(px(f32::from(bounds.origin.x) + 1.0), px(y)),
                            size(px(w), px(h)),
                        );
                        if let Some(footer_path) = squircle::build_g2_fill_path(
                            footer_bounds,
                            (radius - 1.0).max(0.0),
                            DEFAULT_SMOOTHING,
                            false,
                            true,
                        ) {
                            window.paint_path(footer_path, palette.bg_secondary);
                        }
                    }
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        let border_overlay = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if let Some(path) =
                    squircle::build_g2_stroke_path(bounds, radius, DEFAULT_SMOOTHING, 1.0)
                {
                    window.paint_path(path, palette.border);
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full();

        div()
            .id("search-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .text_color(palette.text_primary)
            .capture_key_down(cx.listener(Self::handle_key))
            .child(backdrop)
            .when_some(self.bg_image.clone(), move |this, image| {
                this.child(
                    img(ImageSource::Image(image))
                        .absolute()
                        .inset(px(1.0))
                        .rounded(px((radius - 1.0).max(0.0)))
                        .object_fit(bg_fit)
                        .opacity(bg_opacity),
                )
            })
            .child(
                v_flex()
                    .relative()
                    .size_full()
                    .min_h_0()
                    .p(px(1.0))
                    .when(immersive, |this| this.child(self.render_immersive(cx)))
                    .when(!immersive, |this| {
                        this.child(self.render_search_bar(!collapsed, cx)).when(
                            !collapsed,
                            |this| {
                                this.child(self.render_body(cx))
                                    .child(self.render_footer(cx))
                            },
                        )
                    }),
            )
            .child(border_overlay)
    }
}

impl SearchView {
    /// 顶部输入区：搜索图标、行内参数触发词标签、精确垂直居中无框输入框、错误或等宽计数。
    fn render_search_bar(&self, has_body: bool, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        let palette = self.palette;
        let search_font = self.metrics.search_bar_font_family.clone();
        let font_size = self.metrics.search_bar_font_size;
        let line_height = self.metrics.search_bar_line_height;
        let drag_enabled = self.drag_window_enabled();
        let inline_trigger = (self.mode == Mode::InlineParam)
            .then(|| self.inline.as_ref().map(|s| s.trigger_keyword.clone()))
            .flatten()
            .filter(|s| !s.is_empty());
        let count_text = (self.mode == Mode::Search
            && self.exclude.is_none()
            && !self.results.is_empty()
            && self.status.is_none())
        .then(|| self.results.len().to_string());

        let search_input = gpui_kit::Styled::h(
            Input::new(&self.input)
                .appearance(false)
                .cleanable(false)
                .text_size(px(font_size))
                .line_height(px(line_height))
                .text_color(palette.text_primary)
                .px_0()
                .py_0()
                .w_full(),
            px(line_height),
        );

        h_flex()
            .h(px(self.metrics.search_bar_height))
            .flex_shrink_0()
            .px(px(16.0))
            .gap(px(12.0))
            .items_center()
            .when(has_body, |this| {
                this.border_b_1().border_color(palette.border)
            })
            .child(
                div()
                    .id("search-bar-leading-icon")
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(20.0))
                    .text_color(palette.text_secondary)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            if drag_enabled {
                                window.start_window_move();
                            } else {
                                this.focus_input(window, cx);
                            }
                        }),
                    )
                    .child(Icon::new(IconName::Search).size(px(16.0))),
            )
            .when_some(inline_trigger, |this, trigger| {
                this.child(
                    div()
                        .flex_shrink_0()
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .bg(palette.bg_secondary)
                        .border_1()
                        .border_color(palette.border)
                        .font_family("Consolas")
                        .text_size(px(12.0))
                        .text_color(palette.text_primary)
                        .child(trigger),
                )
            })
            .child(
                div()
                    .id("search-bar-input-slot")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .text_color(palette.text_primary)
                    .when(!search_font.is_empty(), |this| {
                        this.font_family(search_font)
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.focus_input(window, cx);
                        }),
                    )
                    .child(search_input),
            )
            .when_some(self.status.clone(), |this, status| {
                this.child(
                    div()
                        .max_w(px(240.0))
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(palette.danger)
                        .child(status),
                )
            })
            .when_some(count_text, |this, count| {
                this.child(
                    div()
                        .id("search-bar-count")
                        .flex_shrink_0()
                        .font_family("Consolas")
                        .text_size(px(11.5))
                        .text_color(palette.text_secondary)
                        .when(drag_enabled, |this| {
                            this.on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.start_window_move();
                            })
                        })
                        .child(count),
                )
            })
            .into_any_element()
    }

    /// 主内容区：排除选择器 / 参数面板 / 插件面板 / 行内参数提示 / 结果列表。
    fn render_body(&self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        if let Some(exclude) = &self.exclude {
            return self.render_exclude(exclude, cx);
        }
        if let Some(params) = &self.params {
            return self.render_params(params, cx);
        }
        if let Some(panel) = &self.panel {
            return self.render_panel(panel, cx);
        }
        if let Some(inline) = &self.inline {
            if self.mode == Mode::InlineParam {
                return self.render_inline_hint(inline, cx);
            }
        }
        self.render_results(cx)
    }

    /// 行内参数输入提示区。
    fn render_inline_hint(
        &self,
        inline: &super::model::InlineState,
        _cx: &mut gpui_kit::Context<Self>,
    ) -> AnyElement {
        let palette = self.palette;
        let hint = tr(&self.state, "search.paramCountHint")
            .replace("{n}", &inline.user_arg_count.to_string());
        h_flex()
            .flex_1()
            .min_h_0()
            .px(px(16.0))
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(palette.text_secondary)
                    .child(hint),
            )
            .child(
                div()
                    .font_family("Consolas")
                    .text_size(px(11.5))
                    .text_color(palette.text_secondary)
                    .child("Enter  ·  Esc"),
            )
            .into_any_element()
    }

    /// 渲染候选列表。
    fn render_results(&self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        let palette = self.palette;
        if self.results.is_empty() {
            let message = if self.query.is_empty() {
                tr(&self.state, "search.typeToSearch")
            } else {
                tr(&self.state, "search.noResults")
            };
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .px(px(16.0))
                .text_size(px(13.0))
                .text_color(palette.text_secondary)
                .child(message)
                .into_any_element();
        }

        let rows: Vec<AnyElement> = self
            .results
            .iter()
            .enumerate()
            .map(|(index, item)| self.render_item(index, item, cx))
            .collect();
        div()
            .id("results-scroll")
            .flex_1()
            .min_h_0()
            .p(px(6.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .v_flex()
            .gap(px(2.0))
            .children(rows)
            .into_any_element()
    }

    /// 单条候选：真实图标、标题/副标题、中性选中底与右侧等宽 `Enter` 提示。
    fn render_item(
        &self,
        index: usize,
        item: &SearchItem,
        cx: &mut gpui_kit::Context<Self>,
    ) -> AnyElement {
        let palette = self.palette;
        let selected = index == self.selected;
        let icon_size = px(self.metrics.icon_size);
        let item_font = self.metrics.result_item_font_family.clone();
        let show_subtitle = self.metrics.show_subtitle && !item.subtitle.is_empty();

        let icon = item
            .icon
            .clone()
            .map(|image| {
                img(ImageSource::Image(image))
                    .size(icon_size)
                    .rounded(px(5.0))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            })
            .unwrap_or_else(|| {
                let letter = item.title.chars().next().unwrap_or('?').to_string();
                div()
                    .size(icon_size)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.0))
                    .bg(palette.bg_secondary)
                    .border_1()
                    .border_color(palette.border)
                    .text_color(palette.text_secondary)
                    .text_size(px((self.metrics.icon_size * 0.44).clamp(11.0, 15.0)))
                    .font_weight(FontWeight::MEDIUM)
                    .child(letter)
                    .into_any_element()
            });

        h_flex()
            .id(("result", item.id))
            .h(px(self.metrics.item_height))
            .px(px(10.0))
            .gap(px(12.0))
            .items_center()
            .rounded(px(6.0))
            .when(!item_font.is_empty(), |this| this.font_family(item_font))
            .when(selected, |this| {
                this.bg(palette.hover_bg).text_color(palette.text_primary)
            })
            .when(!selected, |this| {
                this.text_color(palette.text_primary)
                    .hover(move |style| style.bg(palette.row_hover))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.selected = index;
                    this.selected_action = 0;
                    this.confirm(window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    this.selected = index;
                    this.open_exclude(window, cx);
                }),
            )
            .child(icon)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(self.metrics.title_size))
                            .font_weight(if selected {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(item.title.clone()),
                    )
                    .when(show_subtitle, |this| {
                        this.child(
                            div()
                                .truncate()
                                .text_size(px(self.metrics.subtitle_size))
                                .text_color(palette.text_secondary)
                                .child(item.subtitle.clone()),
                        )
                    }),
            )
            .when(selected, |this| {
                this.child(
                    div()
                        .flex_shrink_0()
                        .font_family("Consolas")
                        .text_size(px(11.0))
                        .text_color(palette.text_secondary)
                        .child("Enter"),
                )
            })
            .into_any_element()
    }

    /// 参数面板：逐字段输入与提交提示。
    fn render_params(&self, params: &ParamState, _cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        let palette = self.palette;
        let hint = if params.invalid {
            tr(&self.state, "search.paramIncomplete")
        } else if params.fields.len() > 1 {
            tr(&self.state, "search.paramHintMulti")
        } else {
            tr(&self.state, "search.paramHint")
        };
        div()
            .id("params-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(px(16.0))
            .py(px(12.0))
            .gap(px(10.0))
            .overflow_y_scroll()
            .when(!params.candidate_title.is_empty(), |this| {
                this.child(
                    div()
                        .pb(px(8.0))
                        .border_b_1()
                        .border_color(palette.border)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.text_primary)
                        .child(params.candidate_title.clone()),
                )
            })
            .children(params.fields.iter().enumerate().map(|(index, field)| {
                let invalid = index == params.focused && params.invalid;
                v_flex()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.text_secondary)
                            .child(field.label.clone()),
                    )
                    .child(
                        div()
                            .h(px(34.0))
                            .rounded(px(4.0))
                            .when(invalid, |this| this.border_1().border_color(palette.danger))
                            .child(Input::new(&field.input).w_full()),
                    )
            }))
            .child(
                div()
                    .pt(px(2.0))
                    .text_size(px(11.5))
                    .text_color(if params.invalid {
                        palette.danger
                    } else {
                        palette.text_secondary
                    })
                    .child(hint),
            )
            .into_any_element()
    }

    /// 隐藏方式选择面板。
    fn render_exclude(
        &self,
        exclude: &super::model::ExcludeState,
        cx: &mut gpui_kit::Context<Self>,
    ) -> AnyElement {
        let palette = self.palette;
        let kinds = super::model::available_exclude_kinds(&exclude.options);
        v_flex()
            .flex_1()
            .min_h_0()
            .px(px(16.0))
            .py(px(12.0))
            .gap(px(8.0))
            .child(
                div()
                    .pb(px(8.0))
                    .border_b_1()
                    .border_color(palette.border)
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text_primary)
                    .child(format!(
                        "{}: {}",
                        tr(&self.state, "search.hideResult"),
                        exclude.title
                    )),
            )
            .child(
                v_flex()
                    .gap(px(2.0))
                    .children(kinds.into_iter().map(|kind| {
                        let selected = kind == exclude.kind;
                        let label = exclude_kind_label(kind, &self.state);
                        h_flex()
                            .id(format!("exclude-kind-{}", exclusion_key(&kind)))
                            .h(px(34.0))
                            .px(px(10.0))
                            .rounded(px(5.0))
                            .items_center()
                            .justify_between()
                            .when(selected, |this| {
                                this.bg(palette.hover_bg)
                                    .text_color(palette.text_primary)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!selected, |this| {
                                this.text_color(palette.text_secondary)
                                    .hover(move |style| style.bg(palette.row_hover))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(exclude) = this.exclude.as_mut() {
                                    exclude.kind = kind;
                                }
                                cx.notify();
                            }))
                            .child(div().text_size(px(13.0)).child(label))
                            .when(selected, |this| {
                                this.child(
                                    div()
                                        .font_family("Consolas")
                                        .text_size(px(11.5))
                                        .text_color(palette.accent)
                                        .child("✓"),
                                )
                            })
                    })),
            )
            .when(exclude.kind == ExclusionKind::Contains, |this| {
                this.child(
                    div()
                        .h(px(34.0))
                        .child(Input::new(&exclude.keyword).w_full()),
                )
            })
            .child(
                h_flex()
                    .pt(px(4.0))
                    .justify_between()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(11.5))
                            .text_color(palette.text_secondary)
                            .child(tr(&self.state, "search.excludeAdvancedHint")),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family("Consolas")
                            .text_size(px(11.0))
                            .text_color(palette.text_secondary)
                            .child("Enter · Esc"),
                    ),
            )
            .into_any_element()
    }

    /// 插件面板容器：内置 calculator/translator/smart-target 做克制排版，第三方宿主视图纯净挂载。
    fn render_panel(
        &self,
        panel: &super::model::PanelState,
        cx: &mut gpui_kit::Context<Self>,
    ) -> AnyElement {
        let palette = self.palette;
        v_flex()
            .flex_1()
            .min_h_0()
            .when(self.mode == Mode::PluginImmersive, |this| {
                this.child(
                    h_flex()
                        .px(px(16.0))
                        .py(px(10.0))
                        .gap(px(8.0))
                        .items_center()
                        .border_b_1()
                        .border_color(palette.border)
                        .bg(palette.bg_secondary)
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child(panel.panel_type.clone()),
                        )
                        .when_some(panel.plugin_id.clone(), |this, plugin_id| {
                            this.child(
                                div()
                                    .font_family("Consolas")
                                    .text_size(px(11.0))
                                    .text_color(palette.text_secondary)
                                    .child(plugin_id),
                            )
                        }),
                )
            })
            .child(
                div()
                    .id("panel-body")
                    .flex_1()
                    .min_h_0()
                    .px(px(16.0))
                    .py(px(14.0))
                    .overflow_y_scroll()
                    .child(self.render_panel_data(panel, cx)),
            )
            .when(!panel.actions.is_empty(), |this| {
                this.child(
                    h_flex()
                        .h(px(36.0))
                        .flex_shrink_0()
                        .px(px(14.0))
                        .gap(px(14.0))
                        .items_center()
                        .border_t_1()
                        .border_color(palette.border)
                        .bg(palette.bg_secondary)
                        .children(panel.actions.iter().enumerate().map(|(index, action)| {
                            let selected = index == self.selected_action;
                            let action_id = action.id.clone();
                            h_flex()
                                .id(format!("panel-action-{}", action.id))
                                .gap(px(5.0))
                                .items_center()
                                .text_size(px(12.0))
                                .when(selected, |this| {
                                    this.text_color(palette.text_primary)
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .when(!selected, |this| {
                                    this.text_color(palette.text_secondary)
                                        .hover(move |style| style.text_color(palette.text_primary))
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.confirm_panel_action(action_id.clone(), window, cx);
                                }))
                                .child(action.label.clone())
                                .when(!action.shortcut_key.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .font_family("Consolas")
                                            .text_size(px(11.0))
                                            .text_color(palette.text_secondary)
                                            .child(action.shortcut_key.clone()),
                                    )
                                })
                        })),
                )
            })
            .into_any_element()
    }

    /// 插件面板正文。
    fn render_panel_data(
        &self,
        panel: &super::model::PanelState,
        _cx: &mut gpui_kit::Context<Self>,
    ) -> AnyElement {
        let palette = self.palette;
        if let Some(view) = &self.plugin_view {
            if panel.plugin_id.as_deref() == Some(view.plugin_id.as_str()) {
                return div()
                    .size_full()
                    .child(view.view.clone())
                    .into_any_element();
            }
        }
        if panel.panel_type.starts_with("third-party:") {
            if let Some(error) = &self.plugin_view_error {
                return v_flex()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .child(tr(&self.state, "search.pluginPanelLoadFailed")),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.danger)
                            .child(error.clone()),
                    )
                    .into_any_element();
            }
        }
        if panel.panel_type == "calculator" {
            let expression = panel
                .data
                .get("expression")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let result = panel
                .data
                .get("result")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let error = panel
                .data
                .get("error")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            return v_flex()
                .gap(px(8.0))
                .when(!expression.is_empty(), |this| {
                    this.child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(13.0))
                            .text_color(palette.text_secondary)
                            .child(expression.to_string()),
                    )
                })
                .child(
                    div()
                        .font_family("Consolas")
                        .text_size(px(28.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if !error.is_empty() {
                            palette.danger
                        } else {
                            palette.text_primary
                        })
                        .child(if !error.is_empty() {
                            error.to_string()
                        } else if !result.is_empty() {
                            format!("= {result}")
                        } else {
                            expression.to_string()
                        }),
                )
                .into_any_element();
        }
        if panel.panel_type == "translator" {
            let status = panel
                .data
                .get("status")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let primary = panel
                .data
                .get("primary")
                .and_then(|value| value.get("text"))
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let message = panel
                .data
                .get("message")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            return v_flex()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.text_primary)
                        .child(if primary.is_empty() {
                            status.to_string()
                        } else {
                            primary.to_string()
                        }),
                )
                .when(!message.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(12.5))
                            .text_color(palette.text_secondary)
                            .child(message.to_string()),
                    )
                })
                .into_any_element();
        }
        if panel.panel_type == "smart-target" {
            let kind = panel
                .data
                .get("kind")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let raw_title = panel
                .data
                .get("title")
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            let title = if raw_title.is_empty() {
                tr(
                    &self.state,
                    if kind == "url" {
                        "plugin.smart-target.openUrl"
                    } else {
                        "plugin.smart-target.openPath"
                    },
                )
            } else {
                tr(&self.state, raw_title)
            };
            let target = panel
                .data
                .get("subtitle")
                .and_then(|value| value.as_str())
                .filter(|value| !value.is_empty())
                .or_else(|| panel.data.get("target").and_then(|value| value.as_str()))
                .unwrap_or_default()
                .to_string();
            let leading_icon = panel
                .icon
                .clone()
                .map(|image| {
                    img(ImageSource::Image(image))
                        .size(px(24.0))
                        .object_fit(ObjectFit::Contain)
                        .into_any_element()
                })
                .unwrap_or_else(|| {
                    let fallback = if kind == "url" {
                        IconName::Globe
                    } else {
                        IconName::Folder
                    };
                    Icon::new(fallback)
                        .size(px(18.0))
                        .text_color(palette.text_primary)
                        .into_any_element()
                });
            return h_flex()
                .gap(px(12.0))
                .items_center()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(40.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .bg(palette.bg_secondary)
                        .border_1()
                        .border_color(palette.border)
                        .child(leading_icon),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.text_primary)
                                .child(title),
                        )
                        .when(!target.is_empty(), |this| {
                            this.child(
                                div()
                                    .font_family("Consolas")
                                    .text_size(px(12.5))
                                    .text_color(palette.text_secondary)
                                    .child(target),
                            )
                        }),
                )
                .into_any_element();
        }
        let text =
            serde_json::to_string_pretty(&panel.data).unwrap_or_else(|_| panel.data.to_string());
        let text = text.chars().take(2000).collect::<String>();
        div()
            .font_family("Consolas")
            .text_size(px(12.0))
            .text_color(palette.text_secondary)
            .child(text)
            .into_any_element()
    }

    /// 沉浸式插件容器：无搜索栏，占满窗口。
    fn render_immersive(&self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        if let Some(panel) = &self.panel {
            return self.render_panel(panel, cx);
        }
        div()
            .flex_1()
            .p_4()
            .text_color(self.palette.text_secondary)
            .child(tr(&self.state, "search.ready"))
            .into_any_element()
    }

    /// 底栏：纯文本动作 + 等宽快捷键提示 + 右侧设置入口（背景色带由外层 G2 画布绘制，避免方角溢出）。
    fn render_footer(&self, cx: &mut gpui_kit::Context<Self>) -> AnyElement {
        if !self.should_show_footer() {
            return div().into_any_element();
        }
        let palette = self.palette;
        let footer_font = self.metrics.footer_font_family.clone();
        let footer_size = px(self.metrics.footer_font_size);
        let actions: Vec<ActionInfo> = self
            .results
            .get(self.selected)
            .map(|item| item.actions.clone())
            .unwrap_or_default();

        h_flex()
            .h(px(self.metrics.footer_height))
            .flex_shrink_0()
            .px(px(16.0))
            .gap(px(14.0))
            .items_center()
            .border_t_1()
            .border_color(palette.border)
            .text_size(footer_size)
            .when(!footer_font.is_empty(), |this| {
                this.font_family(footer_font)
            })
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(14.0))
                    .items_center()
                    .children(actions.iter().enumerate().map(|(index, action)| {
                        let selected = index == self.selected_action;
                        let action_id = action.id.clone();
                        h_flex()
                            .id(("footer-action", index))
                            .gap(px(5.0))
                            .items_center()
                            .when(selected, |this| {
                                this.text_color(palette.text_primary)
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!selected, |this| {
                                this.text_color(palette.text_secondary)
                                    .hover(move |style| style.text_color(palette.text_primary))
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_with_action(action_id.clone(), window, cx);
                            }))
                            .child(action.label.clone())
                            .when(!action.shortcut_key.is_empty(), |this| {
                                this.child(
                                    div()
                                        .font_family("Consolas")
                                        .text_size(px(11.0))
                                        .text_color(palette.text_secondary)
                                        .child(action.shortcut_key.clone()),
                                )
                            })
                    })),
            )
            .child(
                h_flex()
                    .id("footer-settings")
                    .flex_shrink_0()
                    .gap(px(5.0))
                    .items_center()
                    .text_color(palette.text_secondary)
                    .hover(move |style| style.text_color(palette.text_primary))
                    .on_click(cx.listener(|this, _, _, _| {
                        this.host.show_settings_window();
                    }))
                    .child(tr(&self.state, "footer.settings"))
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(11.0))
                            .child("^,"),
                    ),
            )
            .into_any_element()
    }
}

/// 隐藏方式的可读标签。
fn exclude_kind_label(kind: ExclusionKind, state: &AppState) -> String {
    let key = match kind {
        ExclusionKind::Exact => "search.excludeExactLabel",
        ExclusionKind::PathPrefix => "search.excludeFolderLabel",
        ExclusionKind::Contains => "search.excludeKeywordLabel",
    };
    tr(state, key)
}

/// 隐藏方式用于稳定元素 ID 的键。
fn exclusion_key(kind: &ExclusionKind) -> &'static str {
    match kind {
        ExclusionKind::Exact => "exact",
        ExclusionKind::PathPrefix => "path-prefix",
        ExclusionKind::Contains => "contains",
    }
}
