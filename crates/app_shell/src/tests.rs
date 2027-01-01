use super::chrome::reorder_visible_rail_items;
use super::notices::{NoticeAction, Reply, Target};
use super::*;

struct NoPlatform;

impl ShellPlatform for NoPlatform {}

fn shell(store: Rc<Store>, window: &mut Window, cx: &mut Context<AppShell>) -> AppShell {
    let preferences = store.preferences().unwrap();
    AppShell::new(store, &preferences, Rc::new(NoPlatform), window, cx)
}

fn builtins_of(items: &[RailItemId]) -> Vec<fern_core::RailSection> {
    items
        .iter()
        .filter_map(|item| match item {
            RailItemId::BuiltIn(section) => Some(*section),
            RailItemId::Plugin { .. } => None,
        })
        .collect()
}

#[gpui::test]
fn switching_modules_finishes_the_calendar_draft_and_keeps_the_destination_focus(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| {
        let mut app = shell(store.clone(), window, cx);
        app.select(Section::Calendar, window, cx);
        app
    });
    cx.simulate_resize(gpui::size(px(1200.), px(650.)));
    let modifiers = gpui::Modifiers::default();
    let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
    cx.simulate_click(add, modifiers);
    cx.simulate_input("Save before switching modules");
    let date = cx.debug_bounds("task-detail-due-date").unwrap().center();
    cx.simulate_click(date, modifiers);
    assert!(cx.debug_bounds("due-popup-ok").is_some());

    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Matrix, window, cx))));

    assert!(cx.debug_bounds("calendar-task-editor").is_none());
    assert!(cx.debug_bounds("matrix-header-menu-trigger").is_some());
    cx.update(|window, cx| assert!(app.read(cx).matrix.focus_handle(cx).is_focused(window)));
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Save before switching modules");
}

#[gpui::test]
fn sidebar_rail_drag_reorders_navigation_icons(cx: &mut gpui::TestAppContext) {
    use fern_core::RailSection;
    use gpui::{Modifiers, MouseButton, point, size};

    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| shell(store.clone(), window, cx));
    cx.simulate_resize(size(px(1200.), px(700.)));
    cx.run_until_parked();

    let modifiers = Modifiers::default();

    // Normal click switches sections.
    let habits = cx.debug_bounds("section-habits").unwrap();
    cx.simulate_click(habits.center(), modifiers);
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Habits));

    // Drag Calendar up onto Tasks through multiple incremental steps: icons reorder LIVE while
    // dragging, never stick after the initial threshold step, and releasing even far outside
    // the narrow 50 px rail still commits without switching sections.
    let cal = cx.debug_bounds("section-calendar").unwrap();
    let tasks = cx.debug_bounds("section-tasks").unwrap();
    cx.simulate_mouse_move(cal.center(), None, modifiers);
    cx.simulate_mouse_down(cal.center(), MouseButton::Left, modifiers);
    for dy in [5., 12., 25.] {
        cx.simulate_mouse_move(
            point(cal.center().x, cal.center().y - px(dy)),
            Some(MouseButton::Left),
            modifiers,
        );
        cx.run_until_parked();
    }
    let lifted_over_tasks = point(tasks.center().x + px(120.), tasks.center().y);
    cx.simulate_mouse_move(lifted_over_tasks, Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("section-calendar").unwrap().top() < cx.debug_bounds("section-tasks").unwrap().top(),
        "neighbors slide live before MouseUp"
    );
    cx.simulate_mouse_up(lifted_over_tasks, MouseButton::Left, modifiers);
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert_eq!(app.read(cx).section, Section::Habits, "dragging does not switch active section");
        let builtins = builtins_of(&app.read(cx).rail_items);
        assert_eq!(builtins[0], RailSection::Calendar);
        assert_eq!(builtins[1], RailSection::Tasks);
    });
    assert_eq!(store.preferences().unwrap().rail_order[0], RailSection::Calendar);

    // Escape cancels an in-progress drag and restores the previous order.
    let cal = cx.debug_bounds("section-calendar").unwrap();
    cx.simulate_mouse_move(cal.center(), None, modifiers);
    cx.simulate_mouse_down(cal.center(), MouseButton::Left, modifiers);
    cx.simulate_mouse_move(point(cal.center().x, cal.center().y + px(8.)), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.simulate_mouse_move(point(cal.center().x, cal.center().y + px(120.)), Some(MouseButton::Left), modifiers);
    cx.run_until_parked();
    cx.update(|_, cx| assert_ne!(builtins_of(&app.read(cx).rail_items)[0], RailSection::Calendar));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).dragging_rail.is_none());
        assert_eq!(builtins_of(&app.read(cx).rail_items)[0], RailSection::Calendar);
    });
}

