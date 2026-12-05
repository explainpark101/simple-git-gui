use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::color_picker::ColorSelect;
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{InteractiveElement as _, *};

use crate::app::busy::BusyKind;
use crate::app::cli_tools::CliToolKind;
use crate::app::editor::{EditorPreset, ZED_DOWNLOAD_URL};
use crate::app::i18n::{Locale, UiText};
use crate::app::ai_provider::{
    is_builtin_cli_id, AiAuthKind, AiProviderKind, AiProviderPreset, CommitAiFormMode,
    LocalLlmPreset, ACTIVE_AUTO, CHAT_PATH_PRESETS,
};
use crate::app::prefs::{
    settings_path, BranchSyncDisplay, CommitAiHttpMode, CommitAiStyle, PullStrategy,
    StatusColors, TerminalShellKind, ThemePreference, COMFORTABLE_TERMINAL_LINE_HEIGHT,
    DEFAULT_TERMINAL_LINE_HEIGHT,
};
use crate::app::render::status_style::display_label;
use crate::app::settings_nav::SettingsSection;
use crate::app::view::AppView;
use crate::app::widgets::{
    action_btn, display_btn, hoverable_switch, icon_btn, icon_danger_btn, list_row_btn, menu_item,
    with_busy, with_busy_bottom_progress,
};

/// Field label inside a settings card — heavier than list item names.
fn field_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_sm()
        .font_semibold()
        .text_left()
        .line_height(relative(1.35))
        .child(text.into())
}

fn section_shell(
    section: SettingsSection,
    view: &AppView,
    query: &str,
    t: UiText,
    content: impl IntoElement,
) -> Option<AnyElement> {
    if !section.matches_query(query, t) {
        return None;
    }
    Some(
        div()
            .id(SharedString::from(format!("settings-section-{section:?}")))
            .w_full()
            .anchor_scroll(Some(view.settings_anchors.get(section)))
            .child(content)
            .into_any_element(),
    )
}

fn middle_drag_scroll(
    el: Stateful<Div>,
    scroll: ScrollHandle,
    view: &AppView,
    cx: &mut Context<AppView>,
) -> Stateful<Div> {
    let scroll_down = scroll.clone();
    el.when(view.middle_scroll.is_some(), |this| {
        this.cursor(CursorStyle::ResizeUpDown)
    })
    .on_mouse_down(
        MouseButton::Middle,
        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            this.begin_middle_scroll(scroll_down.clone(), event.position, cx);
        }),
    )
    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
        if this.middle_scroll.is_none() {
            return;
        }
        this.update_middle_scroll(event.position, event.pressed_button, cx);
    }))
    .on_mouse_up(
        MouseButton::Middle,
        cx.listener(|this, _, _, cx| {
            this.end_middle_scroll(cx);
        }),
    )
}

fn pull_strategy_card(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let current = view.pull_strategy;
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.pull_strategy))
        .child(
            div()
                .text_xs()
                .text_left()
                .line_height(relative(1.35))
                .text_color(cx.theme().muted_foreground)
                .child(t.pull_strategy_help),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_start()
                .gap_2()
                .children(PullStrategy::ALL.into_iter().map(|strategy| {
                    let (label, tip) = match strategy {
                        PullStrategy::Merge => (t.pull_strategy_merge, t.tip_pull_strategy_merge),
                        PullStrategy::Rebase => {
                            (t.pull_strategy_rebase, t.tip_pull_strategy_rebase)
                        }
                        PullStrategy::FfOnly => {
                            (t.pull_strategy_ff_only, t.tip_pull_strategy_ff_only)
                        }
                    };
                    display_btn(SharedString::from(format!("pull-strategy-{:?}", strategy)))
                        .outline()
                        .label(label)
                        .tooltip(tip)
                        .selected(current == strategy)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_pull_strategy(strategy, cx);
                        }))
                        .into_any_element()
                })),
        )
}

pub fn render(view: &AppView, cx: &mut Context<AppView>) -> impl IntoElement {
    let t = view.t();
    let path = view.repo_root_display();
    let editor = &view.preferred_editor;
    let theme = view.theme_pref;
    let locale = view.locale;
    let settings_file = settings_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "(unavailable)".into());
    let query = view.settings_search_input.read(cx).value().to_string();
    let toc_open = view.settings_toc_open;
    let settings_scroll = view.settings_scroll.clone();

    let appearance_card = div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.appearance))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.appearance_help),
        )
        .child(
            div()
                .flex()
                .justify_start()
                .gap_2()
                .child(
                    display_btn("theme-light")
                        .outline()
                        .icon(AssetIcon::Sun)
                        .label(t.theme_light)
                        .tooltip(t.tip_theme_light)
                        .selected(theme == ThemePreference::Light)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_theme_preference(ThemePreference::Light, window, cx)
                        })),
                )
                .child(
                    display_btn("theme-dark")
                        .outline()
                        .icon(AssetIcon::Moon)
                        .label(t.theme_dark)
                        .tooltip(t.tip_theme_dark)
                        .selected(theme == ThemePreference::Dark)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_theme_preference(ThemePreference::Dark, window, cx)
                        })),
                )
                .child(
                    display_btn("theme-system")
                        .outline()
                        .icon(AssetIcon::Monitor)
                        .label(t.theme_system)
                        .tooltip(t.tip_theme_system)
                        .selected(theme == ThemePreference::System)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_theme_preference(ThemePreference::System, window, cx)
                        })),
                ),
        );

    // Sticky search stays outside the scroll viewport. Middle-button hold
    // continuously scrolls relative to the press origin (above → up, below → down).
    let scroll_body = middle_drag_scroll(
        div()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&settings_scroll)
            .vertical_scrollbar(&settings_scroll),
        settings_scroll.clone(),
        view,
        cx,
    )
    .child(
        div()
            .id("settings-column")
            .w_full()
            .max_w(px(720.))
            .mx_auto()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_6()
            .p_6()
            .children(
                [
                    section_shell(
                        SettingsSection::Appearance,
                        view,
                        &query,
                        t,
                        appearance_card,
                    ),
                    section_shell(
                        SettingsSection::StatusColors,
                        view,
                        &query,
                        t,
                        status_colors_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::UiFont,
                        view,
                        &query,
                        t,
                        ui_font_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::InlineBlame,
                        view,
                        &query,
                        t,
                        inline_blame_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::DiffLineBackground,
                        view,
                        &query,
                        t,
                        diff_line_background_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::TerminalShell,
                        view,
                        &query,
                        t,
                        terminal_shell_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::TerminalFont,
                        view,
                        &query,
                        t,
                        terminal_font_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::CommitAi,
                        view,
                        &query,
                        t,
                        commit_ai_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::Language,
                        view,
                        &query,
                        t,
                        language_card(view, t, locale, cx),
                    ),
                    section_shell(
                        SettingsSection::ChangesView,
                        view,
                        &query,
                        t,
                        changes_view_card(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::HistoryColumns,
                        view,
                        &query,
                        t,
                        history_columns_section(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::AutoRefresh,
                        view,
                        &query,
                        t,
                        auto_refresh_card(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::Branches,
                        view,
                        &query,
                        t,
                        branches_card(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::ExternalEditor,
                        view,
                        &query,
                        t,
                        external_editor_card(view, t, editor, cx),
                    ),
                    section_shell(
                        SettingsSection::FetchOnOpen,
                        view,
                        &query,
                        t,
                        fetch_on_open_card(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::PullStrategy,
                        view,
                        &query,
                        t,
                        pull_strategy_card(view, t, cx),
                    ),
                    section_shell(
                        SettingsSection::Repository,
                        view,
                        &query,
                        t,
                        repository_card(view, t, &path, cx),
                    ),
                    section_shell(
                        SettingsSection::Updates,
                        view,
                        &query,
                        t,
                        updates_section(view, t, cx),
                    ),
                ]
                .into_iter()
                .flatten(),
            )
            .when(
                !query.trim().is_empty()
                    && SettingsSection::ALL
                        .iter()
                        .all(|s| !s.matches_query(&query, t)),
                |this| {
                    this.child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .text_left()
                            .child(t.settings_no_match),
                    )
                },
            )
            .child(
                div()
                    .text_xs()
                    .text_left()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{}: {settings_file}", t.settings_file)),
            ),
    );

    div()
        .id("settings-root")
        .size_full()
        .min_h_0()
        .flex()
        .flex_col()
        .child(
            div()
                .id("settings-search-bar")
                .w_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().background)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            Input::new(&view.settings_search_input)
                                .cleanable(true)
                                .appearance(true),
                        ),
                )
                .child(
                    icon_btn(
                        "settings-toc-toggle",
                        if toc_open {
                            AssetIcon::PanelRightClose
                        } else {
                            AssetIcon::PanelRightOpen
                        },
                    )
                    .accessibility_label(t.settings_toc)
                    .tooltip(if toc_open {
                        t.tip_settings_toc_hide
                    } else {
                        t.tip_settings_toc_show
                    })
                    .selected(toc_open)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_settings_toc(cx);
                    })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(scroll_body)
                .when(toc_open, |this| {
                    this.child(settings_toc_panel(view, &query, t, cx))
                }),
        )
}

