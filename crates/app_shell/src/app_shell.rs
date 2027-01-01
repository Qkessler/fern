//! The app's shell: the sections, the ways to move between them, and what one section asks of
//! another. What only one platform has comes through [`ShellPlatform`] and [`ShellEvent`].

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use calendar_ui::CalendarView;
use countdown_ui::CountdownView;
use desktop_common::actions::{
    DismissTransient, GoToHorizons, GoToSummary, MinimizeWindow, NewTask, OpenSettings, PrintDetail,
    PrintList, Search, ShowAll, ShowCompleted, ShowInbox, ShowNext7Days, ShowShortcuts, ShowToday,
    ShowTomorrow, ShowTrash, ShowWontDo, StartStop, SyncNow, TogglePause, ToggleSidebar,
};
use desktop_common::plugin_bus::PluginBus;
use desktop_common::release_notes::ReleaseNotes;
use desktop_common::sync::{LiveCloudSnapshot, RealtimeStatus, SyncStatus};
use desktop_common::touch;
use fern_core::{RailItemId, Store};
use fern_i18n as i18n;
use focus_ui::FocusView;
use gpui::{AnyView, Edges, EventEmitter, Focusable as _};
use habit_ui::HabitView;
use horizons_ui::{HorizonsEvent, HorizonsView};
use life_clock_ui::{LifeClockEvent, LifeClockPaletteMode, LifeClockView};
use matrix_ui::MatrixView;
use settings_ui::Page;
use task_ui::search_modal::{SearchEvent, SearchModal};
use todo_ui::TodoView;
use ui::prelude::*;
use ui::{Placement, PopoverAttachment, WidthClass, adaptive};

mod alerts;
mod chrome;
mod compact;
pub mod notices;
pub mod sidebar;
#[cfg(test)]
mod tests;

pub use chrome::cloud_needs_sign_in;
pub use sidebar::Section;

use notices::{Notice, Notices};

/// What the shell can't do on its own because it differs between the desktop and a browser. The
/// shell calls these while it is being updated, so they must not read or update it in turn.
pub trait ShellPlatform {
    /// Closes the topmost thing the platform shows over the shell. False when there is none.
    fn dismiss_overlay(&self, _: &mut Window, _: &mut App) -> bool {
        false
    }

    fn minimize(&self, _: &mut Window, _: &mut App) {}

    /// Whether Settings lists the keyboard shortcuts.
    fn has_shortcut_settings(&self) -> bool {
        true
    }

    /// What the account menu offers for the window itself.
    fn window_commands(&self, _: &Window, _: &mut App) -> Vec<WindowCommand> {
        Vec::new()
    }

    fn plugin_page(&self, _plugin_id: &str, _view_id: &str, _: &mut Window, _: &mut App) -> Option<PluginPage> {
        None
    }

    /// A plugin's sidebar icon, drawn at `size` pixels in one color.
    fn plugin_icon(&self, _svg: &str, _size: u32, _ink: (u8, u8, u8), _: &App) -> Option<Arc<gpui::RenderImage>> {
        None
    }
}

pub type RunWindowCommand = Box<dyn Fn(&mut Window, &mut App)>;

pub struct WindowCommand {
    pub id: &'static str,
    pub icon: IconName,
    pub label: &'static str,
    pub checked: bool,
    pub run: RunWindowCommand,
}

/// A plugin's view in the place of a section.
pub struct PluginPage {
    pub view: AnyView,
    pub focus: gpui::FocusHandle,
    pub unmount: Box<dyn Fn(&mut App)>,
}

/// What the shell asks of the window it is in.
pub enum ShellEvent {
    OpenSettings { page: Option<Page>, notes: Option<Rc<ReleaseNotes>> },
    SyncRequested,
    RunPluginCommand { plugin_id: String, command_id: String, arg: Option<String> },
}

impl EventEmitter<ShellEvent> for AppShell {}

/// What the shell needs of a screen. A screen that arranges itself for a phone also overrides the
/// methods with a default.
trait WorkspaceSection {
    fn set_section_active(&self, active: bool, cx: &mut App);
    fn sync_section_external(&self, cx: &mut App);
    fn focus_section(&self, window: &mut Window, cx: &mut App);
    fn render_section(&self) -> AnyElement;

    /// Tells the screen which edges the shell's own bars keep clear of the notch, the home indicator
    /// and the keyboard. False if the screen leaves the others to the shell too.
    fn set_shell_edges(&self, _: Edges<bool>, _: &mut App) -> bool {
        false
    }

    /// Uncovers the pane under the current one. False when there is none.
    fn go_back(&self, _: &mut Window, _: &mut App) -> bool {
        false
    }

    /// Its tab was tapped while it already shows: back to where the section starts.
    fn go_home(&self, _: &mut Window, _: &mut App) {}
}

macro_rules! impl_workspace_section {
    ($($view:ty $({ $($adaptive:item)* })?),+ $(,)?) => {
        $(
            impl WorkspaceSection for gpui::Entity<$view> {
                fn set_section_active(&self, active: bool, cx: &mut App) {
                    self.update(cx, |view, cx| view.set_active(active, cx));
                }

                fn sync_section_external(&self, cx: &mut App) {
                    self.update(cx, |view, cx| view.sync_external(cx));
                }

                fn focus_section(&self, window: &mut Window, cx: &mut App) {
                    window.focus(&self.focus_handle(cx), cx);
                }

                fn render_section(&self) -> AnyElement {
                    self.clone().into_any_element()
                }

                $($($adaptive)*)?
            }
        )+
    };
}