#[gpui::test]
fn cancelling_completion_from_a_reminder_keeps_the_alert_and_original_task(cx: &mut gpui::TestAppContext) {
    
    use desktop_common::plugin_bus::{PluginHookDecision as Decision, PluginHooksGlobal};
    use std::sync::Arc;

    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Keep the reminder").unwrap();
    let notice = Notice {
        target: Target::Task(task.id),
        title: task.title.clone(),
        at: chrono::Local::now().naive_local(),
        constant: false,
        has_goal: false,
    };
    let (app, cx) = cx.add_window_view(|window, cx| shell(store.clone(), window, cx));
    cx.update(|window, cx| {
        PluginHooksGlobal::set_global(PluginHooksGlobal::new(
            Arc::new(|_| Ok(Decision::Allow)),
            Arc::new(|_| Ok(Decision::Cancel(String::new()))),
            Arc::new(|_| Ok(Decision::Allow)),
        ), cx);
        app.update(cx, |app, cx| {
            app.push_active_alerts(vec![notice.clone()], cx);
            app.add_notices(vec![notice.clone()], cx);
            app.answer_notice(&notice, Reply::Action(NoticeAction::Complete), window, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).has_active_alert(notice.target));
        assert!(app.read(cx).notices.items.contains(&notice));
    });
    assert_eq!(store.task(task.id).unwrap(), Some(task));
}

#[gpui::test]
fn active_alert_banner_snoozes_and_completes_task(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let t1 = store.add_task("Call bank").unwrap();
    let t2 = store.add_task("Pay rent").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| shell(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    let at = chrono::Local::now().naive_local();
    cx.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.push_active_alerts(
                vec![Notice { target: Target::Task(t1.id), title: t1.title.clone(), at, constant: true, has_goal: false }],
                cx,
            );
        });
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("active-reminder-alerts").is_some());

    // Click "Snooze 5m" on active alert card -> sets snoozed_until and removes card.
    let snooze_5m = cx.debug_bounds("alert-0-snooze-5m").unwrap().center();
    cx.simulate_click(snooze_5m, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.task(t1.id).unwrap().unwrap().snoozed_until.is_some());
    assert!(cx.debug_bounds("active-reminder-alerts").is_none());

    // Push second alert -> click "Done" -> marks task completed and removes card.
    cx.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.push_active_alerts(
                vec![Notice { target: Target::Task(t2.id), title: t2.title.clone(), at, constant: false, has_goal: false }],
                cx,
            );
        });
    });
    cx.run_until_parked();
    let complete = cx.debug_bounds("alert-0-complete").unwrap().center();
    cx.simulate_click(complete, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.task(t2.id).unwrap().unwrap().is_completed());
    assert!(cx.debug_bounds("active-reminder-alerts").is_none());
}

#[gpui::test]
fn legacy_things_preferences_fall_back_cleanly_to_tasks_section(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        let _ = desktop_common::keymap::load_default(&assets::Assets, cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Route test task").unwrap();
    store
        .update_preferences(|p| {
            p.features.tasks = false;
            p.features.things = true;
        })
        .unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| shell(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            assert_eq!(app.section, Section::Tasks);
            app.apply_settings_changes(window, cx);
            assert_eq!(app.section, Section::Tasks);
            app.open_task(task.id, window, cx);
            assert_eq!(app.section, Section::Tasks);
            app.show_view(fern_core::View::Today, window, cx);
            assert_eq!(app.section, Section::Tasks);
            app.quick_add(window, cx);
            assert_eq!(app.section, Section::Tasks);
        });
    });
}