fn settings_toc_panel(
    _view: &AppView,
    query: &str,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .id("settings-toc")
        .w(px(220.))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(cx.theme().border)
        .flex()
        .flex_col()
        .child(
            div()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .font_semibold()
                .text_sm()
                .text_left()
                .child(t.settings_toc),
        )
        .child(
            div()
                .id("settings-toc-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px_2()
                .py_2()
                .flex()
                .flex_col()
                .gap_1()
                .children(SettingsSection::ALL.into_iter().filter_map(|section| {
                    if !section.matches_query(query, t) {
                        return None;
                    }
                    let title = section.title(t);
                    Some(
                        display_btn(SharedString::from(format!("settings-toc:{title}")))
                            .ghost()
                            .w_full()
                            .px_2()
                            .py_1()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.scroll_to_settings_section(section, window, cx);
                            }))
                            .child(
                                div()
                                    .w_full()
                                    .text_sm()
                                    .text_left()
                                    .line_height(relative(1.35))
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(title),
                            )
                            .into_any_element(),
                    )
                })),
        )
}

fn language_card(
    _view: &AppView,
    t: UiText,
    locale: Locale,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.language))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.language_help),
        )
        .child(
            div()
                .flex()
                .justify_start()
                .gap_2()
                .children(Locale::ALL.into_iter().map(|item| {
                    let tip = match item {
                        Locale::English => t.tip_locale_en,
                        Locale::Korean => t.tip_locale_ko,
                    };
                    display_btn(SharedString::from(format!("locale-{}", item.label())))
                        .outline()
                        .label(item.label())
                        .tooltip(tip)
                        .selected(locale == item)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_locale(item, window, cx)
                        }))
                        .into_any_element()
                })),
        )
}

fn changes_view_card(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.changes_view))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.changes_view_help),
        )
        .child(
            div()
                .flex()
                .justify_start()
                .gap_2()
                .child(
                    display_btn("changes-flat")
                        .outline()
                        .label(t.changes_flat)
                        .tooltip(t.tip_changes_flat)
                        .selected(!view.changes_as_tree)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_changes_as_tree(false, cx)
                        })),
                )
                .child(
                    display_btn("changes-tree")
                        .outline()
                        .label(t.changes_tree)
                        .tooltip(t.tip_changes_tree)
                        .selected(view.changes_as_tree)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_changes_as_tree(true, cx)
                        })),
                ),
        )
}

fn history_columns_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let cols = &view.history_columns;
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.history_columns))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.history_columns_help),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(hoverable_switch(
                    "settings-hist-col-description",
                    Switch::new("settings-hist-col-description")
                        .label(t.history_col_description)
                        .checked(cols.description)
                        .tooltip(t.tip_history_col_description)
                        .on_click(cx.listener(|this, checked, _, cx| {
                            this.set_history_column_description(*checked, cx);
                        })),
                    cx,
                ))
                .child(hoverable_switch(
                    "settings-hist-col-date",
                    Switch::new("settings-hist-col-date")
                        .label(t.history_col_date)
                        .checked(cols.date)
                        .tooltip(t.tip_history_col_date)
                        .on_click(cx.listener(|this, checked, _, cx| {
                            this.set_history_column_date(*checked, cx);
                        })),
                    cx,
                ))
                .child(hoverable_switch(
                    "settings-hist-col-author",
                    Switch::new("settings-hist-col-author")
                        .label(t.history_col_author)
                        .checked(cols.author)
                        .tooltip(t.tip_history_col_author)
                        .on_click(cx.listener(|this, checked, _, cx| {
                            this.set_history_column_author(*checked, cx);
                        })),
                    cx,
                ))
                .child(hoverable_switch(
                    "settings-hist-col-commit",
                    Switch::new("settings-hist-col-commit")
                        .label(t.history_col_commit)
                        .checked(cols.commit)
                        .tooltip(t.tip_history_col_commit)
                        .on_click(cx.listener(|this, checked, _, cx| {
                            this.set_history_column_commit(*checked, cx);
                        })),
                    cx,
                )),
        )
}

fn auto_refresh_card(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.auto_refresh))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.auto_refresh_help),
        )
        .child(
            div()
                .flex()
                .justify_start()
                .gap_2()
                .child(
                    display_btn("auto-refresh-on")
                        .outline()
                        .label(t.auto_refresh_on)
                        .tooltip(t.tip_auto_refresh_on)
                        .selected(view.auto_refresh)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_auto_refresh(true, cx)
                        })),
                )
                .child(
                    display_btn("auto-refresh-off")
                        .outline()
                        .label(t.auto_refresh_off)
                        .tooltip(t.tip_auto_refresh_off)
                        .selected(!view.auto_refresh)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_auto_refresh(false, cx)
                        })),
                ),
        )
}

