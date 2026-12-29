use desktop_common::plugin_bus::PluginBus;
use desktop_common::sync::{LiveCloudSnapshot, RealtimeStatus, SyncStatus};
use fern_core::RailItemId;
use fern_i18n as i18n;
use settings_ui::Page;
use ui::popover;
use ui::prelude::*;

use super::sidebar::{self, Section};
use super::{AppShell, ShellEvent};

pub(super) fn reorder_visible_rail_items(
    original: &[RailItemId],
    visible: &[RailItemId],
    from: usize,
    to: usize,
) -> Vec<RailItemId> {
    if from >= visible.len() || to >= visible.len() || from == to {
        return original.to_vec();
    }
    let mut base = original.to_vec();
    for item in visible {
        if !base.contains(item) {
            base.push(item.clone());
        }
    }
    let mut reordered_visible = visible.to_vec();
    let moved = reordered_visible.remove(from);
    reordered_visible.insert(to, moved);
    let mut next_visible = reordered_visible.into_iter();
    base.into_iter()
        .map(|item| {
            if visible.contains(&item) {
                next_visible.next().unwrap_or(item)
            } else {
                item
            }
        })
        .collect()
}

impl AppShell {
    pub(super) fn start_rail_drag(&mut self, section: Section, cx: &mut Context<Self>) {
        self.rail_drag_origin = Some(self.rail_items.clone());
        self.dragging_rail = Some(section);
        self.nav_hovered = None;
        cx.notify();
    }

    pub(super) fn cancel_rail_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dragging_rail.take().is_some() {
            cx.stop_active_drag(window);
            if let Some(origin) = self.rail_drag_origin.take() {
                self.rail_items = origin;
            }
            self.nav_hovered = None;
            cx.notify();
            return true;
        }
        false
    }

    pub(super) fn finish_rail_drag_up(
        &mut self,
        event: &gpui::MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != gpui::MouseButton::Left || self.dragging_rail.take().is_none() {
            return;
        }
        cx.stop_active_drag(window);
        let origin = self.rail_drag_origin.take();
        if origin.as_ref() != Some(&self.rail_items) {
            let items = self.rail_items.clone();
            if let Ok(prefs) = self.store.update_preferences(|p| p.set_rail_items(items)) {
                self.rail_items = prefs.rail_items;
            }
        }
        self.nav_hovered = None;
        cx.notify();
    }

    pub(super) fn move_rail_drag(
        &mut self,
        event: &gpui::DragMoveEvent<sidebar::DraggedRailItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dragged = event.drag(cx).item.clone();
        if self.dragging_rail.is_none() {
            self.rail_drag_origin = Some(self.rail_items.clone());
        }
        let Some(dragged_section) = Section::try_from_rail_item(&dragged) else {
            self.cancel_rail_drag(window, cx);
            return;
        };
        self.dragging_rail = Some(dragged_section);
        let plugin_views = cx
            .try_global::<PluginBus>()
            .map(|bus| bus.sidebar_views.clone())
            .unwrap_or_default();
        let visible = sidebar::visible_rail_items(&self.rail_items, self.features, &plugin_views);
        let Some(slot) = sidebar::rail_slot_at(&self.rail_scroll, visible.len(), event.event.position.y) else {
            self.cancel_rail_drag(window, cx);
            return;
        };
        let Some(current) = visible.iter().position(|item| item == &dragged) else {
            self.cancel_rail_drag(window, cx);
            return;
        };
        if current != slot {
            self.rail_items = reorder_visible_rail_items(&self.rail_items, &visible, current, slot);
            self.nav_hovered = None;
            cx.notify();
        }
    }

    pub fn set_account_menu(&mut self, open: bool, cx: &mut Context<Self>) {
        self.account_menu_open = open;
        cx.notify();
    }

    pub(super) fn render_account_menu(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let colors = theme.colors();
        let status = theme.status();
        let window_commands = self.platform.window_commands(window, cx);
        let cloud = cx
            .try_global::<LiveCloudSnapshot>()
            .map(|g| g.0.clone())
            .filter(|s| s.signed_in);
        popover(cx)
            .id("account-menu-popover")
            .min_w(px(224.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.set_account_menu(false, cx)))
            .when_some(cloud, |menu, snap| {
                let title = if snap.display_name.trim().is_empty() {
                    snap.email.clone()
                } else {
                    snap.display_name.clone()
                };
                let rt_color = match snap.realtime {
                    RealtimeStatus::Live => status.success,
                    RealtimeStatus::Connecting => status.warning,
                    RealtimeStatus::Disconnected => colors.text_muted,
                    RealtimeStatus::SessionExpired => status.error,
                };
                menu.child(
                    v_flex()
                        .px_3()
                        .py_2()
                        .gap_1()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .size(px(8.))
                                        .rounded_full()
                                        .flex_none()
                                        .bg(rt_color),
                                )
                                .child(
                                    Label::new(title)
                                        .size(LabelSize::Small)
                                        .weight(gpui::FontWeight::SEMIBOLD)
                                        .truncate(),
                                ),
                        )
                        .child(
                            Label::new(snap.email)
                                .size(LabelSize::XSmall)
                                .color(Color::Muted)
                                .truncate(),
                        )
                        .child(Chip::new(strings.cloud_e2ee_badge, status.success)),
                )
                .child(
                    ListItem::new("account-cloud-sync-now")
                        .start_slot(Icon::new(IconName::RefreshCw).color(Color::Icon))
                        .child(Label::new(if cloud_needs_sign_in(cx) {
                            strings.cloud_sign_in_again
                        } else {
                            strings.cloud_sync_now
                        }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.account_menu_open = false;
                            this.request_sync(cx);
                        })),
                )
                .child(
                    ListItem::new("account-cloud-manage")
                        .start_slot(Icon::new(IconName::User).color(Color::Accent))
                        .child(Label::new(strings.cloud_manage_account))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_settings(Some(Page::Cloud), cx);
                        })),
                )
                .child(div().my_1().child(Divider::horizontal()))
            })
            .child(div().test_id(|| "account-settings".to_owned()).child(
                ListItem::new("account-settings")
                    .start_slot(Icon::new(IconName::Settings).color(Color::Icon))
                    .child(Label::new(strings.settings))
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(None, cx))),
            ))
            .child(
                ListItem::new("account-statistics")
                    .start_slot(Icon::new(IconName::ChartNoAxesColumn).color(Color::Icon))
                    .child(Label::new(strings.statistics))
                    .on_click(cx.listener(|this, _, window, cx| this.open_statistics(window, cx))),
            )
            .when(self.platform.has_shortcut_settings(), |menu| menu.child(
                ListItem::new("account-shortcuts")
                    .start_slot(Icon::new(IconName::Keyboard).color(Color::Icon))
                    .child(Label::new(strings.shortcuts))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_settings(Some(Page::Shortcuts), cx);
                    })),
            ))
            .when(!window_commands.is_empty(), |menu| menu.child(div().my_1().child(Divider::horizontal())))
            .children(window_commands.into_iter().map(|command| {
                let run = command.run;
                let color = |unchecked| if command.checked { Color::Accent } else { unchecked };
                ListItem::new(command.id)
                    .start_slot(Icon::new(command.icon).color(color(Color::Icon)))
                    .child(Label::new(command.label).color(color(Color::Default)))
                    .when(command.checked, |item| {
                        item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_account_menu(false, cx);
                        run(window, cx);
                    }))
            }))
            .into_any_element()
    }

    pub(super) fn render_update_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notes = self.update_notice.as_ref()?;
        let strings = i18n::t(cx);
        let message = strings.update_installed.replace("{version}", &notes.version);
        Some(
            popover(cx)
                .id("update-notice")
                .debug_selector(|| "update-notice".to_owned())
                .w(px(296.))
                .p_2()
                .gap_1()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    h_flex().items_start().gap_2()
                        .child(div().flex_none().pl_1().pt(px(5.)).child(
                            Icon::new(IconName::CircleCheck).size(IconSize::Small).color(Color::Accent),
                        ))
                        .child(div().flex_1().min_w_0().pt_1().line_height(px(20.)).child(
                            Label::new(message).weight(gpui::FontWeight::MEDIUM),
                        ))
                        .child(
                            div()
                                .debug_selector(|| "dismiss-update-notice".to_owned())
                                .child(
                                    IconButton::new("dismiss-update-notice", IconName::X)
                                        .icon_size(IconSize::Small)
                                        .icon_color(Color::Muted)
                                        .tooltip(Tooltip::text(strings.close))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.update_notice = None;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(
                    h_flex().pl(px(26.)).pb_1().child(
                        div()
                            .debug_selector(|| "updated-whats-new".to_owned())
                            .child(
                                Button::new("updated-whats-new", strings.whats_new)
                                    .variant(ButtonVariant::Secondary)
                                    .size(ButtonSize::Sm)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(notes) = this.update_notice.take() {
                                            cx.emit(ShellEvent::OpenSettings { page: None, notes: Some(notes) });
                                            cx.notify();
                                        }
                                    })),
                            ),
                    ),
                )
                .into_any_element(),
        )
    }
}