#[gpui::test]
fn life_clock_sidebar_toggle_and_escape_restore(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| shell(store, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        app.update(cx, |app, cx| assert!(app.select(Section::LifeClock, window, cx)));
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar").is_some());
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));

    // ToggleSidebar action hides the left rail on Life Clock.
    cx.update(|window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert!(app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_none());

    // Escape restores the hidden rail via DismissTransient.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_some());

    // Clicking the in-view sidebar toggle emits LifeClockEvent::ToggleSidebar.
    let toggle = cx.debug_bounds("life-clock-sidebar-toggle").unwrap();
    cx.simulate_click(toggle.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| assert!(app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_none());

    // With popover open and rail hidden, first Escape closes popover and second restores rail.
    cx.update(|_, cx| {
        let lc = app.read(cx).life_clock.clone();
        lc.update(cx, |view, cx| view.dev_open_popover(true, cx));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(app.read(cx).life_clock_rail_hidden));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_some());

    // Leaving Life Clock while rail is hidden resets rail visibility cleanly.
    cx.update(|window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("sidebar").is_none());
    cx.update(|window, cx| {
        app.update(cx, |app, cx| assert!(app.select(Section::Tasks, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert!(!app.read(cx).life_clock_rail_hidden));
    assert!(cx.debug_bounds("sidebar").is_some());
}

#[gpui::test]
fn go_to_horizons_and_summary_actions_respect_horizons_flag(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| shell(store, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(760.)));
    cx.run_until_parked();

    // GoToHorizons switches from Calendar into Section::Horizons when enabled.
    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    cx.update(|window, cx| window.dispatch_action(Box::new(GoToHorizons), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Horizons));
    assert!(cx.debug_bounds("horizons-view").is_some());

    // GoToSummary switches from Calendar into Tasks + View::Summary.
    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    cx.update(|window, cx| window.dispatch_action(Box::new(GoToSummary), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Tasks));
    assert!(cx.debug_bounds("horizons-view").is_none());
    assert!(cx.debug_bounds("quick-add-input").is_none());

    // When Horizons is disabled, GoToHorizons is a no-op and stays on Calendar.
    cx.update(|_, cx| {
        desktop_common::ActivePreferences::update(cx, |p| p.horizons_enabled = false);
    });
    cx.update(|window, cx| app.update(cx, |app, cx| assert!(app.select(Section::Calendar, window, cx))));
    cx.update(|window, cx| window.dispatch_action(Box::new(GoToHorizons), cx));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).section, Section::Calendar));
    assert!(cx.debug_bounds("horizons-view").is_none());
}

#[gpui::test]
fn bell_clear_dismisses_active_alerts_and_renders_alerts_top_right(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        let _ = desktop_common::keymap::load_default(&assets::Assets, cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Pay taxes").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| shell(store, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    let at = chrono::Local::now().naive_local();
    let notice = Notice {
        target: Target::Task(task.id),
        title: task.title.clone(),
        at,
        constant: true,
        has_goal: false,
    };
    cx.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.add_notices(vec![notice.clone()], cx);
            app.push_active_alerts(vec![notice], cx);
            app.set_notices_open(true, cx);
        });
    });
    cx.run_until_parked();

    let alerts_bounds = cx.debug_bounds("active-reminder-alerts").unwrap();
    assert!(
        alerts_bounds.top() >= cx.update(|window, cx| desktop_common::layout::title_bar_height(window, cx)),
        "alerts banner must anchor below the title bar, got top={:?}",
        alerts_bounds.top()
    );
    assert!(
        alerts_bounds.bottom() < px(350.),
        "alerts banner must stay top-right rather than covering bottom-right footers, got bottom={:?}",
        alerts_bounds.bottom()
    );
    let notice_row_bounds = cx.debug_bounds("notice-0").unwrap();
    assert!(
        notice_row_bounds.size.height > px(44.),
        "bell row with wrapped action buttons should size dynamically without fixed clipping: {:?}",
        notice_row_bounds.size.height
    );

    let clear_bounds = cx.debug_bounds("notices-clear-all").unwrap();
    cx.simulate_click(clear_bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();

    cx.update(|_, cx| {
        let view = app.read(cx);
        assert!(view.notices.items.is_empty());
        assert_eq!(view.notices.unread, 0);
        assert!(!view.has_active_alert(Target::Task(task.id)));
    });
    assert!(cx.debug_bounds("active-reminder-alerts").is_none());
}