fn branches_card(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.branches))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.tip_show_remote_branches),
        )
        .child(hoverable_switch(
            "settings-show-remote-branches",
            Switch::new("settings-show-remote-branches")
                .label(t.show_remote_branches)
                .checked(view.show_remote_branches)
                .tooltip(t.tip_show_remote_branches)
                .on_click(cx.listener(|this, checked, _, cx| {
                    this.set_show_remote_branches(*checked, cx);
                })),
            cx,
        ))
        .child(field_label(t.branch_sync_display))
        .child(
            div()
                .text_xs()
                .text_left()
                .line_height(relative(1.35))
                .text_color(cx.theme().muted_foreground)
                .child(t.tip_branch_sync_display),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    display_btn("branch-sync-dot")
                        .outline()
                        .small()
                        .label(t.branch_sync_display_dot)
                        .tooltip(t.tip_branch_sync_display_dot)
                        .selected(view.branch_sync_display == BranchSyncDisplay::Dot)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_branch_sync_display(BranchSyncDisplay::Dot, cx);
                        })),
                )
                .child(
                    display_btn("branch-sync-counts")
                        .outline()
                        .small()
                        .label(t.branch_sync_display_counts)
                        .tooltip(t.tip_branch_sync_display_counts)
                        .selected(view.branch_sync_display == BranchSyncDisplay::Counts)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_branch_sync_display(BranchSyncDisplay::Counts, cx);
                        })),
                ),
        )
}

fn external_editor_card(
    view: &AppView,
    t: UiText,
    editor: &crate::app::editor::ExternalEditor,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().font_semibold().text_left().child(t.external_editor))
                .child(
                    display_btn("zed-install")
                        .ghost()
                        .small()
                        .icon(AssetIcon::Download)
                        .label(t.zed_install)
                        .tooltip(t.tip_zed_install)
                        .on_click(|_, _, cx| {
                            cx.open_url(ZED_DOWNLOAD_URL);
                        }),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.external_editor_help),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_start()
                .gap_2()
                .child(editor_select(view, t.tip_editor_select, cx))
                .child(
                    with_busy(
                        crate::app::widgets::confirm_btn(
                            "open-project-editor",
                            AssetIcon::ExternalLink,
                            cx,
                        )
                        .small()
                        .label(format!("{} {}", t.open_project_in, editor.label()))
                        .tooltip(t.tip_open_project)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_project_in_editor_busy(window, cx)
                        })),
                        view.busy,
                        BusyKind::OpenProject,
                    ),
                ),
        )
        .when(editor.preset == EditorPreset::Custom, |this| {
            this.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&view.custom_editor_input)),
                    )
                    .child(
                        with_busy(
                            action_btn("save-custom-editor", AssetIcon::Save)
                                .outline()
                                .small()
                                .label(t.save_command)
                                .tooltip(t.tip_save_command)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.save_custom_editor_command(window, cx)
                                })),
                            view.busy,
                            BusyKind::SaveEditor,
                        ),
                    ),
            )
        })
}

fn fetch_on_open_card(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.fetch_on_open))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.fetch_on_open_help),
        )
        .child(
            div()
                .flex()
                .justify_start()
                .gap_2()
                .child(
                    display_btn("ask-fetch-on")
                        .outline()
                        .label(t.ask_fetch_on)
                        .tooltip(t.tip_ask_fetch_on)
                        .selected(view.ask_fetch_on_open)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_ask_fetch_on_open(true, cx)
                        })),
                )
                .child(
                    display_btn("ask-fetch-off")
                        .outline()
                        .label(t.ask_fetch_off)
                        .tooltip(t.tip_ask_fetch_off)
                        .selected(!view.ask_fetch_on_open)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_ask_fetch_on_open(false, cx)
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_left()
                        .font_semibold()
                        .child(t.fetch_prompt_muted_list),
                )
                .child(
                    action_btn("mute-current-fetch", AssetIcon::Ban)
                        .outline()
                        .small()
                        .label(t.mute_current_repo)
                        .tooltip(t.tip_mute_current_repo)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.mute_current_fetch_prompt(cx)
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.fetch_prompt_muted_help),
        )
        .when(view.fetch_prompt_muted.is_empty(), |this| {
            this.child(
                div()
                    .text_xs()
                    .text_left()
                    .text_color(cx.theme().muted_foreground)
                    .child(t.fetch_prompt_muted_empty),
            )
        })
        .children(view.fetch_prompt_muted.iter().cloned().map(|root| {
            let root_unmute = root.clone();
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_left()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(root),
                )
                .child(
                    action_btn(
                        SharedString::from(format!("unmute-fetch:{root_unmute}")),
                        AssetIcon::RotateCcw,
                    )
                    .outline()
                    .small()
                    .label(t.unmute_fetch_prompt)
                    .tooltip(t.tip_unmute_fetch_prompt)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.unmute_fetch_prompt(root_unmute.clone(), cx);
                    })),
                )
                .into_any_element()
        }))
}

fn repository_card(
    view: &AppView,
    t: UiText,
    path: &str,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .flex_1()
                        .child(div().font_semibold().text_left().child(t.repository))
                        .child(
                            div()
                                .text_xs()
                                .text_left()
                                .text_color(cx.theme().muted_foreground)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(format!("{}: {path}", t.current_path)),
                        ),
                )
                .child(
                    with_busy(
                        action_btn("settings-open-folder", AssetIcon::FolderOpen)
                            .primary()
                            .small()
                            .label(t.open_folder)
                            .tooltip(t.tip_open_folder)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_folder(window, cx)
                            })),
                        view.busy,
                        BusyKind::OpenFolder,
                    ),
                ),
        )
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_left()
                .child(t.recent_projects),
        )
        .child(
            div()
                .id("settings-recent-repos")
                .h(px(200.))
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when(view.recent_repos.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .text_left()
                                    .child(t.recent_projects_empty),
                            )
                        })
                        .children(view.recent_repos.iter().enumerate().map(|(i, repo)| {
                            let open_path = repo.clone();
                            let tip = t.tip_open_recent;
                            list_row_btn(
                                SharedString::from(format!("settings-recent:{i}")),
                                repo.clone(),
                            )
                            .tooltip(tip)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_repo_path(
                                    std::path::PathBuf::from(open_path.clone()),
                                    cx,
                                );
                            }))
                            .into_any_element()
                        })),
                ),
        )
}

fn updates_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let version = crate::app::update::current_version();
    let latest = view
        .update_available
        .as_ref()
        .map(|info| info.version.clone());
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.updates))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.updates_help),
        )
        .child(
            div()
                .text_sm()
                .text_left()
                .line_height(relative(1.35))
                .child(format!("{}: {version}", t.current_version)),
        )
        .when_some(latest, |this, ver| {
            this.child(
                div()
                    .text_sm()
                    .text_left()
                    .line_height(relative(1.35))
                    .child(format!("{}: {ver}", t.update_available)),
            )
        })
        .child(
            div()
                .flex()
                .justify_start()
                .items_center()
                .gap_3()
                .child(hoverable_switch(
                    "auto-check-updates",
                    Switch::new("auto-check-updates")
                        .checked(view.auto_check_updates)
                        .label(t.auto_check_updates)
                        .on_click(cx.listener(|this, checked, _, cx| {
                            this.set_auto_check_updates(*checked, cx);
                        })),
                    cx,
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(if view.auto_check_updates {
                            t.tip_auto_check_updates_on
                        } else {
                            t.tip_auto_check_updates_off
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(with_busy(
                    action_btn("check-for-updates", AssetIcon::RefreshCw)
                        .outline()
                        .label(t.check_for_updates)
                        .tooltip(t.tip_check_for_updates)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.check_for_updates(false, window, cx);
                        })),
                    view.busy,
                    BusyKind::CheckUpdate,
                ))
                .when(view.update_available.is_some(), |this| {
                    this.child(with_busy(
                        action_btn("download-update", AssetIcon::CloudDownload)
                            .primary()
                            .label(t.download_update)
                            .tooltip(t.tip_download_update)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.download_available_update(cx);
                            })),
                        view.busy,
                        BusyKind::DownloadUpdate,
                    ))
                }),
        )
}