impl_workspace_section!(
    TodoView {
        fn set_shell_edges(&self, edges: Edges<bool>, cx: &mut App) -> bool {
            self.update(cx, |todo, cx| todo.set_shell_edges(edges, cx));
            true
        }

        fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
            self.update(cx, |todo, cx| todo.go_back(window, cx))
        }

        fn go_home(&self, window: &mut Window, cx: &mut App) {
            self.update(cx, |todo, cx| todo.go_home(window, cx));
        }
    },
    CalendarView {
        fn go_back(&self, _: &mut Window, cx: &mut App) -> bool {
            self.update(cx, |calendar, cx| calendar.go_back(cx))
        }

        fn go_home(&self, _: &mut Window, cx: &mut App) {
            self.update(cx, |calendar, cx| calendar.go_home(cx));
        }
    },
    HorizonsView {
        fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
            self.update(cx, |horizons, cx| horizons.go_back(window, cx))
        }

        fn go_home(&self, window: &mut Window, cx: &mut App) {
            self.update(cx, |horizons, cx| horizons.go_home(window, cx));
        }
    },
    MatrixView {
        fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
            self.update(cx, |matrix, cx| matrix.go_back(window, cx))
        }

        fn go_home(&self, window: &mut Window, cx: &mut App) {
            self.update(cx, |matrix, cx| matrix.go_home(window, cx));
        }
    },
    CountdownView {
        fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
            self.update(cx, |countdown, cx| countdown.go_back(window, cx))
        }

        fn go_home(&self, window: &mut Window, cx: &mut App) {
            self.update(cx, |countdown, cx| countdown.go_back(window, cx));
        }
    },
    LifeClockView,
    HabitView {
        fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
            self.update(cx, |habits, cx| habits.go_back(window, cx))
        }

        fn go_home(&self, window: &mut Window, cx: &mut App) {
            self.update(cx, |habits, cx| habits.go_home(window, cx));
        }
    },
    FocusView {
        fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
            self.update(cx, |focus, cx| focus.go_back(window, cx))
        }

        fn go_home(&self, window: &mut Window, cx: &mut App) {
            self.update(cx, |focus, cx| focus.go_home(window, cx));
        }
    },
);

pub struct AppShell {
    pub store: Rc<Store>,
    platform: Rc<dyn ShellPlatform>,
    section: Section,
    pub todo: gpui::Entity<TodoView>,
    pub calendar: gpui::Entity<CalendarView>,
    pub horizons: gpui::Entity<HorizonsView>,
    pub matrix: gpui::Entity<MatrixView>,
    pub countdown: gpui::Entity<CountdownView>,
    pub life_clock: gpui::Entity<LifeClockView>,
    life_clock_rail_hidden: bool,
    pub habits: gpui::Entity<HabitView>,
    pub focus: gpui::Entity<FocusView>,
    plugin_pages: HashMap<(String, String), PluginPage>,
    search: Option<gpui::Entity<SearchModal>>,
    search_return_focus: Option<gpui::FocusHandle>,
    account_menu_open: bool,
    notices: Notices,
    notices_open: bool,
    active_alerts: Vec<Notice>,
    /// How the last sync went. None while sync isn't set up, and then there is no button for it.
    sync: Option<SyncStatus>,
    /// The running timer as the rail last showed it.
    focus_clock: Option<(String, bool)>,
    /// Settings → Features: the sections shown in the sidebar.
    features: fern_core::Features,
    /// Full rail item order including plugin sidebar views.
    rail_items: Vec<RailItemId>,
    /// Scroll handle for the left navigation rail (needed so drag slot calculation accounts for scroll).
    rail_scroll: gpui::ScrollHandle,
    /// The rail icon currently being dragged, and the order before the drag started (for Escape).
    dragging_rail: Option<Section>,
    rail_drag_origin: Option<Vec<RailItemId>>,
    settings_open: bool,
    update_notice: Option<Rc<ReleaseNotes>>,
    /// The Statistics page opened from the account menu, which covers the whole window.
    statistics_open: bool,
    /// Whether a compact window shows the sections without a tab of their own instead of the section.
    more_open: bool,
    more_focus: gpui::FocusHandle,
    /// Something of the host's that needs attention, above the tabs or along the bottom.
    banner: Option<AnyView>,
    /// The edges the section on screen was last told about.
    shell_edges: Option<(Section, Edges<bool>)>,
    /// Whether the shell also keeps that section clear of the edges without a bar.
    pads_section: bool,
    /// The sidebar icon under the pointer, whose name shows beside it.
    nav_hovered: Option<Section>,
}