#[gpui::test]
fn search_modal_backdrop_blocks_background_clicks_and_dismisses_on_outside_click(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task_a = store.add_task("Alpha task").unwrap();
    let task_b = store.add_task("Beta task").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| shell(store.clone(), window, cx));
    // Wide enough that the centered 560px search card (left=420px) stays well to the right of
    // task B's checkbox on all platforms, including macOS's wider 66px rail.
    cx.simulate_resize(gpui::size(px(1400.), px(700.)));
    cx.run_until_parked();

    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.show_view(fern_core::View::All, window, cx);
            view.todo.update(cx, |todo, cx| todo.select(task_a.id, cx));
        });
    });
    cx.run_until_parked();

    let row_b_sel: &'static str = format!("task-row-{}", task_b.id).leak();
    let row_b_bounds = cx.debug_bounds(row_b_sel).expect("task B row visible before search");
    let row_b_checkbox = gpui::point(row_b_bounds.left() + px(28.), row_b_bounds.center().y);

    // Open SearchModal.
    cx.update(|window, cx| {
        app.update(cx, |view, cx| view.search(&desktop_common::actions::Search, window, cx));
    });
    cx.run_until_parked();

    let backdrop = cx
        .debug_bounds("search-modal-backdrop")
        .expect("search modal must render a fullscreen backdrop");
    let card = cx
        .debug_bounds("search-modal-card")
        .expect("search modal card must render");
    assert!(
        backdrop.size.width >= px(1300.) && backdrop.size.height >= px(650.),
        "search backdrop must cover the full window: {backdrop:?}"
    );
    assert!(
        backdrop.contains(&row_b_checkbox) && !card.contains(&row_b_checkbox),
        "test point on task B checkbox must lie on the backdrop outside the card: backdrop={backdrop:?}, card={card:?}, pt={row_b_checkbox:?}"
    );

    // Clicking inside the SearchModal card keeps it open.
    let inside_card = gpui::point(card.left() + px(8.), card.bottom() - px(8.));
    cx.simulate_click(inside_card, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).search.is_some(), "clicking inside search card must keep search open");
    });

    // Clicking on the backdrop over task B dismisses search WITHOUT clicking/completing task B behind it.
    cx.simulate_click(row_b_checkbox, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = app.read(cx);
        assert!(view.search.is_none(), "clicking outside search card must dismiss search");
        assert_eq!(view.section, Section::Tasks);
    });
    assert!(
        !store.task(task_b.id).unwrap().unwrap().is_completed(),
        "backdrop must block background task clicks while search is open"
    );
}