fn inline_blame_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.inline_blame))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.tip_inline_blame),
        )
        .child(hoverable_switch(
            "settings-inline-blame",
            Switch::new("settings-inline-blame")
                .label(t.inline_blame)
                .checked(view.show_inline_blame)
                .tooltip(t.tip_inline_blame)
                .on_click(cx.listener(|this, checked, _, cx| {
                    this.set_show_inline_blame(*checked, cx);
                })),
            cx,
        ))
}

fn diff_line_background_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.diff_line_background))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.tip_diff_line_background),
        )
        .child(hoverable_switch(
            "settings-diff-line-bg",
            Switch::new("settings-diff-line-bg")
                .label(t.diff_line_background)
                .checked(view.show_diff_line_background)
                .tooltip(t.tip_diff_line_background)
                .on_click(cx.listener(|this, checked, _, cx| {
                    this.set_show_diff_line_background(*checked, cx);
                })),
            cx,
        ))
}

fn ui_font_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let query = view.ui_font_input.read(cx).value().to_string();
    let fonts = view.system_font_names.as_deref().unwrap_or(&[]);

    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().font_semibold().text_left().child(t.ui_font))
                .child(
                    display_btn("ui-font-reset")
                        .ghost()
                        .small()
                        .icon(AssetIcon::RotateCcw)
                        .label(t.reset_status_colors)
                        .tooltip(t.tip_reset_ui_font)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reset_ui_font(window, cx);
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.ui_font_help),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.tip_font_search),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .line_height(relative(1.35))
                .child(format!(
                    "{}: {}",
                    t.font_current,
                    if view.ui_font_family.trim().is_empty() {
                        t.font_theme_default.to_string()
                    } else {
                        view.ui_font_family.clone()
                    }
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&view.ui_font_input).cleanable(true)),
                )
                .child(
                    action_btn("apply-ui-font", AssetIcon::Save)
                        .outline()
                        .small()
                        .label(t.save)
                        .tooltip(t.tip_apply_ui_font)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_ui_font_from_input(window, cx);
                        })),
                ),
        )
        .child(system_font_picker_list(
            "ui-font",
            fonts,
            &query,
            &view.ui_font_family,
            true,
            t,
            cx,
        ))
}

