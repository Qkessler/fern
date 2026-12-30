//! The search popover, matched to TickTick's: a field with filter chips, results grouped into
//! tasks, tags and lists, matches highlighted, and "View more" for the full result list.

use std::collections::HashSet;
use std::rc::Rc;

use chrono::Local;
use desktop_common::plugin_bus::{PluginBus, PluginCommandSpec, PluginSearchHit};
use fern_core::search::{DateRange, TagRule, TaskFilter};
use fern_core::{Habit, Id, Kind, List, Priority, Store, Tag, Task, View};
use gpui::{
    Entity, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle, ListAlignment,
    ListState, StyledText, list,
};
use ui::prelude::*;
use ui::{BottomSheet, InputMode, Placement, PopoverAttachment, VerticalScrollbar, WidthClass, popover};

use crate::i18n;
use crate::lists_panel;
use crate::task_rows;
use crate::text_input::{Cancelled, Changed, Mode, Submitted, TextInput};

/// How many tasks the popover lists before "View more".
const TASK_LIMIT: usize = 5;
/// Delay before filtering cached results and querying plugins while the user is actively typing.
const SEARCH_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(40);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    All,
    Tasks,
    Habits,
    Tags,
    Lists,
}

/// The Task filter's dropdowns, as the original's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Lists,
    Tags,
    Date,
    Priority,
}