#[gpui::test]
fn active_alert_blocks_click_through_while_leaving_rest_of_window_interactive(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Background task").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| shell(store.clone(), window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    let notice = Notice {
        target: Target::Task(task.id),
        title: task.title.clone(),
        at: chrono::Local::now().naive_local(),
        constant: false,
        has_goal: false,
    };
    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.show_view(fern_core::View::All, window, cx);
            view.push_active_alerts(vec![notice], cx);
        });
    });
    cx.run_until_parked();

    let alert = cx.debug_bounds("alert-0").expect("active alert card rendered");
    let row_sel: &'static str = format!("task-row-{}", task.id).leak();
    let row_bounds = cx.debug_bounds(row_sel).expect("background task row rendered");
    assert!(
        !alert.contains(&row_bounds.center()),
        "alert banner must stay compact top-right without blocking the task list"
    );

    // Clicking padding inside the alert card does not leak through or dismiss the alert.
    let inside_alert = gpui::point(alert.right() - px(6.), alert.bottom() - px(6.));
    cx.simulate_click(inside_alert, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).has_active_alert(Target::Task(task.id)));
    });
    assert!(!store.task(task.id).unwrap().unwrap().is_completed());

    // Clicking outside the alert banner (on the task row's checkbox) still works (non-blocking).
    let row_checkbox = gpui::point(row_bounds.left() + px(28.), row_bounds.center().y);
    cx.simulate_click(row_checkbox, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(
        store.task(task.id).unwrap().unwrap().is_completed(),
        "reminder alerts must remain non-blocking for the rest of the window"
    );
}

#[gpui::test]
fn rail_shows_a_plugin_view_and_lets_it_move(cx: &mut gpui::TestAppContext) {
    use desktop_common::plugin_bus::PluginSidebarViewSpec;

    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let views = vec![PluginSidebarViewSpec {
        plugin_id: "demo".into(),
        view_id: "panel".into(),
        title: "Demo Panel".into(),
        icon_svg: None,
    }];
    let (app, cx) = cx.add_window_view(|window, cx| shell(store, window, cx));
    cx.update(|_, cx| {
        let items = app.read(cx).rail_items.clone();
        let visible = sidebar::visible_rail_items(&items, app.read(cx).features, &views);
        let plugin_item = RailItemId::Plugin { plugin_id: "demo".into(), view_id: "panel".into() };
        assert!(visible.contains(&plugin_item));
        let reordered = reorder_visible_rail_items(&items, &visible, visible.len() - 1, 0);
        assert_eq!(reordered[0], plugin_item);
    });
}

const PHONE: gpui::Size<Pixels> = gpui::size(px(390.), px(844.));