fn commit_ai_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let style = view.commit_ai.style;
    let http_mode = view.commit_ai.http_mode;
    let active = view.commit_ai.active_provider_id.clone();
    let providers = view.commit_ai.providers.clone();
    let form = view.commit_ai_form.clone();
    let form_open = form.is_open();
    let current_chat_path = view.commit_ai_path_input.read(cx).value().to_string();
    let editing_kind = match &form {
        CommitAiFormMode::AddHttp => Some(AiProviderKind::OpenAiCompatible),
        CommitAiFormMode::AddCursor => Some(AiProviderKind::CursorCli),
        CommitAiFormMode::AddCodex => Some(AiProviderKind::CodexCli),
        CommitAiFormMode::Edit(id) => providers.iter().find(|p| &p.id == id).map(|p| p.kind),
        CommitAiFormMode::Closed => None,
    };
    let show_http = matches!(editing_kind, Some(AiProviderKind::OpenAiCompatible));
    let show_cursor = matches!(editing_kind, Some(AiProviderKind::CursorCli));
    let show_cli = matches!(
        editing_kind,
        Some(AiProviderKind::CursorCli | AiProviderKind::CodexCli)
    );
    let form_cli_installed = match editing_kind {
        Some(AiProviderKind::CursorCli) => view
            .cli_status_cursor
            .as_ref()
            .and_then(|s| s.binary.as_ref())
            .is_some(),
        Some(AiProviderKind::CodexCli) => view
            .cli_status_codex
            .as_ref()
            .and_then(|s| s.binary.as_ref())
            .is_some(),
        _ => {
            let bin = view.commit_ai_cli_bin_input.read(cx).value();
            !bin.trim().is_empty() && std::path::Path::new(bin.as_ref()).is_file()
        }
    };
    let auth = view.commit_ai_form_auth;
    let docs_url = view.commit_ai_docs_input.read(cx).value().to_string();
    let models = view.commit_ai_models.clone();
    let models_error = view.commit_ai_models_error.clone();
    let models_loading = view.commit_ai_models_task.is_some();
    let current_model = view.commit_ai_model_input.read(cx).value().to_string();
    let style_tips = [
        (CommitAiStyle::Conventional, t.tip_commit_ai_style_conventional),
        (CommitAiStyle::Free, t.tip_commit_ai_style_free),
    ];
    let http_mode_tips = [
        (
            CommitAiHttpMode::Streaming,
            t.tip_commit_ai_http_mode_streaming,
        ),
        (
            CommitAiHttpMode::Completion,
            t.tip_commit_ai_http_mode_completion,
        ),
    ];

    div()
        .id("settings-commit-ai")
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.commit_ai))
        .child(
            div()
                .text_xs()
                .text_left()
                .line_height(relative(1.35))
                .text_color(cx.theme().muted_foreground)
                .child(t.commit_ai_help),
        )
        .child(field_label(t.commit_ai_active))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    display_btn("commit-ai-active:auto")
                        .outline()
                        .small()
                        .label("Auto")
                        .tooltip(t.tip_commit_ai_active_auto)
                        .selected(active == ACTIVE_AUTO || active.is_empty())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_commit_ai_active_provider(ACTIVE_AUTO, cx);
                        })),
                )
                .children(providers.iter().map(|p| {
                    let id = p.id.clone();
                    let id_sel = id.clone();
                    let label = p.title.clone();
                    let selected = active == id;
                    display_btn(SharedString::from(format!("commit-ai-active:{id}")))
                        .outline()
                        .small()
                        .label(label)
                        .selected(selected)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_commit_ai_active_provider(id_sel.clone(), cx);
                        }))
                        .into_any_element()
                })),
        )
        .child(field_label(t.commit_ai_style))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(style_tips.into_iter().map(|(kind, tip)| {
                    display_btn(SharedString::from(format!("commit-ai-style:{}", kind.label())))
                        .outline()
                        .small()
                        .label(kind.label().to_string())
                        .tooltip(tip)
                        .selected(style == kind)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_commit_ai_style(kind, cx);
                        }))
                        .into_any_element()
                })),
        )
        .child(field_label(t.commit_ai_http_mode))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(http_mode_tips.into_iter().map(|(kind, tip)| {
                    display_btn(SharedString::from(format!(
                        "commit-ai-http-mode:{}",
                        kind.label()
                    )))
                    .outline()
                    .small()
                    .label(kind.label().to_string())
                    .tooltip(tip)
                    .selected(http_mode == kind)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_commit_ai_http_mode(kind, cx);
                    }))
                    .into_any_element()
                })),
        )
        .child(field_label(t.commit_ai_timeout))
        .child(
            div()
                .text_xs()
                .text_left()
                .line_height(relative(1.35))
                .text_color(cx.theme().muted_foreground)
                .child(t.tip_commit_ai_timeout),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&view.commit_ai_timeout_input)),
                )
                .child(
                    action_btn("commit-ai-timeout-save", AssetIcon::Save)
                        .outline()
                        .small()
                        .label(t.save)
                        .tooltip(t.tip_commit_ai_timeout)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_commit_ai_timeout_from_input(window, cx);
                        })),
                ),
        )
        .child(field_label(t.commit_ai_builtin_clis))
        .child(builtin_cli_card(view, CliToolKind::Cursor, t, cx))
        .child(builtin_cli_card(view, CliToolKind::Codex, t, cx))
        .child(field_label(t.commit_ai_providers))
        .when(providers.is_empty(), |this| {
            this.child(
                div()
                    .text_xs()
                    .line_height(relative(1.35))
                    .text_color(cx.theme().muted_foreground)
                    .child(t.commit_ai_no_providers),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(providers.iter().enumerate().map(|(idx, p)| {
                    let id = p.id.clone();
                    let id_edit = id.clone();
                    let id_up = id.clone();
                    let id_down = id.clone();
                    let id_rm = id.clone();
                    let id_en = id.clone();
                    let enabled = p.enabled;
                    let builtin = is_builtin_cli_id(&id);
                    let last = idx + 1 >= providers.len();
                    let kind_label = p.kind.label();
                    let title = p.title.clone();
                    let meta = if p.kind == AiProviderKind::OpenAiCompatible {
                        format!("{kind_label} · {}", p.model)
                    } else {
                        kind_label.to_string()
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .py_1()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .line_height(relative(1.35))
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .line_height(relative(1.35))
                                        .text_color(cx.theme().muted_foreground)
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(meta),
                                ),
                        )
                        .child(hoverable_switch(
                            SharedString::from(format!("commit-ai-en:{id}")),
                            Switch::new(SharedString::from(format!("commit-ai-en:{id}")))
                                .checked(enabled)
                                .tooltip(t.commit_ai_enabled)
                                .on_click(cx.listener(move |this, checked, _, cx| {
                                    this.set_commit_ai_provider_enabled(
                                        id_en.clone(),
                                        *checked,
                                        cx,
                                    );
                                })),
                            cx,
                        ))
                        .child(
                            icon_btn(
                                SharedString::from(format!("commit-ai-edit:{id}")),
                                AssetIcon::Pencil,
                            )
                            .tooltip(t.tip_edit_commit_ai_provider)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_commit_ai_edit(id_edit.clone(), window, cx);
                            })),
                        )
                        .child(
                            icon_btn(
                                SharedString::from(format!("commit-ai-up:{id}")),
                                AssetIcon::ArrowUp,
                            )
                            .tooltip(t.tip_move_commit_ai_provider_up)
                            .disabled(idx == 0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.move_commit_ai_provider(id_up.clone(), -1, cx);
                            })),
                        )
                        .child(
                            icon_btn(
                                SharedString::from(format!("commit-ai-down:{id}")),
                                AssetIcon::ArrowDown,
                            )
                            .tooltip(t.tip_move_commit_ai_provider_down)
                            .disabled(last)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.move_commit_ai_provider(id_down.clone(), 1, cx);
                            })),
                        )
                        .child(
                            icon_danger_btn(
                                SharedString::from(format!("commit-ai-rm:{id}")),
                                if builtin {
                                    AssetIcon::Ban
                                } else {
                                    AssetIcon::Trash
                                },
                            )
                            .tooltip(if builtin {
                                t.tip_disable_builtin_cli
                            } else {
                                t.tip_remove_commit_ai_provider
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_commit_ai_provider(id_rm.clone(), cx);
                            })),
                        )
                        .into_any_element()
                })),
        )
        .when(!form_open, |this| {
            this.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        action_btn("commit-ai-add-http", AssetIcon::Plus)
                            .outline()
                            .small()
                            .label(t.commit_ai_add_http)
                            .tooltip(t.tip_commit_ai_add_http)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_commit_ai_add_http(window, cx);
                            })),
                    )
                    .child(
                        action_btn("commit-ai-add-cursor", AssetIcon::Plus)
                            .outline()
                            .small()
                            .label(t.commit_ai_add_cursor)
                            .tooltip(t.tip_commit_ai_add_cursor)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_commit_ai_add_cursor(window, cx);
                            })),
                    )
                    .child(
                        action_btn("commit-ai-add-codex", AssetIcon::Plus)
                            .outline()
                            .small()
                            .label(t.commit_ai_add_codex)
                            .tooltip(t.tip_commit_ai_add_codex)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_commit_ai_add_codex(window, cx);
                            })),
                    ),
            )
        })
        .when(form_open, |this| {
            this.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .font_semibold()
                            .text_sm()
                            .text_left()
                            .child(match &form {
                                CommitAiFormMode::Edit(_) => t.commit_ai_form_edit,
                                _ => t.commit_ai_form_add,
                            }),
                    )
                    .when(show_http, |form_el| {
                        form_el
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(t.commit_ai_fill_preset),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(AiProviderPreset::HTTP_PRESETS.into_iter().map(
                                        |preset| {
                                            display_btn(SharedString::from(format!(
                                                "commit-ai-fill:{}",
                                                preset.slug()
                                            )))
                                            .outline()
                                            .small()
                                            .label(preset.title().to_string())
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.apply_commit_ai_http_preset(
                                                    preset, window, cx,
                                                );
                                            }))
                                            .into_any_element()
                                        },
                                    )),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(t.commit_ai_local_llm),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(LocalLlmPreset::ALL.into_iter().map(|preset| {
                                        display_btn(SharedString::from(format!(
                                            "commit-ai-local:{}",
                                            preset.label()
                                        )))
                                        .outline()
                                        .small()
                                        .label(preset.label().to_string())
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.apply_commit_ai_local_preset(preset, window, cx);
                                        }))
                                        .into_any_element()
                                    })),
                            )
                    })
                    .child(field_label(t.commit_ai_provider_title))
                    .child(Input::new(&view.commit_ai_title_input))
                    .when(show_http || show_cli, |form_el| {
                        form_el.child(
                            div()
                                .flex()
                                .items_end()
                                .gap_2()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(field_label(t.commit_ai_provider_docs))
                                        .child(Input::new(&view.commit_ai_docs_input)),
                                )
                                .when(!docs_url.trim().is_empty(), |row| {
                                    let url = docs_url.clone();
                                    row.child(
                                        icon_btn("commit-ai-open-docs", AssetIcon::ExternalLink)
                                            .tooltip(t.tip_commit_ai_open_docs)
                                            .on_click(move |_, _, cx| {
                                                cx.open_url(&url);
                                            }),
                                    )
                                }),
                        )
                    })
                    .when(show_http, |form_el| {
                        form_el
                            .child(field_label(t.commit_ai_provider_base))
                            .child(Input::new(&view.commit_ai_base_input))
                            .child(field_label(t.commit_ai_provider_path))
                            .child(Input::new(&view.commit_ai_path_input))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(CHAT_PATH_PRESETS.iter().map(|path| {
                                        let path_set = (*path).to_string();
                                        let selected = current_chat_path.trim() == *path;
                                        display_btn(SharedString::from(format!(
                                            "commit-ai-path-preset:{path}"
                                        )))
                                        .outline()
                                        .small()
                                        .label((*path).to_string())
                                        .tooltip(t.tip_commit_ai_chat_path_preset)
                                        .selected(selected)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.set_commit_ai_chat_path(
                                                path_set.clone(),
                                                window,
                                                cx,
                                            );
                                        }))
                                        .into_any_element()
                                    })),
                            )
                            .child(field_label(t.commit_ai_provider_auth))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(AiAuthKind::ALL.into_iter().map(|kind| {
                                        display_btn(SharedString::from(format!(
                                            "commit-ai-auth:{}",
                                            kind.label()
                                        )))
                                        .outline()
                                        .small()
                                        .label(kind.label().to_string())
                                        .selected(auth == kind)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_commit_ai_form_auth(kind, cx);
                                        }))
                                        .into_any_element()
                                    })),
                            )
                            .when(auth == AiAuthKind::Header, |this| {
                                this.child(field_label(t.commit_ai_provider_auth_header))
                                    .child(Input::new(&view.commit_ai_auth_header_input))
                            })
                            .when(auth == AiAuthKind::Query, |this| {
                                this.child(field_label(t.commit_ai_provider_auth_query))
                                    .child(Input::new(&view.commit_ai_auth_query_input))
                            })
                            .when(auth != AiAuthKind::None, |this| {
                                this.child(field_label(t.commit_ai_provider_key))
                                    .child(Input::new(&view.commit_ai_key_input))
                                    .child(field_label(t.commit_ai_provider_key_env))
                                    .child(Input::new(&view.commit_ai_key_env_input))
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(field_label(t.commit_ai_provider_model))
                                    .child(
                                        action_btn("commit-ai-refresh-models", AssetIcon::RefreshCw)
                                            .outline()
                                            .small()
                                            .label(t.commit_ai_fetch_models)
                                            .tooltip(t.tip_commit_ai_fetch_models)
                                            .loading(models_loading)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.refresh_commit_ai_models(window, cx);
                                            })),
                                    ),
                            )
                            .child(Input::new(&view.commit_ai_model_input))
                            .when(!models.is_empty(), |this| {
                                this.child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap_2()
                                        .children(models.into_iter().map(|model| {
                                            let selected = current_model == model;
                                            let model_set = model.clone();
                                            display_btn(SharedString::from(format!(
                                                "commit-ai-model:{model}"
                                            )))
                                            .outline()
                                            .small()
                                            .label(model)
                                            .selected(selected)
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.set_commit_ai_model(
                                                    model_set.clone(),
                                                    window,
                                                    cx,
                                                );
                                            }))
                                            .into_any_element()
                                        })),
                                )
                            })
                            .when_some(models_error, |this, err| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .line_height(relative(1.35))
                                        .text_color(cx.theme().danger)
                                        .child(err),
                                )
                            })
                    })
                    .when(show_cursor, |form_el| {
                        form_el
                            .child(field_label(t.commit_ai_provider_key))
                            .child(Input::new(&view.commit_ai_key_input))
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(relative(1.35))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(t.tip_commit_ai_cursor_api_key),
                            )
                            .child(field_label(t.commit_ai_provider_key_env))
                            .child(Input::new(&view.commit_ai_key_env_input))
                            .child(field_label(t.commit_ai_provider_model))
                            .child(Input::new(&view.commit_ai_model_input))
                    })
                    .when(show_cli, |form_el| {
                        form_el
                            .child(field_label(t.commit_ai_cli_bin))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Input::new(&view.commit_ai_cli_bin_input)),
                                    )
                                    .child(with_busy(
                                        action_btn("commit-ai-detect-cli", AssetIcon::Search)
                                            .outline()
                                            .small()
                                            .label(t.commit_ai_detect_cli)
                                            .tooltip(t.tip_commit_ai_detect_cli)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.detect_commit_ai_cli_bin(window, cx);
                                            })),
                                        view.busy,
                                        BusyKind::InstallCli,
                                    ))
                                    .child(with_busy_bottom_progress(
                                        action_btn("commit-ai-install-cli", AssetIcon::Download)
                                            .outline()
                                            .small()
                                            .label(if form_cli_installed {
                                                t.commit_ai_cli_installed
                                            } else {
                                                t.commit_ai_install_cli
                                            })
                                            .tooltip(if form_cli_installed {
                                                t.tip_commit_ai_cli_installed
                                            } else {
                                                t.tip_commit_ai_install_cli
                                            })
                                            .disabled(form_cli_installed)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.install_commit_ai_cli_bin(window, cx);
                                            })),
                                        view.busy,
                                        BusyKind::InstallCli,
                                        view.cli_install_progress,
                                        cx,
                                    ))
                                    .child(
                                        action_btn("commit-ai-browse-cli", AssetIcon::FolderOpen)
                                            .outline()
                                            .small()
                                            .label(t.commit_ai_browse_cli)
                                            .tooltip(t.tip_commit_ai_browse_cli)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.browse_commit_ai_cli_bin(window, cx);
                                            })),
                                    ),
                            )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                display_btn("commit-ai-form-cancel")
                                    .outline()
                                    .small()
                                    .label(t.cancel)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_commit_ai_form(cx);
                                    })),
                            )
                            .child(
                                action_btn("commit-ai-form-save", AssetIcon::Save)
                                    .outline()
                                    .small()
                                    .label(t.save)
                                    .tooltip(t.tip_apply_commit_ai_provider)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_commit_ai_form(window, cx);
                                    })),
                            ),
                    ),
            )
        })
}