impl AppShell {
    pub fn new(
        store: Rc<Store>,
        preferences: &fern_core::Preferences,
        platform: Rc<dyn ShellPlatform>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        desktop_common::ActivePreferences::sync_from_preferences(
            preferences,
            desktop_common::sound::enabled(&store),
            cx,
        );
        desktop_common::motion::refresh(cx);
        cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                desktop_common::motion::refresh(cx);
            }
        }).detach();
        let features = preferences.features;
        let rail_items = preferences.rail_items.clone();
        let initial_section = Section::Tasks;
        let todo = cx.new(|cx| TodoView::new(store.clone(), window, cx));
        let calendar = cx.new(|cx| CalendarView::new_inactive(store.clone(), window, cx));
        // A task clicked in the calendar opens in the task list with its details.
        cx.subscribe_in(&calendar, window, |this, _, calendar_ui::OpenTask(id), window, cx| {
            this.open_task(*id, window, cx);
        })
        .detach();
        // A picker asked for in the calendar's right-click menu opens with the task in the list.
        cx.subscribe_in(&calendar, window, |this, _, calendar_ui::OpenTaskPicker(id, what), window, cx| {
            let (id, what) = (*id, *what);
            if !this.select(Section::Tasks, window, cx) {
                return;
            }
            this.todo.update(cx, |todo, cx| {
                todo.open_task_in_all(id, cx);
                todo.start_detail(id, what, window, cx);
            });
        })
        .detach();
        cx.subscribe_in(&calendar, window, |this, _, task_ui::task_detail::StartFocus(id, title, stopwatch), window, cx| {
            let (target, stopwatch) = ((*id, title.clone()), *stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.focus.update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
            }
        })
        .detach();
        cx.subscribe_in(&calendar, window, |this, _, calendar_ui::OpenHabit(id), window, cx| {
            let id = *id;
            if this.select(Section::Habits, window, cx) {
                this.habits.update(cx, |habits, cx| habits.select(id, cx));
            }
        })
        .detach();
        // "Start Focus" in a task's menu starts a Pomodoro for it in the Focus section.
        cx.subscribe_in(&todo, window, |this, _, task_ui::task_detail::StartFocus(id, title, stopwatch), window, cx| {
            let (target, stopwatch) = ((*id, title.clone()), *stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.focus.update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
            }
        })
        .detach();
        cx.subscribe_in(&todo, window, |this, _, todo_ui::OpenHabit(id), window, cx| {
            let id = *id;
            if this.select(Section::Habits, window, cx) {
                this.habits.update(cx, |habits, cx| habits.select(id, cx));
            }
        })
        .detach();
        cx.subscribe_in(&todo, window, |this, _, event: &todo_ui::StartHabitFocus, window, cx| {
            let (habit_id, title, stopwatch) = (event.habit_id, event.title.clone(), event.stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.focus.update(cx, |focus, cx| focus.start_for_habit(Some(habit_id), title, stopwatch, cx));
            }
        })
        .detach();
        let horizons = cx.new(|cx| HorizonsView::new_inactive(store.clone(), window, cx));
        cx.subscribe_in(&horizons, window, |this, _, event: &HorizonsEvent, window, cx| {
            match event {
                HorizonsEvent::StartFocus {
                    task_id,
                    title,
                    stopwatch,
                } => {
                    let (target, stopwatch) = ((*task_id, title.clone()), *stopwatch);
                    if this.select(Section::Pomodoro, window, cx) {
                        this.focus
                            .update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
                    }
                }
                HorizonsEvent::OpenSearch => {
                    this.open_search(window, cx);
                }
            }
        })
        .detach();
        let matrix = cx.new(|cx| MatrixView::new_inactive(store.clone(), cx));
        cx.subscribe_in(&matrix, window, |this, _, matrix_ui::OpenTask(id), window, cx| {
            this.open_task(*id, window, cx);
        })
        .detach();
        cx.subscribe_in(&matrix, window, |this, _, task_ui::task_detail::StartFocus(id, title, stopwatch), window, cx| {
            let (target, stopwatch) = ((*id, title.clone()), *stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.focus.update(cx, |focus, cx| focus.start_for(Some(target.0), target.1, stopwatch, cx));
            }
        })
        .detach();
        let countdown = cx.new(|cx| CountdownView::new_inactive(store.clone(), cx));
        let life_clock = cx.new(|cx| LifeClockView::new_inactive(store.clone(), cx));
        cx.subscribe(&life_clock, |this, _, event: &LifeClockEvent, cx| match event {
            LifeClockEvent::ToggleSidebar => {
                this.toggle_life_clock_rail(cx);
            }
            LifeClockEvent::PaletteChanged(_) => {
                cx.notify();
            }
        })
        .detach();
        let habits = cx.new(|cx| HabitView::new_inactive(store.clone(), cx));
        // "Start Focus" in a habit's menu starts a Pomodoro or a stopwatch linked to it.
        cx.subscribe_in(&habits, window, |this, _, event: &habit_ui::StartFocus, window, cx| {
            let (habit_id, title, stopwatch) = (event.habit_id, event.title.clone(), event.stopwatch);
            if this.select(Section::Pomodoro, window, cx) {
                this.focus.update(cx, |focus, cx| focus.start_for_habit(habit_id, title, stopwatch, cx));
            }
        })
        .detach();
        let focus = cx.new(|cx| FocusView::new_inactive(store.clone(), cx));
        cx.observe(&focus, |this, focus, cx| {
            let clock = focus.read(cx).running_clock();
            if this.focus_clock != clock {
                this.focus_clock = clock;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&focus, window, |this, _, focus_ui::StatsClosed, window, cx| {
            this.statistics_open = false;
            this.sync_active_section(cx);
            if this.section == Section::LifeClock {
                window.focus(&this.life_clock.focus_handle(cx), cx);
            }
            cx.notify();
        })
        .detach();
        cx.observe_global::<PluginBus>(|_, cx| cx.notify()).detach();
        cx.observe_global::<desktop_common::celebration::Celebration>(|_, cx| cx.notify()).detach();
        cx.observe_global::<LiveCloudSnapshot>(|_, cx| cx.notify()).detach();
        let mut this = Self {
            store,
            platform,
            section: initial_section,
            todo,
            calendar,
            horizons,
            matrix,
            countdown,
            life_clock,
            life_clock_rail_hidden: false,
            habits,
            focus,
            plugin_pages: HashMap::new(),
            search: None,
            search_return_focus: None,
            account_menu_open: false,
            notices: Notices::default(),
            notices_open: false,
            active_alerts: Vec::new(),
            sync: None,
            focus_clock: None,
            features,
            rail_items,
            rail_scroll: gpui::ScrollHandle::new(),
            dragging_rail: None,
            rail_drag_origin: None,
            settings_open: false,
            update_notice: None,
            statistics_open: false,
            more_open: false,
            more_focus: cx.focus_handle(),
            banner: None,
            shell_edges: None,
            pads_section: true,
            nav_hovered: None,
        };
        this.sync_active_section(cx);
        this
    }

    pub fn section(&self) -> &Section {
        &self.section
    }

    pub fn features(&self) -> fern_core::Features {
        self.features
    }

    pub fn search_modal(&self) -> Option<&gpui::Entity<SearchModal>> {
        self.search.as_ref()
    }

    pub fn statistics_open(&self) -> bool {
        self.statistics_open
    }

    /// Whether Settings is open somewhere. The update notice stays away meanwhile.
    pub fn set_settings_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.settings_open = open;
        cx.notify();
    }

    /// Offers the notes of the version just installed beside the bell.
    pub fn set_update_notice(&mut self, notes: Option<Rc<ReleaseNotes>>, cx: &mut Context<Self>) {
        self.update_notice = notes;
        cx.notify();
    }

    /// None when sync isn't set up.
    pub fn set_sync_status(&mut self, status: Option<SyncStatus>, cx: &mut Context<Self>) {
        self.sync = status;
        cx.notify();
    }

    /// Shows a strip of the host's under the section, or takes it away.
    pub fn set_banner(&mut self, banner: Option<AnyView>, cx: &mut Context<Self>) {
        self.banner = banner;
        cx.notify();
    }

    /// The appearance the window's buttons need to stand out from the section under them, where
    /// it isn't the theme's.
    pub fn caption_appearance(&self, cx: &App) -> Option<theme::Appearance> {
        (self.section == Section::LifeClock
            && !self.statistics_open
            && self.life_clock.read(cx).palette_mode() == LifeClockPaletteMode::Classic)
            .then_some(theme::Appearance::Light)
    }

    pub fn prepare_to_leave_calendar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.section != Section::Calendar
            || self.calendar.update(cx, |calendar, cx| calendar.finish_task_before_navigation(cx))
        {
            return true;
        }
        window.focus(&self.calendar.focus_handle(cx), cx);
        false
    }

    fn builtin_sections(&self) -> [(Section, &dyn WorkspaceSection); 8] {
        [
            (Section::Tasks, &self.todo),
            (Section::Calendar, &self.calendar),
            (Section::Horizons, &self.horizons),
            (Section::Matrix, &self.matrix),
            (Section::Countdown, &self.countdown),
            (Section::LifeClock, &self.life_clock),
            (Section::Habits, &self.habits),
            (Section::Pomodoro, &self.focus),
        ]
    }

    fn builtin_section(&self, section: &Section) -> Option<&dyn WorkspaceSection> {
        let normalized = if matches!(section, Section::Search) {
            &Section::Tasks
        } else {
            section
        };
        self.builtin_sections()
            .into_iter()
            .find_map(|(sec, widget)| (sec == *normalized).then_some(widget))
    }

    fn sync_active_section(&mut self, cx: &mut Context<Self>) {
        let stats = self.statistics_open;
        let current = if matches!(self.section, Section::Search) {
            Section::Tasks
        } else {
            self.section.clone()
        };
        for (sec, widget) in self.builtin_sections() {
            let active = if sec == Section::Pomodoro {
                stats || current == Section::Pomodoro
            } else {
                !stats && current == sec
            };
            widget.set_section_active(active, cx);
        }
    }

    fn sync_external_all(&self, cx: &mut Context<Self>) {
        for (_, widget) in self.builtin_sections() {
            widget.sync_section_external(cx);
        }
    }

    /// Re-reads the preferences and every view, after changes from outside the views.
    pub fn reload_all(&mut self, cx: &mut Context<Self>) {
        let preferences = self.store.preferences().unwrap_or_default();
        desktop_common::ActivePreferences::sync_from_preferences(
            &preferences,
            desktop_common::sound::enabled(&self.store),
            cx,
        );
        self.features = preferences.features;
        self.rail_items = preferences.rail_items;
        self.sync_external_all(cx);
        cx.notify();
    }

    /// Applies what changed in Settings, which can also be the section on screen turned off.
    pub fn apply_settings_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_all(cx);
        if !self.section.enabled(self.features) {
            self.select(Section::Tasks, window, cx);
        }
    }

    /// The plugin and view ids of the pages that are mounted or on screen.
    pub fn plugin_page_ids(&self) -> Vec<(String, String)> {
        let on_screen = match &self.section {
            Section::Plugin { plugin_id, view_id } => Some((plugin_id.to_string(), view_id.to_string())),
            _ => None,
        };
        self.plugin_pages.keys().cloned().chain(on_screen).collect()
    }

    /// Unmounts the plugin pages that aren't `kept`, and leaves the section if it was one of them,
    /// unless plugins haven't started yet.
    pub fn retain_plugin_pages(&mut self, kept: &HashSet<(String, String)>, started: bool, cx: &mut Context<Self>) {
        for (_, page) in self.plugin_pages.extract_if(|ids, _| !kept.contains(ids)) {
            (page.unmount)(cx);
        }
        if started
            && let Section::Plugin { plugin_id, view_id } = &self.section
            && !kept.contains(&(plugin_id.to_string(), view_id.to_string()))
        {
            self.section = Section::Tasks;
            self.sync_active_section(cx);
        }
        cx.notify();
    }

    pub fn unmount_plugin_pages(&mut self, cx: &mut Context<Self>) {
        for (_, page) in self.plugin_pages.drain() {
            (page.unmount)(cx);
        }
    }

    pub fn set_life_clock_rail_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        self.life_clock_rail_hidden = hidden;
        self.life_clock
            .update(cx, |view, cx| view.set_sidebar_hidden(hidden, cx));
        cx.notify();
    }

    fn toggle_life_clock_rail(&mut self, cx: &mut Context<Self>) {
        let hidden = !self.life_clock_rail_hidden;
        self.set_life_clock_rail_hidden(hidden, cx);
    }

    pub fn select(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Search is a popover over the current screen, as in the original.
        if section == Section::Search {
            self.open_search(window, cx);
            return true;
        }
        if section != Section::Calendar && !self.prepare_to_leave_calendar(window, cx) {
            return false;
        }
        if self.section == Section::LifeClock && section != Section::LifeClock {
            self.life_clock_rail_hidden = false;
            self.life_clock
                .update(cx, |view, cx| view.set_sidebar_hidden(false, cx));
        }
        if self.section != section
            && let Section::Plugin {
                ref plugin_id,
                ref view_id,
            } = self.section
        {
            let key = (plugin_id.to_string(), view_id.to_string());
            if let Some(page) = self.plugin_pages.remove(&key) {
                (page.unmount)(cx);
            }
        }
        let left_more = std::mem::take(&mut self.more_open);
        self.todo.update(cx, |todo, cx| todo.stop_search(cx));
        let plugin_target = match &section {
            Section::Plugin { plugin_id, view_id } => Some((plugin_id.clone(), view_id.clone())),
            _ => None,
        };
        self.section = section;
        self.sync_active_section(cx);
        if let Some((plugin_id, view_id)) = plugin_target {
            let key = (plugin_id.to_string(), view_id.to_string());
            if !self.plugin_pages.contains_key(&key)
                && let Some(page) = self.platform.plugin_page(&plugin_id, &view_id, window, cx)
            {
                self.plugin_pages.insert(key.clone(), page);
            }
            if let Some(page) = self.plugin_pages.get(&key) {
                window.focus(&page.focus, cx);
            }
        } else if !matches!(self.section, Section::Tasks | Section::Search)
            && let Some(widget) = self.builtin_section(&self.section)
        {
            widget.focus_section(window, cx);
        } else if left_more {
            self.focus_section(window, cx);
        }
        cx.notify();
        true
    }

    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(search) = self.search.take() else { return false };
        SearchModal::clear_plugin_search_hits(cx);
        // Dismissing search should resume the same editor, tab or list. A result
        // that navigates elsewhere can then focus its own destination.
        if let Some(previous) = self.search_return_focus.take()
            && self.section == Section::Tasks
            && search.read(cx).contains_focus(window, cx)
        {
            window.focus(&previous, cx);
        }
        cx.notify();
        true
    }

    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.is_none() && self.section == Section::Tasks {
            self.search_return_focus = window.focused(cx);
        }
        let search = cx.new(|cx| SearchModal::new(self.store.clone(), cx));
        cx.subscribe_in(&search, window, |this, _, event, window, cx| {
            this.close_search(window, cx);
            match event {
                SearchEvent::OpenTask(id) => {
                    this.open_task(*id, window, cx);
                }
                SearchEvent::OpenHabit(id) => {
                    let id = *id;
                    if this.select(Section::Habits, window, cx) {
                        this.habits.update(cx, |habits, cx| habits.select(id, cx));
                    }
                }
                SearchEvent::OpenView(fern_core::View::Search(query)) => {
                    let query = query.clone();
                    if this.select(Section::Tasks, window, cx) {
                        this.todo.update(cx, |todo, cx| todo.show_search_results(query, cx));
                    }
                }
                SearchEvent::OpenView(view) => {
                    let view = view.clone();
                    this.show_view(view, window, cx);
                }
                SearchEvent::CreateTask(query) => this.create_searched_task(query, window, cx),
                SearchEvent::RunPluginCommand { plugin_id, command_id, arg } => {
                    cx.emit(ShellEvent::RunPluginCommand {
                        plugin_id: plugin_id.clone(),
                        command_id: command_id.clone(),
                        arg: arg.clone(),
                    });
                }
                SearchEvent::Dismissed => {}
            }
            cx.notify();
        })
        .detach();
        window.focus(&search.focus_handle(cx), cx);
        if adaptive::uses_sheets(window, cx) {
            desktop_common::touch_keyboard::request(window, cx);
        }
        self.search = Some(search);
        cx.notify();
    }

    /// Adds what was typed in the search as a task, and shows it in the task list.
    fn create_searched_task(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let plugins_decide = desktop_common::plugin_bus::PluginHooksGlobal::global(cx).is_some_and(|hooks| hooks.is_active());
        if !plugins_decide {
            if self.add_quick_task_with(text, None, None, None, cx) {
                self.select(Section::Tasks, window, cx);
            } else {
                notify_save_failure(cx);
            }
            return;
        }
        let (lists, preferences) = self.quick_add_context();
        let (creating, showing) = (cx.weak_entity(), cx.weak_entity());
        let window_handle = window.window_handle();
        desktop_common::plugin_bus::run_quick_add_hooks_with_parent(
            vec![text.to_owned()],
            None,
            None,
            None,
            lists,
            preferences,
            cx,
            move |item, parent_id, cx| {
                creating.update(cx, |this, cx| this.create_from_quick_add(item, parent_id, None, None, None, cx)).unwrap_or(false)
            },
            move |created, failed, cx| {
                if created {
                    window_handle
                        .update(cx, |_, window, cx| {
                            showing.update(cx, |this, cx| this.select(Section::Tasks, window, cx)).ok();
                        })
                        .ok();
                }
                if !failed.is_empty() {
                    notify_save_failure(cx);
                }
            },
        );
    }

    /// Creates what the plugins made of a line typed in a quick add field.
    pub fn create_from_quick_add(
        &mut self,
        item: desktop_common::plugin_bus::QuickAddCreation,
        parent_id: Option<fern_core::Id>,
        date: Option<chrono::NaiveDate>,
        priority: Option<fern_core::Priority>,
        list: Option<Option<fern_core::Id>>,
        cx: &mut Context<Self>,
    ) -> bool {
        use desktop_common::plugin_bus::QuickAddCreation;
        match item {
            QuickAddCreation::Draft { draft, top } => self.add_plugin_task_draft(*draft, top, parent_id, cx),
            QuickAddCreation::RawLine(line) => self.add_quick_task_with(&line, date, priority, list, cx),
        }
    }

    fn new_task(&mut self, _: &NewTask, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_add(window, cx);
    }

    /// A task from the Quick Add window.
    pub fn add_quick_task_with(
        &mut self,
        text: &str,
        date: Option<chrono::NaiveDate>,
        priority: Option<fern_core::Priority>,
        list: Option<Option<fern_core::Id>>,
        cx: &mut Context<Self>,
    ) -> bool {
        self.todo.update(cx, |todo, cx| todo.try_add_quick_with(text, date, priority, list, cx))
    }

    /// Creates a task from a plugin-modified `beforeTaskCreate` draft.
    pub fn add_plugin_task_draft(
        &mut self,
        draft: fern_core::TaskDraft,
        top: bool,
        parent_id: Option<fern_core::Id>,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Err(err) = self.store.create_task_with_parent(draft, top, parent_id) {
            desktop_common::logging::log_error("plugin", format!("failed to create plugin-modified task: {err:#}"));
            return false;
        }
        desktop_common::data_version::data_changed(cx.entity_id(), cx);
        self.reload_all(cx);
        true
    }

    /// Lists and user preferences (recognition + task defaults) for the Quick Add window.
    pub fn quick_add_context(&self) -> (Vec<fern_core::List>, fern_core::Preferences) {
        let archived = self.store.archived_list_ids().unwrap_or_default();
        let lists = self
            .store
            .lists()
            .unwrap_or_default()
            .into_iter()
            .filter(|l| !archived.contains(&l.id))
            .collect();
        let preferences = self.store.preferences().unwrap_or_default();
        (lists, preferences)
    }

    /// The add field of the task list, focused: New Task.
    pub fn quick_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.select(Section::Tasks, window, cx) {
            self.todo.update(cx, |todo, cx| todo.focus_new_task(window, cx));
        }
    }

    fn search(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        self.select(Section::Search, window, cx);
    }

    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        if self.section == Section::LifeClock {
            self.toggle_life_clock_rail(cx);
        } else {
            self.todo.update(cx, |todo, cx| todo.toggle_lists(cx));
        }
    }

    pub fn show_view(&mut self, view: fern_core::View, window: &mut Window, cx: &mut Context<Self>) {
        if self.select(Section::Tasks, window, cx) {
            self.todo.update(cx, |todo, cx| todo.select_view(view, window, cx));
        }
    }

    pub fn open_statistics(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.account_menu_open = false;
        self.statistics_open = true;
        self.sync_active_section(cx);
        self.focus.update(cx, |focus, cx| focus.open_stats_overview(cx));
        window.focus(&self.focus.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn open_settings(&mut self, page: Option<Page>, cx: &mut Context<Self>) {
        self.account_menu_open = false;
        cx.emit(ShellEvent::OpenSettings { page, notes: None });
        cx.notify();
    }

    fn request_sync(&mut self, cx: &mut Context<Self>) {
        cx.emit(ShellEvent::SyncRequested);
    }

    /// Opens a task from a `fern://task/…` link or notice.
    pub fn open_task(&mut self, task: fern_core::Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.select(Section::Tasks, window, cx) {
            self.todo.update(cx, |todo, cx| {
                todo.open_task_in_all(task, cx);
            });
        }
    }

    pub fn close_statistics(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.statistics_open) {
            self.focus.update(cx, |focus, cx| focus.close_stats(cx));
            self.sync_active_section(cx);
            cx.notify();
        }
    }

    /// Closes what lies over the section on screen: search, menus, notifications and statistics.
    pub fn close_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search(window, cx);
        self.account_menu_open = false;
        self.notices_open = false;
        self.close_statistics(cx);
    }

    fn dismiss_any_transient(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.platform.dismiss_overlay(window, cx) {
            return true;
        }
        if self.cancel_rail_drag(window, cx) {
            return true;
        }
        if self.account_menu_open {
            self.set_account_menu(false, cx);
            return true;
        }
        if self.notices_open {
            self.set_notices_open(false, cx);
            return true;
        }
        if self.search.clone().is_some_and(|search| search.update(cx, |search, cx| search.dismiss_menu(cx))) {
            return true;
        }
        if self.close_search(window, cx) {
            cx.notify();
            return true;
        }
        if self.statistics_open {
            if self.focus.update(cx, |focus, cx| focus.dismiss_transient(cx)) {
                return true;
            }
            self.close_statistics(cx);
            return true;
        }
        // The section under More is out of sight.
        if self.more_open && WidthClass::of(window) == WidthClass::Compact {
            return false;
        }
        match &self.section {
            Section::Tasks | Section::Search => {
                self.todo.update(cx, |todo, cx| todo.dismiss_transient(window, cx))
            }
            Section::Calendar => {
                self.calendar.update(cx, |cal, cx| cal.try_dismiss_transient(window, cx))
            }
            Section::Horizons => {
                self.horizons.update(cx, |horizons, cx| horizons.dismiss_transient(window, cx))
            }
            Section::Matrix => {
                self.matrix.update(cx, |matrix, cx| matrix.try_dismiss_transient(window, cx))
            }
            Section::Habits => self.habits.update(cx, |habits, cx| habits.dismiss_transient(cx)),
            Section::Pomodoro => self.focus.update(cx, |focus, cx| focus.dismiss_transient(cx)),
            Section::Countdown => {
                self.countdown.update(cx, |countdown, cx| countdown.dismiss_transient(cx))
            }
            Section::LifeClock => {
                if self.life_clock.update(cx, |view, cx| view.dismiss_transient(cx)) {
                    true
                } else if self.life_clock_rail_hidden {
                    self.set_life_clock_rail_hidden(false, cx);
                    true
                } else {
                    false
                }
            }
            Section::Plugin { .. } => false,
        }
    }

    fn dismiss_transient(&mut self, _: &DismissTransient, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_or_go_back(window, cx) {
            cx.propagate();
        }
    }

    /// Moves the focus to the current section after something over it has gone, without opening a
    /// phone's keyboard.
    pub fn focus_section(&self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.section, Section::Tasks | Section::Search) {
            self.todo.update(cx, |todo, cx| todo.focus_list(window, cx));
        } else if let Some(widget) = self.builtin_section(&self.section) {
            widget.focus_section(window, cx);
        }
    }

    fn close_or_go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.dismiss_any_transient(window, cx) || self.go_back(window, cx)
    }

    fn sync_shell_edges(&mut self, edges: Edges<bool>, cx: &mut Context<Self>) {
        let told = Some((self.section.clone(), edges));
        if self.shell_edges != told {
            let pads = self.builtin_section(&self.section).is_none_or(|section| !section.set_shell_edges(edges, cx));
            self.shell_edges = told;
            self.pads_section = pads;
        }
    }

    /// In a compact window: from one of the section's panes to the one under it, from a section
    /// without a tab to More, and from More to a section with one.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if WidthClass::of(window) != WidthClass::Compact {
            return false;
        }
        let has_tab = self.has_tab(&self.section, cx);
        if self.more_open {
            if has_tab {
                self.more_open = false;
                self.focus_section(window, cx);
                cx.notify();
            }
            return has_tab;
        }
        if self.builtin_section(&self.section).is_some_and(|widget| widget.go_back(window, cx)) {
            return true;
        }
        if !has_tab {
            self.open_more(window, cx);
        }
        !has_tab
    }

    fn minimize_window(&mut self, _: &MinimizeWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.dismiss_any_transient(window, cx) {
            return;
        }
        self.platform.minimize(window, cx);
    }
}