/// Whether Fern Cloud needs the user to sign in again before anything syncs.
pub fn cloud_needs_sign_in(cx: &App) -> bool {
    cx.try_global::<LiveCloudSnapshot>()
        .is_some_and(|g| g.0.signed_in && g.0.realtime == RealtimeStatus::SessionExpired)
}

pub(super) fn sync_state(status: &SyncStatus, strings: &'static i18n::Strings, cx: &App) -> String {
    match status {
        SyncStatus::Off => strings.sync_never.to_owned(),
        SyncStatus::Running => strings.sync_running.to_owned(),
        SyncStatus::Done(at) => strings
            .sync_done
            .replace("{time}", &desktop_common::calendar::format_time(at.time(), strings, cx)),
        SyncStatus::Failed(error) => {
            strings.sync_failed.replace("{error}", error)
        }
    }
}

/// The sync button's tooltip: "Sync" (or "Fern Cloud (E2EE)") and how the last sync went.
pub(super) fn sync_tooltip(status: &SyncStatus, strings: &'static i18n::Strings, cx: &App) -> String {
    let status = sync_state(status, strings, cx);
    if let Some(cloud) = cx
        .try_global::<LiveCloudSnapshot>()
        .map(|g| &g.0)
        .filter(|s| s.signed_in)
    {
        let rt = match cloud.realtime {
            RealtimeStatus::Live => strings.cloud_live_badge,
            RealtimeStatus::Connecting => strings.cloud_connecting_badge,
            RealtimeStatus::Disconnected => strings.cloud_offline_badge,
            RealtimeStatus::SessionExpired => strings.cloud_sign_in_again,
        };
        format!("{} ({}) · {rt}\n{status}", strings.cloud_title, strings.cloud_e2ee_badge)
    } else {
        format!("{}\n{status}", strings.sync)
    }
}