fn builtin_cli_card(
    view: &AppView,
    kind: CliToolKind,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    // Never call cli_tools::status() here — it shells out and froze Settings every frame.
    let status = match kind {
        CliToolKind::Cursor => view.cli_status_cursor.as_ref(),
        CliToolKind::Codex => view.cli_status_codex.as_ref(),
    };
    let probing = view.cli_status_task.is_some() && status.is_none();
    let title = kind.label().to_string();
    let cursor_key = matches!(kind, CliToolKind::Cursor)
        && (view
            .commit_ai
            .provider_by_id(crate::app::ai_provider::BUILTIN_CURSOR_ID)
            .is_some_and(|p| p.resolve_api_key().is_some())
            || crate::app::cli_tools::discover_cursor_api_key().is_some());
    let status_text = if probing {
        "…".into()
    } else {
        match kind {
            CliToolKind::Cursor => match (
                status.and_then(|s| s.binary.as_ref()),
                cursor_key,
                status.and_then(|s| s.source),
            ) {
                (None, false, _) => t.commit_ai_cli_status_missing.to_string(),
                (None, true, _) => "API key set — install agent CLI".into(),
                (Some(path), true, Some(source)) => {
                    let ready = t.commit_ai_cli_status_ready.replace("{source}", source);
                    format!("{ready} · key · {path}")
                }
                (Some(path), false, Some(source)) => {
                    let ready = t.commit_ai_cli_status_ready.replace("{source}", source);
                    format!("{ready} · paste API key · {path}")
                }
                (Some(path), _, _) => path.clone(),
            },
            CliToolKind::Codex => match (
                status.and_then(|s| s.binary.as_ref()),
                status.and_then(|s| s.logged_in),
                status.and_then(|s| s.source),
            ) {
                (None, _, _) => t.commit_ai_cli_status_missing.to_string(),
                (Some(_), Some(false), _) => t.commit_ai_cli_status_needs_login.to_string(),
                (Some(path), _, Some(source)) => {
                    let ready = t.commit_ai_cli_status_ready.replace("{source}", source);
                    format!("{ready} · {path}")
                }
                (Some(path), _, None) => path.clone(),
            },
        }
    };
    let id = match kind {
        CliToolKind::Cursor => "builtin-cli-cursor",
        CliToolKind::Codex => "builtin-cli-codex",
    };
    let installed = !probing && status.and_then(|s| s.binary.as_ref()).is_some();
    let install_label = if installed {
        t.commit_ai_cli_installed
    } else {
        t.commit_ai_install_cli
    };
    let install_tip = if installed {
        t.tip_commit_ai_cli_installed
    } else {
        t.tip_commit_ai_install_cli
    };

    div()
        .flex()
        .flex_col()
        .gap_2()
        .min_w_0()
        .py_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .line_height(relative(1.35))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_xs()
                                .line_height(relative(1.35))
                                .text_color(cx.theme().muted_foreground)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(status_text),
                        ),
                )
                .child(with_busy_bottom_progress(
                    action_btn(
                        SharedString::from(format!("{id}-install")),
                        AssetIcon::Download,
                    )
                    .outline()
                    .small()
                    .label(install_label)
                    .tooltip(install_tip)
                    .disabled(installed)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.install_builtin_cli(kind, window, cx);
                    })),
                    view.busy,
                    BusyKind::InstallCli,
                    view.cli_install_progress,
                    cx,
                ))
                .child(
                    action_btn(
                        SharedString::from(format!("{id}-login")),
                        AssetIcon::ExternalLink,
                    )
                    .outline()
                    .small()
                    .label(t.commit_ai_cli_login)
                    .tooltip(t.tip_commit_ai_cli_login)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.login_commit_ai_cli(kind, cx);
                    })),
                ),
        )
        .when(matches!(kind, CliToolKind::Cursor), |card| {
            let t3_note = if view.t3_available {
                Some(t.commit_ai_t3_detected)
            } else {
                None
            };
            card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .min_w_0()
                    .child(
                        div()
                            .text_xs()
                            .line_height(relative(1.35))
                            .text_color(cx.theme().muted_foreground)
                            .child(t.tip_commit_ai_cursor_api_key),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&view.cursor_api_key_input)),
                            )
                            .child(
                                action_btn("builtin-cursor-save-key", AssetIcon::Key)
                                    .outline()
                                    .small()
                                    .label(t.commit_ai_cursor_api_key_save)
                                    .tooltip(t.tip_commit_ai_cursor_api_key_save)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.save_cursor_api_key(window, cx);
                                    })),
                            )
                            .child(
                                action_btn(
                                    "builtin-cursor-dashboard",
                                    AssetIcon::ExternalLink,
                                )
                                .outline()
                                .small()
                                .label(t.commit_ai_cursor_api_key_dashboard)
                                .tooltip(t.tip_commit_ai_cursor_api_key_dashboard)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_cursor_api_keys_dashboard(cx);
                                })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                action_btn("builtin-cursor-t3-import", AssetIcon::Import)
                                    .outline()
                                    .small()
                                    .label(t.commit_ai_t3_import)
                                    .tooltip(t.tip_commit_ai_t3_import)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.import_t3_agents(window, cx);
                                    })),
                            )
                            .when_some(t3_note, |row, note| {
                                row.child(
                                    div()
                                        .text_xs()
                                        .line_height(relative(1.35))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(note),
                                )
                            }),
                    )
                    .when_some(view.t3_import_status.clone(), |col, status| {
                        col.child(
                            div()
                                .text_xs()
                                .line_height(relative(1.35))
                                .text_color(cx.theme().muted_foreground)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(status),
                        )
                    })
                    .when(
                        !view.commit_ai_models.is_empty()
                            && view.t3_import_status.is_some(),
                        |col| {
                            let current = view
                                .commit_ai
                                .provider_by_id(crate::app::ai_provider::BUILTIN_CURSOR_ID)
                                .map(|p| p.model.clone())
                                .unwrap_or_default();
                            let models = view.commit_ai_models.clone();
                            col.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .children(models.into_iter().take(12).map(|model| {
                                        let selected = current == model;
                                        let model_set = model.clone();
                                        display_btn(SharedString::from(format!(
                                            "builtin-cursor-model:{model}"
                                        )))
                                        .outline()
                                        .small()
                                        .label(model)
                                        .selected(selected)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.commit_ai.ensure_builtin_cli_providers();
                                            if let Some(p) = this.commit_ai.provider_by_id_mut(
                                                crate::app::ai_provider::BUILTIN_CURSOR_ID,
                                            ) {
                                                p.model = model_set.clone();
                                            }
                                            this.persist_prefs(cx);
                                            cx.notify();
                                        }))
                                        .into_any_element()
                                    })),
                            )
                        },
                    ),
            )
        })
}