#[derive(Clone)]
pub enum SearchEvent {
    OpenTask(Id),
    OpenHabit(Id),
    OpenView(View),
    CreateTask(String),
    RunPluginCommand {
        plugin_id: String,
        command_id: String,
        arg: Option<String>,
    },
    Dismissed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchGroup {
    Tasks,
    Habits,
    Tags,
    Lists,
    PinnedProjects,
    RecentProjects,
    PluginCommands,
    Plugins,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchRow {
    Heading(SearchGroup),
    Task { idx: usize, selectable_idx: usize },
    ViewMore,
    Habit { idx: usize, selectable_idx: usize },
    Tag { idx: usize, selectable_idx: usize },
    List { idx: usize, selectable_idx: usize },
    PluginCommand { idx: usize, selectable_idx: usize },
    PluginHit { idx: usize, selectable_idx: Option<usize> },
}

impl SearchRow {
    fn selectable_idx(self) -> Option<usize> {
        match self {
            Self::Task { selectable_idx, .. }
            | Self::Habit { selectable_idx, .. }
            | Self::Tag { selectable_idx, .. }
            | Self::List { selectable_idx, .. }
            | Self::PluginCommand { selectable_idx, .. } => Some(selectable_idx),
            Self::PluginHit { selectable_idx, .. } => selectable_idx,
            Self::Heading(_) | Self::ViewMore => None,
        }
    }
}

pub struct SearchModal {
    store: Rc<Store>,
    input: Entity<TextInput>,
    /// Has the focus while a finger picks from a dropdown, so that no field asks for the keyboard.
    panel_focus: FocusHandle,
    filter: Filter,
    tasks: Vec<Task>,
    habits: Vec<Habit>,
    tags: Vec<Tag>,
    lists: Vec<List>,
    pinned_count: usize,
    plugin_commands: Vec<PluginCommandSpec>,
    plugin_hits: Vec<PluginSearchHit>,
    last_plugin_query: String,
    pending_complete: HashSet<Id>,
    load_error: Option<String>,
    all_tasks: Vec<Task>,
    all_habits: Vec<Habit>,
    all_lists: Vec<List>,
    archived_list_ids: HashSet<Id>,
    all_tags: Vec<Tag>,
    results_rows: Vec<SearchRow>,
    results_list_state: ListState,
    search_task: Option<gpui::Task<()>>,
    pending_search: bool,
    /// The Task filter's choices, the open dropdown, and the choices being made in it (applied
    /// with OK, as the original's), with the Custom dates' fields.
    task_filter: TaskFilter,
    menu: Option<Menu>,
    draft: TaskFilter,
    custom_from: Entity<TextInput>,
    custom_until: Entity<TextInput>,
    custom_open: bool,
    /// Index of the keyboard-highlighted row across visible results.
    selected: usize,
}

impl EventEmitter<SearchEvent> for SearchModal {}

impl Focusable for SearchModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl SearchModal {
    pub fn clear_plugin_search_hits(cx: &mut App) {
        if cx
            .try_global::<PluginBus>()
            .is_some_and(|bus| !bus.search_hits.is_empty())
        {
            PluginBus::update(cx, |bus| bus.search_hits.clear());
        }
    }

    pub fn new(store: Rc<Store>, cx: &mut Context<Self>) -> Self {
        Self::clear_plugin_search_hits(cx);
        let strings = i18n::t(cx);
        let input = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.search_placeholder, cx));
        cx.subscribe(&input, |this, _, _: &Changed, cx| this.schedule_refresh(cx)).detach();
        cx.subscribe(&input, |this, _, _: &Cancelled, cx| {
            this.emit_close(SearchEvent::Dismissed, cx);
        })
        .detach();
        cx.subscribe(&input, |this, _, _: &Submitted, cx| this.open_selected(cx)).detach();
        cx.observe_global::<desktop_common::data_version::DataVersion>(|this, cx| {
            if desktop_common::data_version::changed_elsewhere(cx.entity_id(), cx) {
                this.reload_cache();
                this.refresh(cx);
            }
        })
        .detach();
        cx.observe_global::<PluginBus>(|this, cx| {
            this.sync_plugin_results(cx);
        })
        .detach();
        let custom_from = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.range_from, cx));
        let custom_until = cx.new(|cx| TextInput::new(Mode::SingleLine, strings.range_until, cx));
        let mut modal = Self {
            store,
            input,
            panel_focus: cx.focus_handle(),
            filter: Filter::All,
            tasks: Vec::new(),
            habits: Vec::new(),
            tags: Vec::new(),
            lists: Vec::new(),
            pinned_count: 0,
            plugin_commands: Vec::new(),
            plugin_hits: Vec::new(),
            last_plugin_query: String::new(),
            pending_complete: HashSet::new(),
            load_error: None,
            all_tasks: Vec::new(),
            all_habits: Vec::new(),
            all_lists: Vec::new(),
            archived_list_ids: HashSet::new(),
            all_tags: Vec::new(),
            results_rows: Vec::new(),
            results_list_state: ListState::new(0, ListAlignment::Top, px(200.)),
            search_task: None,
            pending_search: false,
            task_filter: TaskFilter::default(),
            menu: None,
            draft: TaskFilter::default(),
            custom_from,
            custom_until,
            custom_open: false,
            selected: 0,
        };
        modal.reload_cache();
        modal.load_project_shortcuts();
        modal.rebuild_results_rows(false);
        modal
    }

    fn emit_close(&mut self, event: SearchEvent, cx: &mut Context<Self>) {
        self.search_task = None;
        self.last_plugin_query.clear();
        self.plugin_hits.clear();
        Self::clear_plugin_search_hits(cx);
        cx.emit(event);
    }

    #[cfg(debug_assertions)]
    pub fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        let query = query.to_owned();
        self.input.update(cx, |input, cx| input.set_text(query, cx));
        self.refresh(cx);
    }

    fn query(&self, cx: &App) -> String {
        self.input.read(cx).text().trim().to_owned()
    }

    fn schedule_refresh(&mut self, cx: &mut Context<Self>) {
        if self.query(cx).is_empty() {
            self.pending_search = false;
            self.refresh(cx);
            return;
        }
        self.pending_search = true;
        self.search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DEBOUNCE).await;
            this.update(cx, |this, cx| this.refresh(cx)).ok();
        }));
    }

    fn reload_cache(&mut self) {
        use desktop_common::task_snapshot::{TaskSnapshot, report_error};
        match self.store.read_snapshot(|store| Ok((TaskSnapshot::load(store)?, store.habits()?))) {
            Ok((snapshot, habits)) => {
                self.archived_list_ids = fern_core::ListTree::build(&snapshot.lists).effectively_archived_ids();
                self.all_tasks = snapshot.tasks;
                self.all_lists = snapshot.lists;
                self.all_tags = snapshot.tags;
                self.all_habits = habits;
                self.load_error = None;
            }
            Err(err) => self.load_error = Some(report_error("search_modal", &err)),
        }
    }

    fn load_project_shortcuts(&mut self) {
        self.pinned_count = 0;
        self.lists.clear();
        if !self.shows(Filter::Lists) || self.load_error.is_some() {
            return;
        }
        let Ok(tabs) = crate::project_tabs::ProjectTabs::load(&self.store) else { return };
        let (pins, recent) = tabs.visible(&self.all_lists, &self.archived_list_ids);
        self.pinned_count = pins.len();
        if pins.is_empty() && recent.is_empty() {
            return;
        }
        let tree = fern_core::ListTree::build(&self.all_lists);
        self.lists = pins.into_iter().chain(recent).filter_map(|id| {
            // Use the full path in this result copy so identical subproject names
            // can be distinguished before pressing Enter.
            let mut result = tree.get(id)?.clone();
            result.name = tree.path_label(id, " / ");
            Some(result)
        }).collect();
    }

    fn retry_read(&mut self, cx: &mut Context<Self>) {
        self.reload_cache();
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.search_task = None;
        self.pending_search = false;
        let query = self.query(cx);
        if query.is_empty() {
            self.tasks.clear();
            self.habits.clear();
            self.tags.clear();
            self.load_project_shortcuts();
        } else {
            let today = Local::now().date_naive();
            self.tasks = self
                .store
                .tasks_in_from(self.all_tasks.clone(), &View::Search(query.clone()), today)
                .unwrap_or_default();
            if self.filter == Filter::Tasks {
                let week_start = crate::calendar::week_start(cx);
                let list_tree = fern_core::ListTree::build(&self.all_lists);
                self.tasks
                    .retain(|task| self.task_filter.matches_with_lists(task, today, week_start, Some(&list_tree)));
            }
            let matches = |name: &str| !task_rows::match_ranges(name, &query).is_empty();
            self.habits = self
                .all_habits
                .iter()
                .filter(|h| matches(&h.name))
                .cloned()
                .collect();
            self.tags = self
                .all_tags
                .iter()
                .filter(|t| matches(&t.name))
                .cloned()
                .collect();
            self.lists = self
                .all_lists
                .iter()
                .filter(|l| matches(&l.name))
                .cloned()
                .collect();
        }
        self.selected = 0;
        self.results_list_state.scroll_to_reveal_item(0);
        if self.filter != Filter::All || query.is_empty() {
            self.last_plugin_query.clear();
            self.plugin_hits.clear();
            Self::clear_plugin_search_hits(cx);
            self.sync_plugin_results(cx);
        } else if query != self.last_plugin_query {
            self.last_plugin_query = query.clone();
            self.plugin_hits.clear();
            Self::clear_plugin_search_hits(cx);
            self.sync_plugin_results(cx);
            desktop_common::plugin_bus::dispatch_plugin_search(query, cx);
        } else {
            self.sync_plugin_results(cx);
        }
    }

    fn sync_plugin_results(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        if self.filter != Filter::All || query.is_empty() {
            self.plugin_commands.clear();
            self.plugin_hits.clear();
        } else if let Some(bus) = cx.try_global::<PluginBus>() {
            self.plugin_commands = bus
                .commands
                .iter()
                .filter(|cmd| {
                    !task_rows::match_ranges(&cmd.title, &query).is_empty()
                        || !task_rows::match_ranges(&cmd.plugin_name, &query).is_empty()
                })
                .cloned()
                .collect();
            self.plugin_hits = bus.search_hits.clone();
        } else {
            self.plugin_commands.clear();
            self.plugin_hits.clear();
        }
        let count = self.visible_events().len();
        if count == 0 {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(count - 1);
        }
        self.rebuild_results_rows(!query.is_empty());
        cx.notify();
    }

    fn rebuild_results_rows(&mut self, has_query: bool) {
        self.results_rows.clear();
        if !has_query && self.lists.is_empty() {
            self.results_list_state.reset(0);
            return;
        }
        let mut selectable = 0usize;
        if self.shows(Filter::Tasks) && !self.tasks.is_empty() {
            self.results_rows.push(SearchRow::Heading(SearchGroup::Tasks));
            for idx in 0..self.tasks.len().min(TASK_LIMIT) {
                self.results_rows.push(SearchRow::Task {
                    idx,
                    selectable_idx: selectable,
                });
                selectable += 1;
            }
            if self.tasks.len() > TASK_LIMIT {
                self.results_rows.push(SearchRow::ViewMore);
            }
        }
        if self.shows(Filter::Habits) && !self.habits.is_empty() {
            self.results_rows.push(SearchRow::Heading(SearchGroup::Habits));
            for idx in 0..self.habits.len() {
                self.results_rows.push(SearchRow::Habit {
                    idx,
                    selectable_idx: selectable,
                });
                selectable += 1;
            }
        }
        if self.shows(Filter::Tags) && !self.tags.is_empty() {
            self.results_rows.push(SearchRow::Heading(SearchGroup::Tags));
            for idx in 0..self.tags.len() {
                self.results_rows.push(SearchRow::Tag {
                    idx,
                    selectable_idx: selectable,
                });
                selectable += 1;
            }
        }
        if self.shows(Filter::Lists) && !self.lists.is_empty() {
            for idx in 0..self.lists.len() {
                if !has_query && idx == self.pinned_count {
                    self.results_rows.push(SearchRow::Heading(SearchGroup::RecentProjects));
                } else if idx == 0 {
                    self.results_rows.push(SearchRow::Heading(if has_query {
                        SearchGroup::Lists
                    } else {
                        SearchGroup::PinnedProjects
                    }));
                }
                self.results_rows.push(SearchRow::List {
                    idx,
                    selectable_idx: selectable,
                });
                selectable += 1;
            }
        }
        if self.filter == Filter::All && !self.plugin_commands.is_empty() {
            self.results_rows
                .push(SearchRow::Heading(SearchGroup::PluginCommands));
            for idx in 0..self.plugin_commands.len() {
                self.results_rows.push(SearchRow::PluginCommand {
                    idx,
                    selectable_idx: selectable,
                });
                selectable += 1;
            }
        }
        if self.filter == Filter::All && !self.plugin_hits.is_empty() {
            self.results_rows.push(SearchRow::Heading(SearchGroup::Plugins));
            for (idx, hit) in self.plugin_hits.iter().enumerate() {
                let selectable_idx = if Self::plugin_hit_event(hit).is_some() {
                    let s = selectable;
                    selectable += 1;
                    Some(s)
                } else {
                    None
                };
                self.results_rows
                    .push(SearchRow::PluginHit { idx, selectable_idx });
            }
        }
        self.results_list_state.reset(self.results_rows.len());
    }

    fn plugin_hit_event(hit: &PluginSearchHit) -> Option<SearchEvent> {
        if let Some(task_id) = hit.task_id {
            Some(SearchEvent::OpenTask(task_id))
        } else {
            hit.command_id.as_ref().map(|command_id| SearchEvent::RunPluginCommand {
                plugin_id: hit.plugin_id.clone(),
                command_id: command_id.clone(),
                arg: hit.command_arg.clone(),
            })
        }
    }

    fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.menu = None;
        self.task_filter = TaskFilter::default();
        self.refresh(cx);
    }

    /// Closes the open dropdown. False when there is none, and the search itself may close.
    pub fn dismiss_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let dismissed = self.menu.take().is_some();
        if dismissed {
            self.custom_open = false;
            cx.notify();
        }
        dismissed
    }

    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        self.panel_focus.contains_focused(window, cx)
    }

    fn open_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        self.draft = self.task_filter.clone();
        self.custom_open = false;
        cx.notify();
    }

    /// OK in a dropdown, or a Date choice: the choices apply.
    fn apply(&mut self, cx: &mut Context<Self>) {
        self.task_filter = self.draft.clone();
        self.menu = None;
        self.custom_open = false;
        self.refresh(cx);
    }

    /// For the dev state: `search-filter=task[>lists|tags|date|priority]`.
    #[cfg(debug_assertions)]
    pub fn dev_filter(&mut self, spec: &str, cx: &mut Context<Self>) {
        let (filter, menu) = spec.split_once('>').unwrap_or((spec, ""));
        if filter == "task" {
            self.set_filter(Filter::Tasks, cx);
        }
        match menu {
            "lists" => self.open_menu(Menu::Lists, cx),
            "tags" => self.open_menu(Menu::Tags, cx),
            "date" => self.open_menu(Menu::Date, cx),
            "priority" => self.open_menu(Menu::Priority, cx),
            _ => {}
        }
    }

    /// A Date choice's words: "This Week (Oct 12 - Oct 18)", as the original's.
    fn range_label(range: DateRange, strings: &'static crate::i18n::Strings, cx: &App) -> String {
        let today = Local::now().date_naive();
        let short = |date| task_rows::short_date(date, strings);
        let name = match range {
            DateRange::All => strings.all_option,
            DateRange::ThisWeek => strings.this_week,
            DateRange::NextWeek => strings.next_week_range,
            DateRange::LastWeek => strings.last_week,
            DateRange::ThisMonth => strings.this_month,
            DateRange::LastMonth => strings.last_month,
            DateRange::Custom(..) => strings.custom_range,
        };
        match (range, range.days(today, crate::calendar::week_start(cx))) {
            (DateRange::ThisWeek | DateRange::NextWeek | DateRange::LastWeek | DateRange::Custom(..), Some((from, until))) => {
                format!("{name} ({} - {})", short(from), short(until))
            }
            _ => name.to_owned(),
        }
    }

    /// The Task filter's dropdown under its chip: choices with ticks, and Cancel and OK for the
    /// ones that take several (the original's Lists, Tag and Priority); Date applies on a click.
    fn render_menu(&self, menu: Menu, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let strings = i18n::t(cx);
        let touch = InputMode::of(cx).is_touch();
        let label_size = if touch { LabelSize::Default } else { LabelSize::Small };
        let theme = cx.theme().clone();
        let row = |id: SharedString, icon: Option<Icon>, label: SharedString, on: bool| {
            ListItem::new(id)
                .height(px(30.))
                .when_some(icon, |item, icon| item.start_slot(icon.size(IconSize::Small).color(if on { Color::Accent } else { Color::Muted })))
                .child(Label::new(label).size(label_size).color(if on { Color::Accent } else { Color::Default }))
                .when(on, |item| item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent)))
        };
        // A multi-choice: "All" alone, or any of the others.
        fn toggle<T: PartialEq + Clone>(choices: &mut Vec<T>, value: T) {
            match choices.iter().position(|c| *c == value) {
                Some(i) => {
                    choices.remove(i);
                }
                None => choices.push(value),
            }
        }
        let draft = &self.draft;
        let mut items: Vec<AnyElement> = Vec::new();
        let mut buttons = true;
        match menu {
            Menu::Lists => {
                items.push(
                    row("search-lists-all".into(), Some(Icon::new(IconName::Layers)), strings.all_lists.into(), draft.lists.is_empty())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.draft.lists.clear();
                            cx.notify();
                        }))
                        .into_any_element(),
                );
                items.push(
                    row("search-list-inbox".into(), Some(Icon::new(IconName::Inbox)), strings.inbox.into(), draft.lists.contains(&None))
                        .on_click(cx.listener(|this, _, _, cx| {
                            toggle(&mut this.draft.lists, None);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
                for opt in crate::project_picker::active_project_options(&self.all_lists, None) {
                    let list = Some(opt.id);
                    let selected = draft.lists.contains(&list);
                    items.push(
                        ListItem::new(SharedString::from(format!("search-list-{}", opt.id)))
                            .height(px(34.))
                            .child(crate::project_picker::project_option_label(&opt, selected, false, cx))
                            .when(selected, |item| {
                                item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                toggle(&mut this.draft.lists, list);
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
            }
            Menu::Tags => {
                for (rule, label) in [(TagRule::All, strings.all_option), (TagRule::WithTags, strings.with_tags), (TagRule::NoTags, strings.no_tags)] {
                    let on = draft.tags == rule;
                    items.push(
                        row(SharedString::from(format!("search-tags-{label}")), Some(Icon::new(IconName::Tag)), label.into(), on)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.draft.tags = rule.clone();
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                for opt in crate::tag_picker::ordered_tag_options(&self.all_tags, &[], &std::collections::HashSet::new()) {
                    let name = opt.name.clone();
                    let on = matches!(&draft.tags, TagRule::Any(tags) if tags.contains(&name));
                    items.push(
                        ListItem::new(SharedString::from(format!("search-tag-{name}")))
                            .height(px(34.))
                            .child(crate::tag_picker::tag_option_label(&opt, on, false, IconSize::Small, LabelSize::Default, cx))
                            .when(on, |item| item.end_slot(Icon::new(IconName::Check).size(IconSize::Small).color(Color::Accent)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let mut tags = match &this.draft.tags {
                                    TagRule::Any(tags) => tags.clone(),
                                    _ => Vec::new(),
                                };
                                toggle(&mut tags, name.clone());
                                this.draft.tags = if tags.is_empty() { TagRule::All } else { TagRule::Any(tags) };
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
            }
            Menu::Priority => {
                items.push(
                    row("search-priority-all".into(), None, strings.all_option.into(), draft.priorities.is_empty())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.draft.priorities.clear();
                            cx.notify();
                        }))
                        .into_any_element(),
                );
                for (priority, label) in [
                    (Priority::High, strings.priority_high),
                    (Priority::Medium, strings.priority_medium),
                    (Priority::Low, strings.priority_low),
                    (Priority::None, strings.none_option),
                ] {
                    items.push(
                        row(SharedString::from(format!("search-priority-{label}")), None, label.into(), draft.priorities.contains(&priority))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                toggle(&mut this.draft.priorities, priority);
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
            }
            Menu::Date => {
                buttons = self.custom_open;
                let current = self.task_filter.date;
                for range in [DateRange::All, DateRange::ThisWeek, DateRange::NextWeek, DateRange::LastWeek, DateRange::ThisMonth, DateRange::LastMonth] {
                    items.push(
                        row(SharedString::from(format!("search-date-{range:?}")), None, Self::range_label(range, strings, cx).into(), current == range)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.draft.date = range;
                                this.apply(cx);
                            }))
                            .into_any_element(),
                    );
                }
                let custom = matches!(current, DateRange::Custom(..));
                let custom_label = if custom {
                    Self::range_label(current, strings, cx)
                } else {
                    strings.custom_range.to_owned()
                };
                items.push(
                    row("search-date-custom".into(), None, custom_label.into(), custom)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.custom_open = true;
                            if InputMode::of(cx).is_touch() {
                                window.focus(&this.custom_from.focus_handle(cx), cx);
                                desktop_common::touch_keyboard::request(window, cx);
                            }
                            cx.notify();
                        }))
                        .into_any_element(),
                );
                if self.custom_open {
                    let field = |input: Entity<TextInput>| h_flex()
                        .id(("search-date-field", input.entity_id()))
                        .on_click(desktop_common::touch_keyboard::focus_on_click(&input))
                        .h(touch_size(px(28.), cx)).px_2().rounded(px(6.)).bg(theme.colors().element_hover).child(input);
                    items.push(
                        v_flex()
                            .px_2()
                            .gap_1()
                            .child(field(self.custom_from.clone()))
                            .child(field(self.custom_until.clone()))
                            .into_any_element(),
                    );
                }
            }
        }
        popover(cx)
            .id(("search-menu-popover", menu as usize))
            .w(px(if menu == Menu::Date { 250. } else { 210. }))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }))
            .child(
                v_scroll(
                    ("search-menu-items-scroll", menu as usize),
                    v_flex().id(("search-menu-items", menu as usize)).children(items.into_iter().enumerate().map(|(index, item)| {
                        div().test_id(move || format!("search-choice-{index}")).child(item)
                    })),
                )
                // The buttons under the choices stay in the sheet too.
                .max_h(if ui::adaptive::uses_sheets(window, cx) { BottomSheet::content_height(window) - px(64.) } else { px(260.) })
                .compact(),
            )
            .when(buttons, |el| {
                el.child(
                    h_flex()
                        .pt_2()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .test_id(|| "search-menu-cancel".to_owned())
                                .child(
                                    Button::new("search-menu-cancel", strings.cancel)
                                        .variant(ButtonVariant::Secondary)
                                        .size(ButtonSize::Sm)
                                        .full_width()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.menu = None;
                                            this.custom_open = false;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .test_id(|| "search-menu-ok".to_owned())
                                .child(
                                    Button::new("search-menu-ok", strings.ok)
                                        .variant(ButtonVariant::Primary)
                                        .size(ButtonSize::Sm)
                                        .full_width()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if this.menu == Some(Menu::Date) {
                                                let strings = i18n::t(cx);
                                                let today = Local::now().date_naive();
                                                let from = crate::calendar::parse_date(
                                                    this.custom_from.read(cx).text(),
                                                    today,
                                                    strings,
                                                    cx,
                                                );
                                                let until = crate::calendar::parse_date(
                                                    this.custom_until.read(cx).text(),
                                                    today,
                                                    strings,
                                                    cx,
                                                );
                                                if let (Some(from), Some(until)) = (from, until) {
                                                    this.draft.date = DateRange::Custom(from, until);
                                                }
                                            }
                                            this.apply(cx);
                                        })),
                                ),
                        ),
                )
            })
            .into_any_element()
    }

    fn shows(&self, filter: Filter) -> bool {
        self.filter == Filter::All || self.filter == filter
    }

    fn visible_events(&self) -> Vec<SearchEvent> {
        let mut events = Vec::new();
        if self.shows(Filter::Tasks) {
            events.extend(self.tasks.iter().take(TASK_LIMIT).map(|t| SearchEvent::OpenTask(t.id)));
        }
        if self.shows(Filter::Habits) {
            events.extend(self.habits.iter().map(|h| SearchEvent::OpenHabit(h.id)));
        }
        if self.shows(Filter::Tags) {
            events.extend(self.tags.iter().map(|t| SearchEvent::OpenView(View::Tag(t.name.clone()))));
        }
        if self.shows(Filter::Lists) {
            events.extend(self.lists.iter().map(|l| SearchEvent::OpenView(View::List(l.id))));
        }
        if self.filter == Filter::All {
            events.extend(self.plugin_commands.iter().map(|cmd| SearchEvent::RunPluginCommand {
                plugin_id: cmd.plugin_id.clone(),
                command_id: cmd.command_id.clone(),
                arg: None,
            }));
            events.extend(self.plugin_hits.iter().filter_map(Self::plugin_hit_event));
        }
        events
    }

    fn selected_row_index(&self) -> Option<usize> {
        self.results_rows
            .iter()
            .position(|row| row.selectable_idx() == Some(self.selected))
    }

    fn scroll_selected_into_view(&self) {
        let Some(row_ix) = self.selected_row_index() else {
            return;
        };
        self.results_list_state
            .scroll_to_reveal_item(if self.selected == 0 { 0 } else { row_ix });
    }

    fn move_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.visible_events().len();
        if count == 0 {
            self.selected = 0;
            return;
        }
        let next = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
        if self.selected != next {
            self.selected = next;
            self.scroll_selected_into_view();
            cx.notify();
        }
    }

    fn is_task_read_only(&self, task: &Task) -> bool {
        task.is_deleted() || task.list_id.is_some_and(|id| self.archived_list_ids.contains(&id))
    }

    fn finish_complete_task(
        store: &Store,
        task: &Task,
        entity_id: gpui::EntityId,
        cx: &mut App,
    ) -> bool {
        if let Err(err) = desktop_common::undo::complete(store, task) {
            desktop_common::logging::log_error("search_modal", format!("failed to toggle task from search: {err:#}"));
            return false;
        }
        desktop_common::completion_mark::record(task.id, cx);
        desktop_common::sound::play_complete(cx);
        desktop_common::data_version::data_changed(entity_id, cx);
        true
    }

    fn toggle_task_completion(&mut self, task: &Task, cx: &mut Context<Self>) {
        if self.is_task_read_only(task) {
            return;
        }
        let done = task.is_completed();
        let wont_do = task.is_wont_do();
        let completing = !done && !wont_do;
        if completing {
            if !self.pending_complete.insert(task.id) {
                return;
            }
            let has_hooks = desktop_common::plugin_bus::PluginHooksGlobal::global(cx)
                .is_some_and(|hooks| hooks.is_active());
            if has_hooks {
                let store = self.store.clone();
                let task_snapshot = task.clone();
                let task_id = task.id;
                let entity_id = cx.entity_id();
                let weak = cx.weak_entity();
                desktop_common::plugin_bus::run_checked_completion_hook(
                    self.store.clone(),
                    task,
                    cx,
                    move |allowed, cx| {
                        let _ = weak.update(cx, |this, _| {
                            this.pending_complete.remove(&task_id);
                        });
                        if allowed
                            && Self::finish_complete_task(&store, &task_snapshot, entity_id, cx)
                        {
                            let _ = weak.update(cx, |this, cx| {
                                this.reload_cache();
                                this.refresh(cx);
                            });
                        }
                    },
                );
                return;
            }
            self.pending_complete.remove(&task.id);
            if Self::finish_complete_task(&self.store, task, cx.entity_id(), cx) {
                self.reload_cache();
                self.refresh(cx);
            }
            return;
        }
        let result = if wont_do {
            self.store.set_wont_do(task.id, false)
        } else {
            self.store.set_completed(task.id, false)
        };
        if let Err(err) = result {
            desktop_common::logging::log_error("search_modal", format!("failed to toggle task from search: {err:#}"));
            return;
        }
        desktop_common::data_version::data_changed(cx.entity_id(), cx);
        self.reload_cache();
        self.refresh(cx);
    }

    fn open_selected(&mut self, cx: &mut Context<Self>) {
        // Enter just after typing must not open a stale shortcut while search is debounced.
        if self.pending_search {
            self.refresh(cx);
        }
        let mut events = self.visible_events();
        if events.is_empty() {
            if self.load_error.is_some() {
                self.retry_read(cx);
                return;
            }
            let query = self.query(cx);
            if !query.is_empty() {
                self.emit_close(SearchEvent::CreateTask(query), cx);
            }
            return;
        }
        let index = self.selected.min(events.len() - 1);
        self.emit_close(events.swap_remove(index), cx);
    }

    fn render_result_row(
        &self,
        row: SearchRow,
        query: &str,
        today: chrono::NaiveDate,
        list_names: &std::collections::HashMap<Id, &str>,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let touch = InputMode::of(cx).is_touch();
        // The first result is only marked for the Enter key.
        let selected_index = if touch && self.selected == 0 { usize::MAX } else { self.selected };
        let (text_size, line_height) = if touch { (px(15.), px(20.)) } else { (px(13.), px(17.)) };

        match row {
            SearchRow::Heading(group) => {
                let title = match group {
                    SearchGroup::Tasks => strings.group_tasks,
                    SearchGroup::Habits => strings.section_habits,
                    SearchGroup::Tags => strings.tags,
                    SearchGroup::Lists => strings.lists,
                    SearchGroup::PinnedProjects => strings.group_pinned,
                    SearchGroup::RecentProjects => strings.recent_projects,
                    SearchGroup::PluginCommands => strings.plugins_commands,
                    SearchGroup::Plugins => strings.plugins,
                };
                Self::group_heading(title).into_any_element()
            }
            SearchRow::Task { idx, selectable_idx } => {
                let Some(task) = self.tasks.get(idx) else {
                    return div().into_any_element();
                };
                let is_selected = selectable_idx == selected_index;
                let id = task.id;
                let list_label = task
                    .list_id
                    .and_then(|id| list_names.get(&id).copied())
                    .map_or(SharedString::new_static(strings.inbox), |name| SharedString::from(name.to_owned()));
                let due = task_rows::task_row_due_label(task, today, strings, false, cx);
                let deadline = task_rows::deadline_badge_with(task, today, false, task.is_closed(), strings);
                let horizon = crate::calendar::horizons_enabled(cx)
                    .then(|| task_rows::horizon_badge(task, today, strings))
                    .flatten();
                let title_matches = !task_rows::match_ranges(&task.title, query).is_empty();
                let note = (!title_matches)
                    .then(|| task_rows::snippet(&task.notes, query, 30))
                    .flatten()
                    .map(|snippet| Self::strip_markdown_inline(&snippet));
                let location_match = task
                    .location
                    .as_deref()
                    .map(str::trim)
                    .filter(|loc| !loc.is_empty() && !task_rows::match_ranges(loc, query).is_empty())
                    .map(str::to_owned);
                let marker = if task.kind == Kind::Note {
                                Icon::new(IconName::FileText).size(IconSize::Small).color(Color::Muted).into_any_element()
                            } else {
                                let done = task.is_completed();
                                let wont_do = task.is_wont_do();
                                let read_only = self.is_task_read_only(task);
                                let task_snapshot = task.clone();
                                Checkbox::new(SharedString::from(format!("search-checkbox-{id}")))
                                    .size(if touch { px(18.) } else { px(14.) })
                                    .toggle_state(done)
                                    .in_progress(task.is_in_progress())
                                    .dismissed(wont_do)
                                    .tint(task_rows::priority_color(task.priority, &theme))
                                    .when(!read_only, |cb| {
                                        cb.on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_task_completion(&task_snapshot, cx);
                                        }))
                                    })
                                    .into_any_element()
                            };
                let title = 
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(text_size)
                                    .line_height(line_height)
                                    .when(task.is_completed(), |el| el.text_color(theme.colors().text_muted).line_through())
                                    .child(self.highlighted(&task.title, query, cx));
                let details = |row: ui::HorizontalStack| {
                    row.when_some(due, |el, (label, overdue)| {
                                el.child(
                                    Label::new(label)
                                        .size(LabelSize::XSmall)
                                        .color(if overdue && !task.is_completed() { Color::Error } else { Color::Accent }),
                                )
                            })
                            .when_some(horizon, |el, (label, past)| {
                                let (fg, bg, border) =
                                    task_rows::horizon_badge_style(past, task.is_closed(), &theme);
                                el.child(
                                    div()
                                        .flex_none()
                                        .px(px(6.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(bg)
                                        .border_1()
                                        .border_color(border)
                                        .child(
                                            Label::new(label)
                                                .size(LabelSize::XSmall)
                                                .color(Color::Custom(fg)),
                                        ),
                                )
                            })
                            .when_some(deadline, |el, (label, tone, _)| {
                                let color = match tone {
                                    task_rows::DeadlineTone::Error => Color::Error,
                                    task_rows::DeadlineTone::Warning => Color::Warning,
                                    task_rows::DeadlineTone::Muted => Color::Muted,
                                };
                                el.child(
                                    h_flex()
                                        .flex_none()
                                        .gap_0p5()
                                        .child(Icon::new(IconName::Target).size(IconSize::XSmall).color(color))
                                        .child(Label::new(label).size(LabelSize::XSmall).color(color)),
                                )
                            })
                            .child(div().min_w_0().child(Label::new(list_label).size(LabelSize::XSmall).color(Color::Muted).truncate()))
                };
                let indent = if touch { px(26.) } else { px(22.) };
                v_flex()
                    .id(SharedString::from(format!("search-task-{id}")))
                    .test_id(move || format!("search-task-{id}"))
                    .when(touch, |el| el.min_h(ui::adaptive::TOUCH_TARGET).justify_center().gap_0p5())
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(is_selected, |el| el.bg(theme.colors().ghost_element_selected))
                    .hover(|s| s.bg(theme.colors().ghost_element_hover))
                    .map(|el| {
                        if compact {
                            // The title gets the whole width, and what belongs to it a line of its own.
                            el.child(h_flex().w_full().items_start().gap_2().child(marker).child(title.line_clamp(2)))
                                .child(details(h_flex().w_full().min_w_0().pl(indent).gap_2()))
                        } else {
                            el.child(details(h_flex().w_full().h(px(24.)).gap_2().child(marker).child(title.truncate())))
                        }
                    })
                    .when_some(note, |el, note| {
                        el.child(
                            div()
                                .pl(indent)
                                .truncate()
                                .text_size(px(12.))
                                .line_height(px(15.))
                                .text_color(theme.colors().text_muted)
                                .child(self.highlighted(&note, query, cx)),
                        )
                    })
                    .when_some(location_match, |el, loc| {
                        el.child(
                            h_flex()
                                .pl(indent)
                                .gap_1()
                                .child(Icon::new(IconName::MapPin).size(IconSize::XSmall).color(Color::Muted))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(12.))
                                        .line_height(px(15.))
                                        .text_color(theme.colors().text_muted)
                                        .child(self.highlighted(&loc, query, cx)),
                                ),
                        )
                    })
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchEvent::OpenTask(id))))
                    .into_any_element()
            }
            SearchRow::ViewMore => div()
                .id("search-view-more")
                .px_2()
                .py_1()
                .test_id(|| "search-view-more".to_owned())
                .when(touch, |el| el.h(ui::adaptive::TOUCH_TARGET).flex().items_center())
                .rounded(px(4.))
                .hover(|s| s.bg(theme.colors().element_hover))
                .cursor_pointer()
                .child(Label::new(strings.view_more).size(LabelSize::Small).color(Color::Accent))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let query = this.query(cx);
                    cx.emit(SearchEvent::OpenView(View::Search(query)))
                }))
                .into_any_element(),
            SearchRow::Habit { idx, selectable_idx } => {
                let Some(habit) = self.habits.get(idx) else {
                    return div().into_any_element();
                };
                let is_selected = selectable_idx == selected_index;
                let id = habit.id;
                ListItem::new(SharedString::from(format!("search-habit-{id}")))
                    .height(px(30.))
                    .toggle_state(is_selected)
                    .start_slot(desktop_common::habit_helpers::avatar(habit, px(18.), cx))
                    .child(div().text_size(text_size).line_height(line_height).child(self.highlighted(&habit.name, query, cx)))
                    .when(habit.archived, |item| {
                        item.end_slot(Label::new(strings.habit_archived).size(LabelSize::XSmall).color(Color::Muted))
                    })
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchEvent::OpenHabit(id))))
                    .into_any_element()
            }
            SearchRow::Tag { idx, selectable_idx } => {
                let Some(t) = self.tags.get(idx) else {
                    return div().into_any_element();
                };
                let is_selected = selectable_idx == selected_index;
                let view = View::Tag(t.name.clone());
                ListItem::new(SharedString::from(format!("search-tag-{}", t.name)))
                    .height(px(30.))
                    .toggle_state(is_selected)
                    .start_slot(Icon::new(IconName::Tag).color(lists_panel::color(t.color.as_deref(), cx)))
                    .child(div().text_size(text_size).line_height(line_height).child(self.highlighted(&t.name, query, cx)))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchEvent::OpenView(view.clone()))))
                    .into_any_element()
            }
            SearchRow::List { idx, selectable_idx } => {
                let Some(l) = self.lists.get(idx) else {
                    return div().into_any_element();
                };
                let is_selected = selectable_idx == selected_index;
                let view = View::List(l.id);
                let start: AnyElement = match l.icon.as_deref().filter(|s| !s.is_empty()) {
                    Some(emoji) => div().w(px(16.)).flex().justify_center().text_size(px(13.)).child(emoji.to_owned()).into_any_element(),
                    None => {
                        let icon = if l.kind == Kind::Note { IconName::FileText } else { IconName::List };
                        Icon::new(icon).color(lists_panel::color(l.color.as_deref(), cx)).into_any_element()
                    }
                };
                ListItem::new(SharedString::from(format!("search-list-result-{}", l.id)))
                    .height(px(30.))
                    .toggle_state(is_selected)
                    .start_slot(start)
                    .child(div().min_w_0().truncate().text_size(text_size).line_height(line_height).child(self.highlighted(&l.name, query, cx)))
                    .when(l.archived, |item| {
                        item.end_slot(Label::new(strings.habit_archived).size(LabelSize::XSmall).color(Color::Muted))
                    })
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchEvent::OpenView(view.clone()))))
                    .into_any_element()
            }
            SearchRow::PluginCommand { idx, selectable_idx } => {
                let Some(cmd) = self.plugin_commands.get(idx) else {
                    return div().into_any_element();
                };
                let is_selected = selectable_idx == selected_index;
                let plugin_id = cmd.plugin_id.clone();
                let command_id = cmd.command_id.clone();
                ListItem::new(SharedString::from(format!(
                    "search-plugin-cmd-{}-{}",
                    cmd.plugin_id, cmd.command_id
                )))
                .height(px(30.))
                .toggle_state(is_selected)
                .start_slot(Icon::new(IconName::Code).color(Color::Accent))
                .child(div().text_size(text_size).line_height(line_height).child(self.highlighted(&cmd.title, query, cx)))
                .end_slot(Label::new(cmd.plugin_name.clone()).size(LabelSize::XSmall).color(Color::Muted))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(SearchEvent::RunPluginCommand {
                        plugin_id: plugin_id.clone(),
                        command_id: command_id.clone(),
                        arg: None,
                    });
                }))
                .into_any_element()
            }
            SearchRow::PluginHit { idx, selectable_idx } => {
                let Some(hit) = self.plugin_hits.get(idx) else {
                    return div().into_any_element();
                };
                let event = Self::plugin_hit_event(hit);
                let is_selected = selectable_idx.is_some_and(|s| s == selected_index);
                let mut item = ListItem::new(SharedString::from(format!(
                    "search-plugin-hit-{}-{idx}",
                    hit.plugin_id
                )))
                .height(px(30.))
                .toggle_state(is_selected)
                .start_slot(Icon::new(IconName::Zap).color(Color::Muted))
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_size(text_size).line_height(line_height).child(self.highlighted(&hit.title, query, cx)))
                        .when_some(hit.subtitle.clone(), |el, sub| {
                            el.child(Label::new(sub).size(LabelSize::XSmall).color(Color::Muted).truncate())
                        }),
                );
                if let Some(badge) = hit.badge.clone() {
                    item = item.end_slot(Label::new(badge).size(LabelSize::XSmall).color(Color::Muted));
                }
                if let Some(ev) = event {
                    item = item.on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ev.clone());
                    }));
                }
                item.into_any_element()
            }
        }
    }

    fn highlighted(&self, text: &str, query: &str, cx: &App) -> StyledText {
        let highlight = HighlightStyle {
            color: Some(cx.theme().colors().text_accent),
            font_weight: Some(FontWeight::SEMIBOLD),
            background_color: Some(cx.theme().colors().accent.opacity(0.18)),
            ..Default::default()
        };
        StyledText::new(text.to_owned())
            .with_highlights(task_rows::match_ranges(text, query).into_iter().map(|range| (range, highlight)))
    }

    fn strip_markdown_inline(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while !rest.is_empty() {
            if let Some(after) = rest
                .strip_prefix("**")
                .or_else(|| rest.strip_prefix("__"))
                .or_else(|| rest.strip_prefix("~~"))
                .or_else(|| rest.strip_prefix('`'))
            {
                rest = after;
            } else if let Some(ch) = rest.chars().next() {
                out.push(ch);
                rest = &rest[ch.len_utf8()..];
            }
        }
        out
    }

    fn group_heading(label: &'static str) -> impl IntoElement {
        div().px_2().pt_2().pb_1().child(Label::new(label).size(LabelSize::Small).weight(FontWeight::SEMIBOLD))
    }

    fn create_task_button_label(add_task: &str, query: &str, max_query_chars: usize) -> (String, bool) {
        // `ui::Button` renders a non-truncating `Label` with `whitespace_nowrap`, so keep the
        // displayed query bounded inside the modal while emitting the full query on click.
        let mut chars = query.chars();
        let prefix: String = chars.by_ref().take(max_query_chars).collect();
        if chars.next().is_some() {
            (format!("{add_task}: \"{prefix}…\""), true)
        } else {
            (format!("{add_task}: \"{query}\""), false)
        }
    }
}

