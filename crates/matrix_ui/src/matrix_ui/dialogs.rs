use chrono::{Duration, Local};
use desktop_common::text_input::{Mode, Submitted, TextInput};
use desktop_common::undo::UndoAction;
use fern_core::{Id, Kind, Priority};
use fern_i18n::{self as i18n, Strings};
use gpui::{AnyElement, FontWeight, Point};
use task_ui::task_detail::StartFocus;
use task_ui::task_rows;
use ui::prelude::*;
use ui::{Button, ButtonSize, ButtonVariant, ConfirmDialog, Modal, Placement, PopoverAttachment, popover};

use super::compact::{CARD_PRIORITY, CONFIRM_PRIORITY};
use crate::{MatrixView, OpenTask};

pub(super) enum MatrixNotice {
    SavedElsewhere(SharedString),
    AlreadyInQuadrant,
    DropUnsupported,
    Failed,
    Moved(SharedString),
    Undo(UndoAction, String),
}

impl MatrixNotice {
    pub(super) fn message(&self, strings: &Strings) -> (String, Color) {
        match self {
            Self::SavedElsewhere(destination) => {
                (strings.matrix_saved_elsewhere.replace("{destination}", destination), Color::Default)
            }
            Self::AlreadyInQuadrant => (strings.matrix_already_in_quadrant.to_owned(), Color::Muted),
            Self::DropUnsupported => (strings.matrix_drop_unsupported.to_owned(), Color::Warning),
            Self::Failed => (strings.task_save_failed.to_owned(), Color::Error),
            Self::Moved(destination) => (strings.matrix_moved.replace("{destination}", destination), Color::Default),
            Self::Undo(_, label) => (label.clone(), Color::Default),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct TaskMenu {
    pub(super) id: Id,
    /// The quadrant whose row was pressed: a task can be in several.
    pub(super) quadrant: usize,
    pub(super) position: Point<Pixels>,
}

/// Room for two quadrants beside each other.
pub(super) const ADAPTED_MENU_WIDTH: Pixels = px(320.);
const NOTICE_TIME: std::time::Duration = std::time::Duration::from_secs(5);

impl MatrixView {
    pub(super) fn show_notice(&mut self, notice: MatrixNotice, cx: &mut Context<Self>) {
        self.set_notice(Some(notice), cx);
    }

    /// One that floats over the tasks goes away by itself.
    pub(super) fn set_notice(&mut self, notice: Option<MatrixNotice>, cx: &mut Context<Self>) {
        self.notice_timer = (notice.is_some() && self.is_adapted(cx)).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(NOTICE_TIME).await;
                this.update(cx, |this, cx| {
                    this.notice = None;
                    cx.notify();
                })
                .ok();
            })
        });
        self.notice = notice;
        cx.notify();
    }

    pub(super) fn offer_undo(&mut self, action: UndoAction, label: String, cx: &mut Context<Self>) {
        if self.is_adapted(cx) {
            self.show_notice(MatrixNotice::Undo(action, label), cx);
        }
    }

    pub(super) fn profile_setting_key(&self, base: &str) -> String {
        let first_id = self.profiles.first().map(|p| p.id);
        match self.active_profile_id {
            Some(id) if Some(id) != first_id => format!("{base}_{id}"),
            _ => base.to_owned(),
        }
    }

    pub(super) fn switch_profile(&mut self, id: Id, cx: &mut Context<Self>) {
        self.profile_menu = false;
        self.editing = None;
        self.emoji_picker_open = false;
        if let Err(err) = self.store.set_active_matrix_profile(id) {
            desktop_common::logging::log_error("matrix_ui", format!("failed to switch matrix profile: {err:#}"));
            return;
        }
        self.reload(cx);
    }

    pub(super) fn open_profile_editor(
        &mut self,
        editing: Option<Id>,
        initial: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.profile_menu = false;
        let placeholder = i18n::t(cx).matrix_profile_name;
        let initial = initial.to_owned();
        let input = cx.new(|cx| {
            let mut input = TextInput::new(Mode::SingleLine, placeholder, cx).without_cancel();
            if !initial.is_empty() {
                input.set_text(initial, cx);
            }
            input
        });
        cx.subscribe(&input, |this, _, _: &Submitted, cx| {
            this.save_profile_editor(cx);
        })
        .detach();
        Self::focus_field(&input, window, cx);
        self.profile_editor = Some((editing, input));
        cx.notify();
    }

    pub(super) fn save_profile_editor(&mut self, cx: &mut Context<Self>) {
        let Some((editing, input)) = self.profile_editor.take() else { return };
        let name = input.read(cx).text().trim().to_owned();
        if name.is_empty() {
            cx.notify();
            return;
        }
        match editing {
            Some(id) => {
                if let Err(err) = self.store.rename_matrix_profile(id, &name) {
                    desktop_common::logging::log_error("matrix_ui", format!("failed to rename matrix profile: {err:#}"));
                } else {
                    desktop_common::data_version::data_changed_scoped(
                        cx.entity_id(),
                        desktop_common::data_version::DataScope::PREFS,
                        cx,
                    );
                }
            }
            None => match self.store.create_matrix_profile(&name, None) {
                Ok(profile) => {
                    self.editing = None;
                    self.emoji_picker_open = false;
                    let _ = self.store.set_active_matrix_profile(profile.id);
                    desktop_common::data_version::data_changed_scoped(
                        cx.entity_id(),
                        desktop_common::data_version::DataScope::PREFS,
                        cx,
                    );
                }
                Err(err) => desktop_common::logging::log_error("matrix_ui", format!("failed to create matrix profile: {err:#}")),
            },
        }
        self.reload(cx);
    }

    pub(super) fn delete_profile(&mut self, id: Id, cx: &mut Context<Self>) {
        self.profile_menu = false;
        self.editing = None;
        self.emoji_picker_open = false;
        match self.store.delete_matrix_profile(id) {
            Ok(true) => {
                desktop_common::data_version::data_changed_scoped(
                        cx.entity_id(),
                        desktop_common::data_version::DataScope::PREFS,
                        cx,
                    );
            }
            Ok(false) => {}
            Err(err) => desktop_common::logging::log_error("matrix_ui", format!("failed to delete matrix profile: {err:#}")),
        }
        self.reload(cx);
    }

    pub(super) fn render_task_context_menu(
        &self,
        TaskMenu { id, quadrant, position }: TaskMenu,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(task) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return div().into_any_element();
        };
        let strings = i18n::t(cx);
        let today = Local::now().date_naive();
        let title_pomo = task.title.clone();
        let title_sw = task.title.clone();
        let is_note = task.kind == Kind::Note;
        let read_only = self.is_task_read_only(id);

        let adapted = self.is_adapted(cx);
        let tiles = (adapted && !read_only).then(|| {
            let chosen = self.matching_quadrants(&task);
            let tiles = self.render_quadrant_tiles(
                "matrix-move-to",
                chosen,
                move |this, quadrant, _, cx| {
                    this.task_menu = None;
                    if !chosen[quadrant] {
                        this.drop_on(id, quadrant, cx);
                    }
                    cx.notify();
                },
                cx,
            );
            Self::captioned(strings.move_to, tiles)
        });
        let (above, below) = if adapted { self.neighbours(id, quadrant) } else { (None, None) };
        let shift = |key: &'static str, icon, label, other: Option<Id>, cx: &mut Context<Self>| {
            other.map(|other| {
                ListItem::new(key)
                    .height(px(30.))
                    .start_slot(Icon::new(icon).color(Color::Muted))
                    .child(Label::new(label))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.task_menu = None;
                        this.swap_tasks(id, other, quadrant, cx);
                    }))
            })
        };
        let move_up = shift("mctx-up", IconName::ArrowUp, strings.move_up, above, cx);
        let move_down = shift("mctx-down", IconName::ArrowDown, strings.move_down, below, cx);

        PopoverAttachment::at(
            position,
                popover(cx)
                    .map(|el| if adapted { el.w(ADAPTED_MENU_WIDTH) } else { el.min_w(px(190.)) })
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.task_menu = None;
                        cx.notify();
                    }))
                    .children(tiles)
                    .child(
                        ListItem::new("mctx-open")
                            .height(px(32.))
                            .start_slot(Icon::new(IconName::FernTasks).color(Color::Muted))
                            .child(Label::new(strings.matrix_open_in_tasks))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.task_menu = None;
                                this.close_detail_card(cx);
                                cx.emit(OpenTask(id));
                                cx.notify();
                            })),
                    )
                    .when(!read_only && !is_note, |el| {
                        let theme = cx.theme().clone();
                        el.child(
                            h_flex().px_2().py_1().gap_1().children(
                                [
                                    (Priority::High, strings.priority_high),
                                    (Priority::Medium, strings.priority_medium),
                                    (Priority::Low, strings.priority_low),
                                    (Priority::None, strings.priority_none),
                                ]
                                .map(|(p, tip)| {
                                    let active = task.priority == p;
                                    let flag_color = task_rows::priority_color(p, &theme)
                                        .map(Color::Custom)
                                        .unwrap_or(Color::Muted);
                                    div()
                                        .id(SharedString::from(format!("mctx-p-{}", p.to_i64())))
                                        .size(touch_size(px(26.), cx))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .when(active, |el| el.bg(theme.colors().element_selected))
                                        .hover(|s| s.bg(theme.colors().element_hover))
                                        .role(gpui::Role::Button)
                                        .aria_label(tip)
                                        .tooltip(Tooltip::text(tip))
                                        .child(
                                            Icon::new(task_rows::priority_icon(p))
                                            .size(IconSize::Small)
                                            .color(flag_color),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.task_menu = None;
                                            let _ = this.store.set_priority(id, p);
                                            desktop_common::data_version::data_changed_scoped(
                                                cx.entity_id(),
                                                desktop_common::data_version::DataScope::TASKS,
                                                cx,
                                            );
                                            this.reload(cx);
                                        }))
                                }),
                            ),
                        )
                    })
                    .children(move_up)
                    .children(move_down)
                    .when(!read_only, |el| {
                        el.child(
                            ListItem::new("mctx-today")
                                .height(px(30.))
                                .start_slot(Icon::new(IconName::CalendarDays).color(Color::Muted))
                                .child(Label::new(strings.today))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.task_menu = None;
                                    let _ = this.store.move_dates(id, today);
                                    desktop_common::data_version::data_changed_scoped(
                                        cx.entity_id(),
                                        desktop_common::data_version::DataScope::TASKS,
                                        cx,
                                    );
                                    this.reload(cx);
                                })),
                        )
                        .child(
                            ListItem::new("mctx-tomorrow")
                                .height(px(30.))
                                .start_slot(Icon::new(IconName::Sunrise).color(Color::Muted))
                                .child(Label::new(strings.tomorrow))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.task_menu = None;
                                    let _ = this.store.move_dates(id, today + Duration::days(1));
                                    desktop_common::data_version::data_changed_scoped(
                                        cx.entity_id(),
                                        desktop_common::data_version::DataScope::TASKS,
                                        cx,
                                    );
                                    this.reload(cx);
                                })),
                        )
                        .child(
                            ListItem::new("mctx-clear-date")
                                .height(px(30.))
                                .start_slot(Icon::new(IconName::CalendarX).color(Color::Muted))
                                .child(Label::new(strings.clear))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.task_menu = None;
                                    let _ = this.store.set_due(id, None, None);
                                    desktop_common::data_version::data_changed_scoped(
                                        cx.entity_id(),
                                        desktop_common::data_version::DataScope::TASKS,
                                        cx,
                                    );
                                    this.reload(cx);
                                })),
                        )
                        .child(
                            ListItem::new("mctx-pomo")
                                .height(px(30.))
                                .start_slot(Icon::new(IconName::Timer).color(Color::Muted))
                                .child(Label::new(strings.start_pomo))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.task_menu = None;
                                    cx.emit(StartFocus(id, title_pomo.clone(), false));
                                    cx.notify();
                                })),
                        )
                        .child(
                            ListItem::new("mctx-sw")
                                .height(px(30.))
                                .start_slot(Icon::new(IconName::Clock).color(Color::Muted))
                                .child(Label::new(strings.start_stopwatch))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.task_menu = None;
                                    cx.emit(StartFocus(id, title_sw.clone(), true));
                                    cx.notify();
                                })),
                        )
                        .child(div().my_1().child(Divider::horizontal()))
                        .child(
                            ListItem::new("mctx-delete")
                                .height(px(30.))
                                .start_slot(Icon::new(IconName::Trash).color(Color::Error))
                                .child(Label::new(strings.delete).color(Color::Error))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.task_menu = None;
                                    this.delete_task(id, cx);
                                })),
                        )
                    }),
        )
        .into_any_element()
    }

    pub(super) fn render_profile_switcher(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let active_name = self
            .active_profile_id
            .and_then(|id| self.profiles.iter().find(|p| p.id == id))
            .or_else(|| self.profiles.first())
            .map(|p| if p.name == "Default" { strings.matrix_default_profile.to_owned() } else { p.name.clone() })
            .unwrap_or_else(|| strings.matrix_default_profile.to_owned());
        let can_delete = self.profiles.len() > 1;
        let menu = self.profile_menu.then(|| {
            PopoverAttachment::new(
                Placement::BelowLeft,
                popover(cx)
                    .min_w(px(220.))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.profile_menu = false;
                        cx.notify();
                    }))
                    .children(self.profiles.iter().map(|profile| {
                        let id = profile.id;
                        let active = self.active_profile_id == Some(id);
                        let display_name = if profile.name == "Default" {
                            strings.matrix_default_profile.to_owned()
                        } else {
                            profile.name.clone()
                        };
                        let raw_name = profile.name.clone();
                        ListItem::new(SharedString::from(format!("matrix-profile-{id}")))
                            .height(px(34.))
                            .start_slot(Icon::new(IconName::LayoutGrid).size(IconSize::XSmall).color(if active { Color::Accent } else { Color::Muted }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Label::new(display_name.clone()).color(if active { Color::Accent } else { Color::Default }).truncate()),
                            )
                            .end_slot(
                                h_flex()
                                    .gap_1()
                                    .when(active, |el| el.child(Icon::new(IconName::Check).size(IconSize::XSmall).color(Color::Accent)))
                                    .child(
                                        IconButton::new(SharedString::from(format!("matrix-profile-rename-{id}")), IconName::Pencil)
                                            .size(px(20.))
                                            .icon_size(IconSize::XSmall)
                                            .icon_color(Color::Muted)
                                            .tooltip(Tooltip::text(strings.edit))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.open_profile_editor(Some(id), &raw_name, window, cx);
                                            })),
                                    )
                                    .when(can_delete, |el| {
                                        let del_name = display_name.clone();
                                        el.child(
                                            IconButton::new(SharedString::from(format!("matrix-profile-delete-{id}")), IconName::Trash)
                                                .size(px(20.))
                                                .icon_size(IconSize::XSmall)
                                                .icon_color(Color::Muted)
                                                .hover_icon_color(theme.status().error)
                                                .tooltip(Tooltip::text(strings.delete))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.profile_menu = false;
                                                    this.confirm_delete_profile = Some((id, del_name.clone()));
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| this.switch_profile(id, cx)))
                    }))
                    .child(div().my_1().child(Divider::horizontal()))
                    .child(
                        ListItem::new("matrix-profile-new")
                            .height(px(34.))
                            .start_slot(Icon::new(IconName::Plus).color(Color::Accent))
                            .child(Label::new(strings.matrix_new_profile).color(Color::Accent))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_profile_editor(None, "", window, cx);
                            })),
                    ),
            )
        });
        div()
            .relative()
            .min_w_0()
            .child(
                h_flex()
                    .id("matrix-profile-switcher")
                    .test_id(|| "matrix-profile-switcher".to_owned())
                    .h(touch_size(px(28.), cx))
                    .min_w_0()
                    .max_w_full()
                    .px_2p5()
                    .gap_1()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.colors().border)
                    .bg(theme.colors().surface_background)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.colors().ghost_element_hover))
                    .child(Icon::new(IconName::LayoutGrid).size(IconSize::XSmall).color(Color::Muted))
                    .child(div().min_w_0().child(Label::new(active_name).size(LabelSize::Small).truncate()))
                    .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall).color(Color::Muted))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.profile_menu = !this.profile_menu;
                        cx.notify();
                    })),
            )
            .children(menu)
            .into_any_element()
    }

    pub(super) fn render_header_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        div()
            .flex_none()
            .test_id(|| "matrix-header-menu-trigger".to_owned())
            .relative()
            .child(
                IconButton::new("matrix-more", IconName::Ellipsis)
                    .tooltip(Tooltip::text(strings.more))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.header_menu = !this.header_menu;
                        window.focus(&this.focus, cx);
                        cx.notify();
                    })),
            )
            .when(self.header_menu, |el| {
                el.child(PopoverAttachment::new(
                    Placement::BelowRight,
                    popover(cx)
                        .min_w(px(230.))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.header_menu = false;
                            cx.notify();
                        }))
                        .child(
                            ListItem::new("matrix-show-completed")
                                .height(px(34.))
                                .start_slot(Icon::new(IconName::SquareCheck).color(Color::Icon))
                                .child(Label::new(if self.show_completed {
                                    strings.hide_completed
                                } else {
                                    strings.show_completed
                                }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.header_menu = false;
                                    let value = if this.show_completed { "0" } else { "1" };
                                    if let Err(err) = this.store.set_setting("matrix_show_completed", value) {
                                        desktop_common::logging::log_error("matrix_ui", format!("failed to save the setting: {err:#}"));
                                    }
                                    this.reload(cx);
                                })),
                        )
                        .child(
                            ListItem::new("matrix-show-subtasks")
                                .height(px(34.))
                                .start_slot(Icon::new(IconName::ListTree).color(Color::Icon))
                                .child(Label::new(if self.show_subtasks {
                                    strings.matrix_hide_subtasks
                                } else {
                                    strings.matrix_show_subtasks
                                }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.header_menu = false;
                                    let value = if this.show_subtasks { "0" } else { "1" };
                                    if let Err(err) = this.store.set_setting("matrix_show_subtasks", value) {
                                        desktop_common::logging::log_error("matrix_ui", format!("failed to save the setting: {err:#}"));
                                    }
                                    this.reload(cx);
                                })),
                        )
                        .child(
                            ListItem::new("matrix-apply-template")
                                .height(px(34.))
                                .start_slot(Icon::new(IconName::LayoutTemplate).color(Color::Icon))
                                .child(Label::new(strings.matrix_apply_date_template))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.header_menu = false;
                                    let res = match this.active_profile_id {
                                        Some(pid) => this.store.apply_matrix_profile_date_template(pid).map(|_| ()),
                                        None => this.store.apply_matrix_date_template().map(|_| ()),
                                    };
                                    if let Err(err) = res {
                                        desktop_common::logging::log_error("matrix_ui", format!("failed to apply date template: {err:#}"));
                                    } else {
                                        desktop_common::data_version::data_changed_scoped(
                        cx.entity_id(),
                        desktop_common::data_version::DataScope::PREFS,
                        cx,
                    );
                                    }
                                    this.reload(cx);
                                })),
                        ),
                ))
            })
            .into_any_element()
    }

    pub(super) fn render_notice_banner(&self, notice: &MatrixNotice, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme();
        let (message, color) = notice.message(strings);
        h_flex()
            .flex_none()
            .mx(px(22.))
            .px_2()
            .py_1()
            .gap_2()
            .rounded(px(6.))
            .bg(theme.colors().surface_background)
            .child(div().flex_1().min_w_0().child(Label::new(message).color(color)))
            .when(matches!(notice, MatrixNotice::Undo(..)), |banner| {
                banner.child(
                    Button::new("matrix-undo", strings.undo)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|this, _, _, cx| this.apply_undo(cx))),
                )
            })
            .child(
                IconButton::new("matrix-dismiss-add-notice", IconName::X)
                    .tooltip(Tooltip::text(strings.close))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.notice = None;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_floating_detail(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_compact() {
            return None;
        }
        let max_detail_h = window.viewport_size().height * 0.85;
        self.detail_task.and(self.detail.clone()).map(|detail| {
            let card = Modal::new("matrix-detail-backdrop")
                .width(px(460.))
                .height(px(560.))
                .max_height(max_detail_h)
                .padding(px(0.))
                .gap(px(0.))
                .overflow_hidden()
                .on_dismiss(cx.listener(|this, _, _, cx| {
                    if this.detail.as_ref().is_none_or(|d| !d.read(cx).has_popup()) {
                        this.close_detail_card(cx);
                    }
                }))
                .child(detail)
                .into_any_element();
            self.over_window(card, CARD_PRIORITY, window, cx)
        })
    }

    pub(super) fn render_confirm_delete_profile(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let strings = i18n::t(cx);
        self.confirm_delete_profile.clone().map(|(id, name)| {
            let dialog = ConfirmDialog::new(
                "matrix-delete-profile-modal",
                format!("{} \"{name}\"?", strings.delete),
                strings.cancel,
                strings.delete,
            )
                .width(px(340.))
                .destructive(true)
                .on_cancel(cx.listener(|this, _, window, cx| {
                    this.confirm_delete_profile = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }))
                .on_confirm(cx.listener(move |this, _, window, cx| {
                    this.confirm_delete_profile = None;
                    this.delete_profile(id, cx);
                    window.focus(&this.focus, cx);
                }))
                .into_any_element();
            self.over_window(dialog, CONFIRM_PRIORITY, window, cx)
        })
    }

    pub(super) fn render_profile_editor_modal(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        self.profile_editor.as_ref().map(|(editing, input)| {
            let heading = if editing.is_some() {
                strings.matrix_rename_profile
            } else {
                strings.matrix_new_profile
            };
            let can_save = !input.read(cx).text().trim().is_empty();
            let dialog = Modal::new("matrix-profile-editor-backdrop")
                .width(px(320.))
                .padding(px(16.))
                .on_dismiss(cx.listener(|this, _, window, cx| {
                    this.profile_editor = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }))
                .child(Label::new(heading).weight(FontWeight::SEMIBOLD))
                .child(Label::new(strings.matrix_profile_name).size(LabelSize::XSmall).color(Color::Muted))
                .child(
                    div()
                        .h(touch_size(px(32.), cx))
                        .px_2p5()
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(theme.colors().border)
                        .bg(theme.colors().background)
                        .child(input.clone()),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("matrix-profile-cancel", strings.cancel)
                                .variant(ButtonVariant::Secondary)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.profile_editor = None;
                                    window.focus(&this.focus, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("matrix-profile-save", strings.save)
                                .variant(ButtonVariant::Primary)
                                .disabled(!can_save)
                                .on_click(cx.listener(|this, _, _, cx| this.save_profile_editor(cx))),
                        ),
                )
                .into_any_element();
            self.over_window(dialog, CARD_PRIORITY, window, cx)
        })
    }
}