fn terminal_shell_tip(kind: TerminalShellKind, t: UiText) -> &'static str {
    match kind {
        TerminalShellKind::PowerShell => t.tip_terminal_shell_powershell,
        TerminalShellKind::Cmd => t.tip_terminal_shell_cmd,
        TerminalShellKind::GitBash => t.tip_terminal_shell_git_bash,
        TerminalShellKind::Bash => t.tip_terminal_shell_bash,
        TerminalShellKind::Zsh => t.tip_terminal_shell_zsh,
        TerminalShellKind::Custom => t.tip_terminal_shell_custom,
    }
}

fn terminal_shell_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let kind = view.terminal_shell.kind;
    let options: Vec<(TerminalShellKind, &'static str)> = TerminalShellKind::available_kinds()
        .into_iter()
        .map(|shell_kind| (shell_kind, terminal_shell_tip(shell_kind, t)))
        .collect();

    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().font_semibold().text_left().child(t.terminal_shell))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.terminal_shell_help),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(options.into_iter().map(|(shell_kind, tip)| {
                    display_btn(SharedString::from(format!(
                        "term-shell:{}",
                        shell_kind.label()
                    )))
                    .outline()
                    .small()
                    .label(shell_kind.label().to_string())
                    .tooltip(tip)
                    .selected(kind == shell_kind)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_terminal_shell_kind(shell_kind, window, cx);
                    }))
                    .into_any_element()
                })),
        )
        .when(kind == TerminalShellKind::Custom, |this| {
            this.child(field_label(t.terminal_shell_custom))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&view.terminal_shell_input)),
                    )
                    .child(
                        action_btn("apply-terminal-shell", AssetIcon::Save)
                            .outline()
                            .small()
                            .label(t.save)
                            .tooltip(t.tip_apply_terminal_shell)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.apply_terminal_shell_custom(window, cx);
                            })),
                    ),
            )
        })
}

/// Cap when the user is filtering — enough to browse, not enough to thrash layout.
const FONT_PICKER_MATCH_LIMIT: usize = 80;
/// Idle (empty query): keep the settings column light so cards below stay laid out.
const FONT_PICKER_IDLE_LIMIT: usize = 16;

fn filtered_system_fonts<'a>(fonts: &'a [String], query: &str) -> Vec<&'a str> {
    let q = query.trim().to_lowercase();
    let limit = if q.is_empty() {
        FONT_PICKER_IDLE_LIMIT
    } else {
        FONT_PICKER_MATCH_LIMIT
    };
    fonts
        .iter()
        .map(String::as_str)
        .filter(|name| q.is_empty() || name.to_lowercase().contains(&q))
        .take(limit)
        .collect()
}