impl Render for SearchModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let query = self.query(cx);
        let has_query = !query.is_empty();
        let compact = WidthClass::of(window) == WidthClass::Compact;
        let touch = InputMode::of(cx).is_touch();
        let (pill_height, pill_text) = if touch { (px(34.), LabelSize::Default) } else { (px(24.), LabelSize::Small) };

        // The original's chips: bordered pills; the chosen one tinted with an × that clears it.
        let chip = |filter: Filter, label: &'static str, cx: &mut Context<Self>| {
            let selected = self.filter == filter;
            let pill = h_flex()
                .h(pill_height)
                .px(if touch { px(10.) } else { px(8.) })
                .gap_1()
                .rounded(px(6.))
                .border_1()
                .when(selected, |el| el.bg(theme.colors().accent.opacity(0.15)).border_color(theme.colors().accent.opacity(0.3)))
                .when(!selected, |el| el.border_color(theme.colors().border))
                .when(selected && filter == Filter::Tasks, |el| el.child(Icon::new(IconName::SquareCheck).size(IconSize::XSmall).color(Color::Accent)))
                .child(Label::new(label).size(pill_text).color(if selected { Color::Accent } else { Color::Default }))
                .when(selected, |el| el.child(Icon::new(IconName::X).size(IconSize::XSmall).color(Color::Accent)));
            h_flex()
                .id(label)
                .test_id(move || format!("search-filter-{filter:?}").to_lowercase())
                .flex_none()
                .h(touch_size(px(24.), cx))
                .cursor_pointer()
                .child(pill)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = if this.filter == filter { Filter::All } else { filter };
                    this.set_filter(next, cx)
                }))
        };
        // With Task chosen, the original's Lists, Tag, Date and Priority dropdowns follow it.
        let dropdown = |menu: Menu, label: SharedString, active: bool, cx: &mut Context<Self>| {
            let open = self.menu == Some(menu);
            div()
                .relative()
                .flex_none()
                .child(
                    h_flex()
                        .id(SharedString::from(format!("search-dropdown-{menu:?}")))
                        .test_id(move || format!("search-dropdown-{menu:?}").to_lowercase())
                        .h(touch_size(px(24.), cx))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if InputMode::of(cx).is_touch() {
                                // Makes room for the choices, which would share the screen with the keyboard.
                                window.focus(&this.panel_focus, cx);
                                desktop_common::touch_keyboard::dismiss(window, cx);
                            }
                            this.open_menu(menu, cx)
                        }))
                        .child(h_flex()
                        .h(pill_height)
                        .px(if touch { px(10.) } else { px(8.) })
                        .gap_1()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if open || active { theme.colors().accent.opacity(0.5) } else { theme.colors().border })
                        .child(Label::new(label).size(pill_text).color(if active { Color::Accent } else { Color::Default }))
                        .child(Icon::new(IconName::ChevronDown).size(IconSize::XSmall).color(Color::Muted))),
                )
                .when(open && !compact, |el| el.child(PopoverAttachment::new(Placement::BelowLeft, self.render_menu(menu, window, cx))))
        };
        let task_dropdowns: Vec<AnyElement> = if self.filter == Filter::Tasks {
            let f = &self.task_filter;
            let date_label: SharedString = if f.date == DateRange::All { strings.filter_date.into() } else { Self::range_label(f.date, strings, cx).into() };
            vec![
                dropdown(Menu::Lists, strings.lists.into(), !f.lists.is_empty(), cx).into_any_element(),
                dropdown(Menu::Tags, strings.search_filter_tag.into(), f.tags != TagRule::All, cx).into_any_element(),
                dropdown(Menu::Date, date_label, f.date != DateRange::All, cx).into_any_element(),
                dropdown(Menu::Priority, strings.filter_priority.into(), !f.priorities.is_empty(), cx).into_any_element(),
            ]
        } else {
            Vec::new()
        };

        let nothing = has_query && self.load_error.is_none() && !self.pending_search && self.results_rows.is_empty();
        let entrance = ui::motion::ease(ui::motion::enter("search-open", ui::motion::FAST, window, cx));
        let height = (self.results_rows.len() as f32 * 38.).clamp(180., 362.);
        let height = ui::motion::value("results-height", height, ui::motion::NORMAL, window, cx);
        let height = if compact { 0. } else { height };
        let results_body: AnyElement = if !has_query && self.results_rows.is_empty() {
            let hint = match self.filter {
                Filter::All => strings.search_hint,
                Filter::Tasks => strings.search_hint_task,
                Filter::Habits => strings.section_habits,
                Filter::Tags => strings.search_hint_tag,
                Filter::Lists => strings.search_hint_list,
            };
            let icon = match self.filter {
                Filter::Tasks => IconName::SquareCheck,
                Filter::Habits => IconName::FernHabit,
                Filter::Tags => IconName::Tag,
                Filter::Lists => IconName::List,
                Filter::All => IconName::Search,
            };
            v_flex()
                .id("search-results")
                .flex_1()
                .min_h(px(height))
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(icon).size(IconSize::XLarge).color(Color::Muted))
                .child(Label::new(hint).color(Color::Muted))
                .into_any_element()
        } else if nothing {
            let create_query = query;
            let (create_label, truncated) =
                Self::create_task_button_label(strings.add_task, &create_query, if compact { 14 } else { 28 });
            let full_tooltip = truncated
                .then(|| format!("{}: \"{}\"", strings.add_task, create_query));
            v_flex()
                .id("search-results")
                .flex_1()
                .min_h(px(height))
                .items_center()
                .justify_center()
                .gap_3()
                .child(Label::new(strings.nothing_found).color(Color::Muted))
                .child(
                    div()
                        .max_w_full()
                        .rounded(px(6.))
                        .bg(theme.colors().accent.opacity(0.14))
                        .test_id(|| "search-create-task".to_owned())
                        .child(
                            Button::new("search-create-task", create_label)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Md)
                                .icon(IconName::Plus)
                                .when_some(full_tooltip, |btn, tip| {
                                    btn.tooltip(Tooltip::text(tip))
                                })
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(SearchEvent::CreateTask(create_query.clone()));
                                })),
                        ),
                )
                .into_any_element()
        } else {
            let list_query = query;
            let list_today = Local::now().date_naive();
            let rows = self.results_rows.clone();
            div()
                .relative()
                .flex_1()
                .min_h(px(height))
                .w_full()
                .child(
                    list(
                        self.results_list_state.clone(),
                        cx.processor(move |this, ix, _, cx| {
                            let Some(&row) = rows.get(ix) else {
                                return div().into_any_element();
                            };
                            let list_names: std::collections::HashMap<_, _> = this
                                .all_lists
                                .iter()
                                .map(|l| (l.id, l.name.as_str()))
                                .collect();
                            this.render_result_row(row, &list_query, list_today, &list_names, compact, cx)
                        }),
                    )
                    .size_full(),
                )
                .child(VerticalScrollbar::for_list(
                    "search-results-scroll",
                    self.results_list_state.clone(),
                ))
                .into_any_element()
        };

        let panel = v_flex()
            .opacity(0.50 + 0.50 * entrance)
            .id("search-modal-card")
            .track_focus(&self.panel_focus)
            .relative()
            .when(!compact, |el| el.child(ui::motion::panel_edge(0., -4.)))
            .test_id(|| "search-modal-card".to_owned())
            .occlude()
            .p_3()
            .gap_2()
            .map(|el| {
                if compact {
                    el.size_full().bg(theme.colors().background)
                } else {
                    el.w(px(560.))
                        .max_w_full()
                        .max_h(px(520.).min(ui::adaptive::visible_bounds(window).size.height - px(16.)))
                        .rounded(px(10.))
                        .bg(theme.colors().elevated_surface_background)
                        .border_1()
                        .border_color(theme.colors().border)
                        .shadow_lg()
                }
            })
            .text_color(theme.colors().text)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if this.menu.is_some() {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "down" => {
                        this.move_selection(1, cx);
                        cx.stop_propagation();
                    }
                    "up" => {
                        this.move_selection(-1, cx);
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.menu.is_none() {
                    this.emit_close(SearchEvent::Dismissed, cx);
                }
            }))
            .child(
                h_flex()
                    .gap_2()
                    .px_1()
                    .flex_none()
                    .h(touch_size(px(36.), cx))
                    .child(Icon::new(IconName::Search).size(IconSize::Large))
                    .child(
                        h_flex().flex_1().h_full().min_w_0().text_size(if touch { px(16.) } else { px(15.) })
                            .id("search-field")
                            .on_click(desktop_common::touch_keyboard::focus_on_click(&self.input))
                            .test_id(|| "search-input".to_owned())
                            .when(self.menu.is_none(), |el| el
                                .capture_action(cx.listener(|this, _: &crate::text_input::Up, _, cx| {
                                    this.move_selection(-1, cx);
                                    cx.stop_propagation();
                                }))
                                .capture_action(cx.listener(|this, _: &crate::text_input::Down, _, cx| {
                                    this.move_selection(1, cx);
                                    cx.stop_propagation();
                                })))
                            .child(div().flex_1().min_w_0().child(self.input.clone())),
                    )
                    // As the original's: a round clear button once something is typed.
                    .when(has_query, |el| {
                        el.child(
                            h_flex()
                                .id("clear-search")
                                .test_id(|| "search-clear".to_owned())
                                .size(touch_size(px(16.), cx))
                                .justify_center()
                                .cursor_pointer()
                                .tooltip(Tooltip::text(strings.clear))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.input.update(cx, |input, cx| input.set_text("", cx));
                                    this.refresh(cx);
                                    window.focus(&this.input.focus_handle(cx), cx);
                                    if InputMode::of(cx).is_touch() {
                                        desktop_common::touch_keyboard::request(window, cx);
                                    }
                                }))
                                .child(
                                    h_flex()
                                        .size(if touch { px(20.) } else { px(16.) })
                                        .rounded_full()
                                        .justify_center()
                                        .bg(theme.colors().text_muted.opacity(0.5))
                                        .hover(|s| s.bg(theme.colors().text_muted.opacity(0.75)))
                                        .child(Icon::new(IconName::X).size(IconSize::Custom(px(10.))).color(Color::Custom(theme.colors().elevated_surface_background))),
                                ),
                        )
                    })
                    .child(
                        div().flex_none().test_id(|| "search-close".to_owned()).child(IconButton::new("close-search", IconName::X)
                            .icon_size(IconSize::Medium)
                            .tooltip(Tooltip::text(strings.close))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.emit_close(SearchEvent::Dismissed, cx);
                            }))),
                    ),
            )
            // As the original's: the line under the field, then the chips.
            .child(Divider::horizontal())
            .child(
                h_flex()
                    .id("search-filters")
                    .flex_none()
                    .gap_1p5()
                    // Menus open from outside the row, which would cut them off while it scrolls.
                    .when(compact, |el| el.mx(px(-12.)).px_3().overflow_x_scroll())
                    .when(self.filter == Filter::All || self.filter == Filter::Tasks, |el| el.child(chip(Filter::Tasks, strings.search_filter_task, cx)))
                    .children(task_dropdowns)
                    .when(self.filter == Filter::All || self.filter == Filter::Habits, |el| el.child(chip(Filter::Habits, strings.section_habits, cx)))
                    .when(self.filter == Filter::All || self.filter == Filter::Tags, |el| el.child(chip(Filter::Tags, strings.search_filter_tag, cx)))
                    .when(self.filter == Filter::All || self.filter == Filter::Lists, |el| el.child(chip(Filter::Lists, strings.search_filter_list, cx))),
            )
            .when_some(self.load_error.as_deref(), |el, error| {
                el.child(desktop_common::task_snapshot::retry_banner(error, Self::retry_read, cx))
            })
            .when_some(self.menu.filter(|_| compact), |el, menu| {
                el.child(div().relative().child(PopoverAttachment::new(Placement::BelowLeft, self.render_menu(menu, window, cx))))
            })
            .child(results_body)
            .when(!ui::InputMode::of(cx).is_touch(), |el| {
                let kbd = |text: &'static str| {
                    div()
                        .px_1p5()
                        .py(px(1.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(theme.colors().border)
                        .text_size(px(10.))
                        .text_color(theme.colors().text_muted)
                        .child(text)
                };
                el.child(
                    v_flex()
                        .gap_2()
                        .child(Divider::horizontal())
                        .child(
                            h_flex()
                                .px_1()
                                .gap_3()
                                .items_center()
                                .child(h_flex().gap_1().child(kbd("↑↓")).child(kbd("Enter")))
                                .child(div().flex_1())
                                .child(kbd("Esc")),
                        ),
                )
            });
        ui::motion::offset(panel, 0., -5. * (1. - entrance))
    }
}

#[cfg(test)]
mod tests;
