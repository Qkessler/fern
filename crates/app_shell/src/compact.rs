//! How the shell looks in a compact window: tabs along the bottom, and More for everything the
//! sidebar offers beyond them.

use desktop_common::plugin_bus::PluginBus;
use desktop_common::sync::SyncStatus;
use fern_i18n as i18n;
use ui::prelude::*;
use ui::tokens::{row_height, spacing};
use ui::{BottomSheet, BottomTab, BottomTabBar, adaptive};

use super::{AppShell, Section, chrome, sidebar};

const TAB_COUNT: usize = 4;
const PREFERRED_TABS: [Section; TAB_COUNT] =
    [Section::Tasks, Section::Calendar, Section::Habits, Section::Pomodoro];

/// The sections with a tab: the preferred ones that are shown, topped up with the next others, all
/// in the sidebar's order.
fn tab_sections(shown: &[Section]) -> Vec<Section> {
    let preferred = |section: &&Section| PREFERRED_TABS.contains(section);
    let missing = TAB_COUNT - shown.iter().filter(preferred).count();
    let substitutes: Vec<_> =
        shown.iter().filter(|section| !preferred(section) && **section != Section::Search).take(missing).collect();
    shown.iter().filter(|section| preferred(section) || substitutes.contains(section)).cloned().collect()
}

impl AppShell {
    fn shown_sections(&self, cx: &App) -> Vec<Section> {
        let plugin_views = cx.try_global::<PluginBus>().map(|bus| bus.sidebar_views.clone()).unwrap_or_default();
        sidebar::visible_rail_items(&self.rail_items, self.features, &plugin_views)
            .iter()
            .filter_map(Section::try_from_rail_item)
            .collect()
    }

    pub(super) fn has_tab(&self, section: &Section, cx: &App) -> bool {
        tab_sections(&self.shown_sections(cx)).contains(section)
    }

    /// Typing needs the room, and the keyboard would push the tabs up over the text.
    pub(super) fn shows_tabs(&self, window: &Window) -> bool {
        let keyboard_open = adaptive::covered_bottom(window) > window.insets().safe_area.bottom;
        ui::WidthClass::of(window) == ui::WidthClass::Compact && !self.statistics_open && !keyboard_open
    }