fn phone_shell(store: Rc<Store>, cx: &mut gpui::TestAppContext) -> (gpui::Entity<AppShell>, &mut gpui::VisualTestContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(desktop_common::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let (app, cx) = cx.add_window_view(|window, cx| shell(store, window, cx));
    cx.simulate_resize(PHONE);
    cx.run_until_parked();
    (app, cx)
}

fn click(id: &'static str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

// On Windows Fern takes fingers from the window's own messages, so these events don't count as touch.
#[cfg(not(windows))]
fn touch(steps: &[(gpui::TouchPhase, gpui::Point<Pixels>)], cx: &mut gpui::VisualTestContext) {
    for (phase, position) in steps {
        cx.update(|window, cx| {
            let touch =
                gpui::TouchEvent { id: gpui::TouchId(1), phase: *phase, position: *position, ..Default::default() };
            window.dispatch_event(gpui::PlatformInput::Touch(touch), cx);
        });
        cx.run_until_parked();
    }
}

#[cfg(not(windows))]
fn tap(id: &'static str, cx: &mut gpui::VisualTestContext) {
    let center = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't shown")).center();
    touch(&[(gpui::TouchPhase::Started, center), (gpui::TouchPhase::Ended, center)], cx);
}

#[cfg(not(windows))]
fn swipe_back(cx: &mut gpui::VisualTestContext) {
    use gpui::TouchPhase::*;
    let steps = [(Started, 6.), (Moved, 40.), (Moved, 120.), (Ended, 120.)];
    touch(&steps.map(|(phase, x)| (phase, gpui::point(px(x), px(420.)))), cx);
}

#[cfg(not(windows))]
#[gpui::test]
fn a_swipe_from_the_edge_closes_what_is_open_then_goes_back(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = phone_shell(store, cx);
    tap("bottom-tab-more", cx);
    tap("more-search", cx);
    assert!(cx.debug_bounds("search-modal-backdrop").is_some());
    swipe_back(cx);
    assert!(cx.debug_bounds("search-modal-backdrop").is_none());
    assert!(cx.debug_bounds("more-page").is_some());
    swipe_back(cx);
    assert!(cx.debug_bounds("more-page").is_none());
    assert_eq!(app.read_with(cx, |app, _| app.section().clone()), Section::Tasks);
}

#[cfg(not(windows))]
#[gpui::test]
fn going_back_leads_from_a_section_without_a_tab_to_more(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = phone_shell(store, cx);
    tap("bottom-tab-more", cx);
    tap("more-section-matrix", cx);
    assert!(cx.debug_bounds("more-page").is_none());
    swipe_back(cx);
    assert!(cx.debug_bounds("more-page").is_some());
    swipe_back(cx);
    assert!(cx.debug_bounds("more-page").is_some());
    assert_eq!(app.read_with(cx, |app, _| app.section().clone()), Section::Matrix);
}

#[cfg(not(windows))]
#[gpui::test]
fn going_back_leads_from_a_day_to_the_week_it_was_opened_from(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = phone_shell(store, cx);
    tap("bottom-tab-section-calendar", cx);
    tap("calendar-mode-button", cx);
    tap("calendar-mode-week", cx);
    let today = chrono::Local::now().date_naive();
    let heading: &'static str = Box::leak(format!("calendar-day-header-{today}").into_boxed_str());
    let strip: &'static str = Box::leak(format!("calendar-strip-{today}").into_boxed_str());
    tap(heading, cx);
    assert!(cx.debug_bounds(strip).is_some());
    swipe_back(cx);
    assert!(cx.debug_bounds(strip).is_none());
    assert!(cx.debug_bounds(heading).is_some());
    swipe_back(cx);
    assert_eq!(app.read_with(cx, |app, _| app.section().clone()), Section::Calendar);
}

#[cfg(not(windows))]
#[gpui::test]
fn going_back_leads_from_a_quadrant_to_the_matrix_then_to_more(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = phone_shell(store, cx);
    tap("bottom-tab-more", cx);
    tap("more-section-matrix", cx);
    tap("matrix-open-1", cx);
    assert!(cx.debug_bounds("matrix-pane-1").is_some());
    swipe_back(cx);
    assert!(cx.debug_bounds("matrix-overview-1").is_some());
    assert!(cx.debug_bounds("more-page").is_none());
    swipe_back(cx);
    assert!(cx.debug_bounds("more-page").is_some());
}

#[cfg(not(windows))]
#[gpui::test]
fn going_back_from_more_leaves_the_task_under_it_open_and_keys_working(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Call bank").unwrap().id;
    let (app, cx) = phone_shell(store, cx);
    cx.update(|window, cx| app.update(cx, |app, cx| app.open_task(task, window, cx)));
    cx.run_until_parked();
    assert!(cx.debug_bounds("pane-back").is_some());
    tap("bottom-tab-more", cx);
    swipe_back(cx);
    assert!(cx.debug_bounds("more-page").is_none());
    assert!(cx.debug_bounds("pane-back").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("pane-back").is_none());
}

#[gpui::test]
fn tapping_the_open_tab_returns_to_where_its_section_starts(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = phone_shell(store, cx);
    let shows_lists = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| app.update(cx, |app, cx| !app.todo.update(cx, |todo, cx| todo.go_back(window, cx))))
    };
    assert!(!shows_lists(cx));
    assert!(shows_lists(cx));
    click("bottom-tab-section-tasks", cx);
    assert!(!shows_lists(cx));
}

#[cfg(not(windows))]
#[gpui::test]
fn the_focus_tab_swipes_back_to_the_timer(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = phone_shell(store, cx);
    let tab = "bottom-tab-section-pomodoro";
    tap(tab, cx);
    tap("focus-open-records", cx);
    assert!(cx.debug_bounds("focus-records-pane").is_some());
    swipe_back(cx);
    assert!(cx.debug_bounds("focus-timer-pane").is_some());
    assert_eq!(app.read_with(cx, |app, _| app.section().clone()), Section::Pomodoro);

    tap("focus-open-timers", cx);
    tap(tab, cx);
    assert!(cx.debug_bounds("focus-timer-pane").is_some());
}