/// Says that a task could not be saved. The text stays where it was typed.
pub fn notify_save_failure(cx: &mut App) {
    use desktop_common::plugin_bus::ToastLevel;
    let message = i18n::t(cx).task_save_failed;
    PluginBus::update(cx, |bus| {
        bus.push_toast("quick_add", message, ToastLevel::Error, chrono::Utc::now().timestamp_millis());
    });
}

impl Render for AppShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        touch::begin_frame(window);
        let theme = cx.theme().clone();
        if !cx.has_active_drag() && self.dragging_rail.take().is_some()
            && let Some(origin) = self.rail_drag_origin.take()
        {
            self.rail_items = origin;
        }
        let this = cx.entity().downgrade();
        let on_select = move |section, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.select(section, window, cx)).ok();
        };
        let hover_target = cx.entity().downgrade();
        let on_nav_hover = move |section: Section, hovered: bool, cx: &mut App| {
            hover_target
                .update(cx, |this, cx| {
                    let now = if hovered {
                        Some(section)
                    } else {
                        this.nav_hovered.take().filter(|s| s != &section)
                    };
                    if this.nav_hovered != now {
                        this.nav_hovered = now;
                        cx.notify();
                    }
                })
                .ok();
        };
        let on_start_rail_drag = {
            let this = cx.entity().downgrade();
            move |section, cx: &mut App| {
                this.update(cx, |this, cx| this.start_rail_drag(section, cx)).ok();
            }
        };
        let on_avatar = cx.listener(|this, _, _, cx| this.set_account_menu(!this.account_menu_open, cx));
        let avatar_badge = cx
            .try_global::<LiveCloudSnapshot>()
            .map(|g| &g.0)
            .filter(|s| s.signed_in)
            .map(|snap| {
                let status = theme.status();
                let dot = if matches!(self.sync, Some(SyncStatus::Failed(_))) {
                    Some(status.error)
                } else {
                    match snap.realtime {
                        RealtimeStatus::Live => Some(status.success),
                        RealtimeStatus::Connecting => Some(status.warning),
                        RealtimeStatus::Disconnected => None,
                        RealtimeStatus::SessionExpired => Some(status.error),
                    }
                };
                sidebar::AvatarBadge {
                    initials: Some(snap.initials.clone()),
                    status_dot: dot,
                    tooltip: Some(if snap.display_name.trim().is_empty() {
                        snap.email.clone()
                    } else {
                        format!("{} ({})", snap.display_name, snap.email)
                    }),
                }
            })
            .unwrap_or_default();
        let account_menu = self.account_menu_open.then(|| {
            PopoverAttachment::new(Placement::RightTop, self.render_account_menu(window, cx)).into_any_element()
        });
        let features = self.features;
        let syncing = matches!(self.sync, Some(SyncStatus::Running));
        let sync_finished = ui::motion::change(
            "sync-finished", syncing, std::time::Duration::from_millis(940), window, cx,
        ).is_some_and(|(previous, _)| previous && matches!(self.sync, Some(SyncStatus::Done(_))));
        let sync_button = self.sync.as_ref().map(|status| sidebar::SyncButton {
            running: syncing,
            confirmed: sync_finished,
            tooltip: chrome::sync_tooltip(status, i18n::t(cx), cx),
            failed: matches!(self.sync, Some(SyncStatus::Failed(_))),
            on_click: Box::new(cx.listener(|this, _, _, cx| this.request_sync(cx))),
        });
        let compact = WidthClass::of(window) == WidthClass::Compact;
        let shows_tabs = self.shows_tabs(window);
        let has_bar_below = shows_tabs || self.banner.is_some();
        self.sync_shell_edges(Edges { bottom: has_bar_below, ..Default::default() }, cx);
        let covered_top = adaptive::covered_top(window);
        let covered_bottom = if has_bar_below { px(0.) } else { adaptive::covered_bottom(window) };
        let pads_section = self.pads_section;
        let keep_clear = |body: gpui::Div| {
            if pads_section { body.pt(covered_top).pb(covered_bottom) } else { body }
        };
        let bell_panel = if self.notices_open && compact {
            None
        } else if self.notices_open {
            Some(self.render_notices(cx))
        } else if !self.settings_open && self.search.is_none() && !self.account_menu_open {
            self.render_update_notice(cx)
        } else {
            None
        };
        let bell = sidebar::Bell {
            unread: self.notices.unread,
            on_click: Box::new(cx.listener(|this, _, _, cx| {
                this.update_notice = None;
                let open = !this.notices_open;
                this.set_notices_open(open, cx)
            })),
            menu: bell_panel.map(|panel| PopoverAttachment::new(Placement::RightBottom, panel).into_any_element()),
        };

        let main_panel = if !self.statistics_open {
            let focus_clock = self.focus.read(cx).running_clock();
            let plugin_view = if let Section::Plugin {
                ref plugin_id,
                ref view_id,
            } = self.section
            {
                self.plugin_pages
                    .get(&(plugin_id.to_string(), view_id.to_string()))
                    .map(|page| page.view.clone())
            } else {
                None
            };
            let hide_rail = compact || self.section == Section::LifeClock && self.life_clock_rail_hidden;
            let rail = (!hide_rail).then(|| {
                sidebar::render(
                    &self.section,
                    self.nav_hovered.as_ref(),
                    &self.rail_items,
                    self.dragging_rail.as_ref(),
                    &self.rail_scroll,
                    on_nav_hover,
                    on_select,
                    on_start_rail_drag,
                    on_avatar,
                    avatar_badge,
                    account_menu,
                    bell,
                    sync_button,
                    focus_clock,
                    features,
                    &self.platform,
                    covered_bottom,
                    window,
                    cx,
                )
            });
            let body = if compact && self.more_open {
                div().flex_1().min_w_0().h_full().child(self.render_more(window, cx))
            } else if let Some(widget) = self.builtin_section(&self.section) {
                div().flex_1().min_w_0().h_full().map(keep_clear).child(widget.render_section())
            } else {
                let mut el = div().flex_1().min_w_0().h_full();
                if let Some(view) = plugin_view {
                    el = el.pt(covered_top).pb(covered_bottom).child(view);
                }
                el
            };
            Some((rail, body))
        } else {
            None
        };

        let sections = h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_start()
            .when(self.statistics_open, |el| {
                el.child(div().size_full().pt(covered_top).pb(covered_bottom).child(self.focus.clone()))
            })
            .when_some(main_panel, |el, (rail, body)| el.children(rail).child(body));
        let banner = self.banner.clone().map(|banner| {
            let home_indicator = if shows_tabs { px(0.) } else { adaptive::covered_bottom(window) };
            div().flex_none().w_full().pb(home_indicator).child(banner)
        });
        let content = v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .key_context("Workspace")
            .on_action(cx.listener(Self::minimize_window))
            .on_action(cx.listener(Self::new_task))
            .on_action(cx.listener(Self::search))
            .on_action(cx.listener(|this, _: &SyncNow, _, cx| this.request_sync(cx)))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(|this, _: &ShowShortcuts, _, cx| {
                if this.platform.has_shortcut_settings() {
                    this.open_settings(Some(Page::Shortcuts), cx)
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, _, cx| this.open_settings(None, cx)))
            .on_action(cx.listener(|this, _: &ShowAll, window, cx| this.show_view(fern_core::View::All, window, cx)))
            .on_action(cx.listener(|this, _: &ShowInbox, window, cx| this.show_view(fern_core::View::Inbox, window, cx)))
            .on_action(cx.listener(|this, _: &ShowToday, window, cx| this.show_view(fern_core::View::Today, window, cx)))
            .on_action(cx.listener(|this, _: &ShowTomorrow, window, cx| {
                this.show_view(fern_core::View::Tomorrow, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowNext7Days, window, cx| {
                this.show_view(fern_core::View::Next7Days, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowCompleted, window, cx| {
                this.show_view(fern_core::View::Completed, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowWontDo, window, cx| {
                this.show_view(fern_core::View::WontDo, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowTrash, window, cx| {
                this.show_view(fern_core::View::Trash, window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoToHorizons, window, cx| {
                if this.features.horizons && desktop_common::calendar::horizons_enabled(cx) {
                    this.select(Section::Horizons, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &GoToSummary, window, cx| {
                if this.features.tasks {
                    this.show_view(fern_core::View::Summary, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PrintList, _, cx| {
                if matches!(this.section, Section::Tasks | Section::Search) {
                    this.todo.update(cx, |todo, cx| todo.print_list(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &PrintDetail, _, cx| {
                if matches!(this.section, Section::Tasks | Section::Search) {
                    this.todo.update(cx, |todo, cx| todo.print_selected_detail(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &TogglePause, _, cx| {
                this.focus.update(cx, |focus, cx| focus.toggle_pause_or_start(cx));
            }))
            .on_action(cx.listener(|this, _: &StartStop, window, cx| {
                this.focus.update(cx, |focus, cx| focus.start_or_end(window, cx));
            }))
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .child(sections)
            .children(banner)
            .when(shows_tabs, |el| el.child(self.render_tabs(cx)))
            .when(compact, |el| el.children(self.render_notices_sheet(cx)))
            .when_some(self.search.clone(), |el, search| {
                let entry = ui::motion::ease(ui::motion::enter("search-scrim", ui::motion::FAST, window, cx));
                let scrim_opacity = (if theme.is_dark() { 0.50 } else { 0.35 }) * (0.25 + 0.75 * entry);
                el.child(
                    div()
                        .id("search-modal-backdrop")
                        .debug_selector(|| "search-modal-backdrop".to_owned())
                        .absolute()
                        .inset_0()
                        .map(|el| {
                            if compact {
                                el.bg(theme.colors().background).pt(covered_top).pb(adaptive::covered_bottom(window))
                            } else {
                                el.pt(px(120.)).px_4()
                            }
                        })
                        .flex()
                        .items_start()
                        .justify_center()
                        .when(!compact, |el| el.bg(gpui::black().opacity(scrim_opacity)))
                        .occlude()
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_search(window, cx);
                            }),
                        )
                        .on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_search(window, cx);
                            }),
                        )
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .when(!compact, |el| el.child(ui::motion::scrim(scrim_opacity)))
                        .child(search),
                )
            });
        let shell = cx.entity().downgrade();
        let swipe_back = compact.then(|| {
            ui::on_swipe("swipe-back".into(), ui::Swipe::Back, window, cx, move |window, cx| {
                shell.update(cx, |shell, cx| shell.close_or_go_back(window, cx)).ok();
            })
        });
        v_flex()
            .relative()
            .size_full()
            .child(touch::track_input(window, cx))
            .on_action(cx.listener(Self::dismiss_transient))
            .on_drag_move(cx.listener(Self::move_rail_drag))
            .capture_any_mouse_up(cx.listener(Self::finish_rail_drag_up))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(Self::finish_rail_drag_up))
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .child(content)
            .children(desktop_common::celebration::overlay(window, cx))
            .children(self.render_active_alerts(window, cx))
            .children(swipe_back)
            .child(ui::motion::PanelExits)
            // A ring under a finger held long enough: lifting it opens the context menu.
            .when_some(touch::held(), |el, at| {
                let accent = theme.colors().accent;
                el.child(
                    div()
                        .absolute()
                        .left(at.x - px(24.))
                        .top(at.y - px(24.))
                        .size(px(48.))
                        .rounded_full()
                        .border_2()
                        .border_color(accent)
                        .bg(accent.opacity(0.15)),
                )
            })
    }
}