    pub(super) fn render_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let tabs = tab_sections(&self.shown_sections(cx));
        let in_more = self.more_open || !tabs.contains(&self.section);
        let sections = tabs.into_iter().map(|section| {
            let selected = !in_more && section == self.section;
            // A running timer shows where it can be found.
            let clock = self.focus_clock.as_ref().filter(|_| section == Section::Pomodoro);
            let label = clock.map_or(section.title(strings), |(clock, _)| clock.clone().into());
            BottomTab::new(section.id(), section.icon(), label)
                .toggle_state(selected)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let shown = this.builtin_section(&section).filter(|_| selected);
                    match shown {
                        Some(shown) => shown.go_home(window, cx),
                        None => {
                            this.select(section.clone(), window, cx);
                        }
                    }
                }))
        });
        BottomTabBar::new()
            .tabs(sections.collect::<Vec<_>>())
            .tab(
                BottomTab::new("more", IconName::Ellipsis, strings.more)
                    .toggle_state(in_more)
                    .on_click(cx.listener(|this, _, window, cx| this.open_more(window, cx))),
            )
            .into_any_element()
    }

    pub(super) fn open_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prepare_to_leave_calendar(window, cx) {
            self.more_open = true;
            window.focus(&self.more_focus, cx);
            cx.notify();
        }
    }

    pub(super) fn render_more(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let shown = self.shown_sections(cx);
        let tabs = tab_sections(&shown);
        let sync_failed = matches!(self.sync, Some(SyncStatus::Failed(_)));
        let row = |id: SharedString, icon: IconName, color: Color, label: SharedString| {
            ListItem::new(id)
                .height(touch_size(row_height::TASK, cx))
                .start_slot(Icon::new(icon).color(color))
                .child(Label::new(label).truncate())
        };
        let named = |id: &'static str, item: ListItem| div().w_full().test_id(move || id.to_owned()).child(item);
        let sections = shown.into_iter().filter(|section| !tabs.contains(section) && *section != Section::Search);
        let sections = sections.map(|section| {
            let id = SharedString::from(format!("more-{}", section.id()));
            let test_id = id.clone();
            let item = row(id, section.icon(), Color::Icon, section.title(strings))
                .toggle_state(section == self.section)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select(section.clone(), window, cx);
                }));
            div().w_full().test_id(move || test_id.to_string()).child(item)
        });
        let sections: Vec<_> = sections.collect();
        let has_sections = !sections.is_empty();
        let unread = self.notices.unread;
        let sync = self.sync.as_ref().map(|status| {
            let color = if sync_failed { Color::Error } else { Color::Icon };
            let label = chrome::sync_state(status, strings, cx);
            named(
                "more-sync",
                row("more-sync".into(), IconName::RefreshCw, color, label.into())
                    .on_click(cx.listener(|this, _, _, cx| this.request_sync(cx))),
            )
        });
        v_flex()
            .id("more-page")
            .track_focus(&self.more_focus)
            .test_id(|| "more-page".to_owned())
            .size_full()
            .overflow_y_scroll()
            .pt(adaptive::covered_top(window))
            .px(spacing::SM)
            .pb(spacing::LG)
            .child(
                div()
                    .px(spacing::SM)
                    .py(spacing::MD)
                    .text_size(px(22.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(strings.more),
            )
            .children(sections)
            .when(has_sections, |page| page.child(div().py(spacing::SM).child(Divider::horizontal())))
            .child(named(
                "more-search",
                row("more-search".into(), IconName::Search, Color::Icon, strings.section_search.into())
                    .on_click(cx.listener(|this, _, window, cx| this.open_search(window, cx))),
            ))
            .child(named(
                "more-statistics",
                row("more-statistics".into(), IconName::ChartNoAxesColumn, Color::Icon, strings.statistics.into())
                    .on_click(cx.listener(|this, _, window, cx| this.open_statistics(window, cx))),
            ))
            .child(named(
                "more-notifications",
                row("more-notifications".into(), IconName::Bell, Color::Icon, strings.notifications.into())
                    .when(unread > 0, |item| {
                        item.end_slot(Chip::new(unread.to_string(), cx.theme().status().error))
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.set_notices_open(true, cx))),
            ))
            .child(div().py(spacing::SM).child(Divider::horizontal()))
            .children(sync)
            .child(named(
                "more-settings",
                row("more-settings".into(), IconName::Settings, Color::Icon, strings.settings.into())
                    .on_click(cx.listener(|this, _, _, cx| this.open_settings(None, cx))),
            ))
            .into_any_element()
    }

    pub(super) fn render_notices_sheet(&self, cx: &mut Context<Self>) -> Option<BottomSheet> {
        let shell = cx.entity().downgrade();
        self.notices_open.then(|| {
            BottomSheet::new("notices-sheet", self.render_notices(cx)).on_dismiss(move |_, cx| {
                shell.update(cx, |shell, cx| shell.set_notices_open(false, cx)).ok();
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_follow_the_sidebar_and_replace_hidden_sections() {
        use Section::*;
        let all = [Search, Calendar, Matrix, Tasks, Pomodoro, Horizons, Habits, Countdown];
        assert_eq!(tab_sections(&all), [Calendar, Tasks, Pomodoro, Habits]);
        let without_focus = [Calendar, Search, Matrix, Tasks, Horizons, Habits, Countdown];
        assert_eq!(tab_sections(&without_focus), [Calendar, Matrix, Tasks, Habits]);
        assert_eq!(tab_sections(&[Tasks, Search]), [Tasks]);
    }
}