#[cfg(not(windows))]
#[gpui::test]
fn a_swipe_leads_from_a_habit_to_the_habits(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let habit = store.add_habit("Read").unwrap().id;
    let row: &'static str = format!("habit-row-{habit}").leak();
    let (_, cx) = phone_shell(store, cx);
    tap("bottom-tab-section-habits", cx);
    tap(row, cx);
    assert!(cx.debug_bounds("habit-back").is_some());
    swipe_back(cx);
    assert!(cx.debug_bounds("habit-back").is_none());
    tap(row, cx);
    tap("bottom-tab-section-habits", cx);
    assert!(cx.debug_bounds("habit-back").is_none());
    assert!(cx.debug_bounds(row).is_some());
}

#[gpui::test]
fn a_phone_switches_sections_with_tabs_and_finds_the_rest_under_more(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = phone_shell(store, cx);
    let section = |cx: &mut gpui::VisualTestContext| app.read_with(cx, |app, _| app.section().clone());
    assert!(cx.debug_bounds("sidebar").is_none());
    let tab = cx.debug_bounds("bottom-tab-section-tasks").unwrap();
    assert_eq!(tab.bottom(), PHONE.height);

    click("bottom-tab-section-calendar", cx);
    assert_eq!(section(cx), Section::Calendar);
    click("bottom-tab-more", cx);
    assert!(cx.debug_bounds("more-page").is_some());
    click("more-section-matrix", cx);
    assert_eq!(section(cx), Section::Matrix);
    assert!(cx.debug_bounds("more-page").is_none());

    click("bottom-tab-more", cx);
    click("more-notifications", cx);
    assert!(cx.debug_bounds("bottom-sheet").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(app.read_with(cx, |app, _| !app.notices_open()));
    assert!(cx.debug_bounds("more-page").is_some());
    click("bottom-tab-section-tasks", cx);
    assert!(cx.debug_bounds("more-page").is_none());
}

#[gpui::test]
fn tabs_give_way_to_the_sidebar_in_a_wider_window(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = phone_shell(store, cx);
    for width in [820., 1280.] {
        cx.simulate_resize(gpui::size(px(width), px(800.)));
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("sidebar").unwrap().bottom(), px(800.));
        assert!(cx.debug_bounds("bottom-tab-more").is_none());
    }
}

#[gpui::test]
fn a_banner_lies_between_the_section_and_the_tabs(cx: &mut gpui::TestAppContext) {
    struct Banner;
    impl Render for Banner {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().h(px(44.)).debug_selector(|| "banner".to_owned())
        }
    }
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = phone_shell(store, cx);
    app.update(cx, |app, cx| {
        let banner = cx.new(|_| Banner).into();
        app.set_banner(Some(banner), cx);
    });
    cx.run_until_parked();
    let banner = cx.debug_bounds("banner").unwrap();
    assert_eq!(banner.bottom(), cx.debug_bounds("bottom-tab-more").unwrap().top() - px(1.));
    assert!(cx.debug_bounds("floating-add").unwrap().bottom() < banner.top());

    cx.simulate_resize(gpui::size(px(1280.), px(800.)));
    cx.run_until_parked();
    assert_eq!(cx.debug_bounds("banner").unwrap().bottom(), px(800.));
}

#[gpui::test]
fn the_search_and_its_backdrop_cover_a_phone(cx: &mut gpui::TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = phone_shell(store, cx);
    click("bottom-tab-more", cx);
    click("more-search", cx);
    assert_eq!(cx.debug_bounds("search-modal-backdrop").unwrap().size, PHONE);
    let card = cx.debug_bounds("search-modal-card").unwrap();
    assert_eq!((card.left(), card.right()), (px(0.), px(390.)));
}