/// Searchable installed-font list. `allow_empty_default` adds a theme-default row for UI fonts.
fn system_font_picker_list(
    id_prefix: &'static str,
    fonts: &[String],
    query: &str,
    selected: &str,
    allow_empty_default: bool,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let matches = filtered_system_fonts(fonts, query);
    let q = query.trim().to_lowercase();
    let show_default = allow_empty_default
        && (q.is_empty()
            || t.font_theme_default.to_lowercase().contains(&q)
            || "default".contains(&q)
            || ".systemuifont".contains(&q));
    let selected_empty = selected.trim().is_empty();
    let is_ui = id_prefix == "ui-font";

    // Definite height + overflow_y_scroll. Never use overflow_y_scrollbar
    // (kit Scrollable size_full) here — it expanded and clipped cards below
    // UI font. Keep flex off the scroll node so wheel scroll works.
    div()
        .id(SharedString::from(format!("{id_prefix}-font-picker")))
        .h(px(220.))
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .overflow_y_scroll()
        .border_1()
        .border_color(cx.theme().border)
        .rounded_md()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .when(show_default, |this| {
                    this.child(
                        list_row_btn(
                            SharedString::from(format!("{id_prefix}:theme-default")),
                            t.font_theme_default,
                        )
                        .selected(selected_empty)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if is_ui {
                                this.set_ui_font_family(String::new(), window, cx);
                            }
                        })),
                    )
                })
                .when(matches.is_empty() && !show_default, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .text_left()
                            .py_1()
                            .child(t.font_list_empty),
                    )
                })
                .when(q.is_empty() && fonts.len() > FONT_PICKER_IDLE_LIMIT, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .text_left()
                            .py_1()
                            .child(t.tip_font_search),
                    )
                })
                .children(matches.into_iter().map(|family| {
                    let family_owned = family.to_string();
                    let selected_row = selected == family;
                    let family_for_click = family_owned.clone();
                    // Do not set .font_family per row — loading many faces stalls Settings.
                    display_btn(SharedString::from(format!("{id_prefix}:{family}")))
                        .ghost()
                        .w_full()
                        .selected(selected_row)
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .py_1()
                                .text_left()
                                .text_sm()
                                .line_height(relative(1.35))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(family_owned),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if is_ui {
                                this.set_ui_font_family(family_for_click.clone(), window, cx);
                            } else {
                                this.set_terminal_font_family(family_for_click.clone(), window, cx);
                            }
                        }))
                        .into_any_element()
                })),
        )
}

fn terminal_font_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let size_label = format!("{:.0}px", view.terminal_font_size);
    let standard = (view.terminal_line_height - DEFAULT_TERMINAL_LINE_HEIGHT).abs() < 0.01;
    let comfortable =
        (view.terminal_line_height - COMFORTABLE_TERMINAL_LINE_HEIGHT).abs() < 0.01;
    let query = view.terminal_font_input.read(cx).value().to_string();
    let fonts = view.system_font_names.as_deref().unwrap_or(&[]);

    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().font_semibold().text_left().child(t.terminal_font))
                .child(
                    display_btn("terminal-font-reset")
                        .ghost()
                        .small()
                        .icon(AssetIcon::RotateCcw)
                        .label(t.reset_status_colors)
                        .tooltip(t.tip_reset_terminal_font)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reset_terminal_font(window, cx);
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.terminal_font_help),
        )
        .child(field_label(t.terminal_font_family))
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.tip_font_search),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .line_height(relative(1.35))
                .child(format!("{}: {}", t.font_current, view.terminal_font_family)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&view.terminal_font_input).cleanable(true)),
                )
                .child(
                    action_btn("apply-terminal-font", AssetIcon::Save)
                        .outline()
                        .small()
                        .label(t.save)
                        .tooltip(t.tip_apply_terminal_font)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_terminal_font_from_input(window, cx);
                        })),
                ),
        )
        .child(system_font_picker_list(
            "term-font",
            fonts,
            &query,
            &view.terminal_font_family,
            false,
            t,
            cx,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(field_label(format!("{}: {size_label}", t.terminal_font_size)))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            display_btn("term-font-smaller")
                                .outline()
                                .small()
                                .label("A−")
                                .tooltip(t.tip_terminal_font_smaller)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.bump_terminal_font_size(-1.0, window, cx);
                                })),
                        )
                        .child(
                            display_btn("term-font-larger")
                                .outline()
                                .small()
                                .label("A+")
                                .tooltip(t.tip_terminal_font_larger)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.bump_terminal_font_size(1.0, window, cx);
                                })),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(field_label(t.terminal_line_height))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            display_btn("term-line-standard")
                                .outline()
                                .small()
                                .label(t.terminal_line_standard)
                                .tooltip(t.tip_terminal_line_standard)
                                .selected(standard)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_terminal_line_height(
                                        DEFAULT_TERMINAL_LINE_HEIGHT,
                                        window,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            display_btn("term-line-comfortable")
                                .outline()
                                .small()
                                .label(t.terminal_line_comfortable)
                                .tooltip(t.tip_terminal_line_comfortable)
                                .selected(comfortable)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.set_terminal_line_height(
                                        COMFORTABLE_TERMINAL_LINE_HEIGHT,
                                        window,
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
}

fn status_colors_section(
    view: &AppView,
    t: UiText,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().font_semibold().text_left().child(t.status_colors))
                .child(
                    display_btn("status-colors-reset-all")
                        .ghost()
                        .small()
                        .icon(AssetIcon::RotateCcw)
                        .label(t.reset_status_colors)
                        .tooltip(t.tip_reset_status_colors)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reset_status_colors(window, cx);
                        })),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_left()
                .text_color(cx.theme().muted_foreground)
                .child(t.status_colors_help),
        )
        .children(StatusColors::KEYS.into_iter().map(|key| {
            let label = display_label(key);
            let picker = view
                .status_color_pickers
                .get(key)
                .expect("status picker")
                .clone();
            let status_key = key.to_string();
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .w(px(120.))
                        .child(field_label(label)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w_0()
                        .child(ColorSelect::new(&picker).w_full().flex_1())
                        .child(
                            icon_btn(
                                SharedString::from(format!("status-color-reset:{key}")),
                                AssetIcon::RotateCcw,
                            )
                            .accessibility_label(t.tip_reset_status_color)
                            .tooltip(t.tip_reset_status_color)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.reset_status_color(&status_key, window, cx);
                            })),
                        ),
                )
                .into_any_element()
        }))
}

fn editor_select(
    view: &AppView,
    tip: &'static str,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    let current = view.preferred_editor.preset;
    let entity = cx.entity();

    div().w(px(200.)).child(
        display_btn("editor-select-trigger")
            .outline()
            .small()
            .w_full()
            .label(format!("{}  ▾", current.label()))
            .tooltip(tip)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                EditorPreset::ALL.into_iter().fold(menu, |menu, preset| {
                    let entity = entity.clone();
                    let checked = current == preset;
                    menu.item(
                        menu_item(preset.label(), move |_, _, cx| {
                            entity.update(cx, |this, cx| {
                                this.set_editor_preset(preset, cx);
                            });
                        })
                        .checked(checked),
                    )
                })
            }),
    )
}