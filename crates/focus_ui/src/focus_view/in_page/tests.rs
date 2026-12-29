use gpui::TestAppContext;

use super::*;

const MINUTE: i64 = 60_000;

fn page_view(store: &Rc<Store>, cx: &mut TestAppContext) -> Entity<FocusView> {
    let store = store.clone();
    let view = cx.update(|cx| {
        cx.new(|cx| {
            let mut view = FocusView::new(store, cx);
            view.run_in_page(cx);
            view
        })
    });
    cx.run_until_parked();
    view
}

/// Moves everything the running timer knows into the past, as if the page had been suspended.
fn suspend_for(minutes: i64, view: &Entity<FocusView>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| {
        let timer = &mut view.running.as_mut().unwrap().timer;
        timer.started_at -= minutes * MINUTE;
        cx.notify();
    });
    cx.run_until_parked();
}

fn automatic_store() -> Rc<Store> {
    let store = Rc::new(Store::open_in_memory().unwrap());
    for (key, value) in [("focus_auto_break", "1"), ("focus_auto_next", "1"), ("focus_auto_count", "2")] {
        store.set_setting(key, value).unwrap();
    }
    store
}

#[gpui::test]
fn a_timer_goes_on_after_the_page_was_discarded(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Deep work").unwrap();
    let view = page_view(&store, cx);
    view.update(cx, |view, cx| view.start(Some((task.id, task.title.clone())), cx));
    suspend_for(10, &view, cx);
    let timer = view.read_with(cx, |view, _| view.running.as_ref().unwrap().timer);

    let reopened = page_view(&store, cx);
    reopened.read_with(cx, |view, _| {
        let running = view.running.as_ref().unwrap();
        assert_eq!(running.timer, timer);
        assert_eq!(running.task.as_ref().unwrap().task_id, Some(task.id));
    });
}

#[gpui::test]
fn a_paused_timer_stays_paused_and_an_ended_one_stays_gone(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let view = page_view(&store, cx);
    view.update(cx, |view, cx| {
        view.start_mode(true, cx);
        view.toggle_pause(cx);
    });
    cx.run_until_parked();
    let reopened = page_view(&store, cx);
    reopened.read_with(cx, |view, _| {
        let timer = view.running.as_ref().unwrap().timer;
        assert!(timer.is_paused() && timer.is_stopwatch());
    });

    reopened.update(cx, |view, cx| view.finish(cx));
    cx.run_until_parked();
    page_view(&store, cx).read_with(cx, |view, _| assert!(view.running.is_none()));
}

#[gpui::test]
fn a_pomodoro_that_ended_while_the_page_was_gone_is_recorded_once_at_its_time(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let view = page_view(&store, cx);
    view.update(cx, |view, cx| view.start(None, cx));
    suspend_for(90, &view, cx);
    let started = view.read_with(cx, |view, _| view.running.as_ref().unwrap().timer.started_at);

    for _ in 0..2 {
        page_view(&store, cx).read_with(cx, |view, _| {
            let running = view.running.as_ref().unwrap();
            assert_eq!(running.on_break, Some(BreakKind::Short));
            assert!(running.timer.is_paused());
        });
        let sessions = store.focus_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!((sessions[0].started_at, sessions[0].ended_at), (started, started + 25 * MINUTE));
    }
}

#[gpui::test]
fn breaks_and_pomodoros_keep_their_schedule_through_a_suspension(cx: &mut TestAppContext) {
    let store = automatic_store();
    let view = page_view(&store, cx);
    view.update(cx, |view, cx| view.start(None, cx));
    suspend_for(40, &view, cx);
    let started = view.read_with(cx, |view, _| view.running.as_ref().unwrap().timer.started_at);
    view.update(cx, |view, cx| view.tick(cx));
    view.read_with(cx, |view, _| {
        let running = view.running.as_ref().unwrap();
        assert_eq!(running.on_break, None);
        assert_eq!(running.timer.started_at, started + 30 * MINUTE);
    });
    assert_eq!(store.focus_sessions().unwrap().len(), 1);
}

#[gpui::test]
fn a_long_suspension_ends_the_chain_where_it_would_have_ended(cx: &mut TestAppContext) {
    let store = automatic_store();
    let view = page_view(&store, cx);
    view.update(cx, |view, cx| view.start(None, cx));
    suspend_for(24 * 60, &view, cx);
    let started = view.read_with(cx, |view, _| view.running.as_ref().unwrap().timer.started_at);
    view.update(cx, |view, cx| view.tick(cx));
    view.read_with(cx, |view, _| assert!(view.running.is_none()));
    let mut starts: Vec<_> = store.focus_sessions().unwrap().iter().map(|session| session.started_at).collect();
    starts.sort_unstable();
    assert_eq!(starts, [started, started + 30 * MINUTE]);
}

#[gpui::test]
fn a_desktop_that_slept_starts_the_break_when_it_wakes(cx: &mut TestAppContext) {
    let store = automatic_store();
    let view = cx.update(|cx| cx.new(|cx| FocusView::new(store.clone(), cx)));
    view.update(cx, |view, cx| view.start(None, cx));
    suspend_for(24 * 60, &view, cx);
    let woke = now_ms();
    view.update(cx, |view, cx| view.tick(cx));
    view.read_with(cx, |view, _| {
        let running = view.running.as_ref().unwrap();
        assert_eq!(running.on_break, Some(BreakKind::Short));
        assert!(running.timer.started_at >= woke);
    });
    assert_eq!(store.focus_sessions().unwrap().len(), 1);
    assert_eq!(store.setting(RUNNING_SETTING).unwrap(), None);
}

fn page_window<'a>(
    store: &Rc<Store>,
    size: gpui::Size<Pixels>,
    cx: &'a mut TestAppContext,
) -> (Entity<FocusView>, &'a mut gpui::VisualTestContext) {
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
        ui::InputMode::Touch.set(cx);
    });
    let store = store.clone();
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut view = FocusView::new(store, cx);
        view.run_in_page(cx);
        view
    });
    cx.simulate_resize(size);
    cx.run_until_parked();
    (view, cx)
}

fn click(id: &'static str, cx: &mut gpui::VisualTestContext) {
    let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't shown"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

fn end_after(minutes: i64, stopwatch: bool, view: &Entity<FocusView>, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.start_mode(stopwatch, cx);
            view.running.as_mut().unwrap().timer.started_at -= minutes * MINUTE;
            view.request_finish(window, cx);
        })
    });
    cx.run_until_parked();
}

#[gpui::test]
fn ending_asks_inside_the_page(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx) = page_window(&store, gpui::size(px(390.), px(844.)), cx);
    end_after(10, false, &view, cx);
    assert!(!cx.has_pending_prompt());
    click("focus-finish-continue", cx);
    view.read_with(cx, |view, _| assert!(!view.finish_prompt && !view.running.as_ref().unwrap().timer.is_paused()));
    assert!(cx.debug_bounds("focus-finish-question").is_none());

    cx.update(|window, cx| view.update(cx, |view, cx| view.request_finish(window, cx)));
    cx.run_until_parked();
    assert!(view.update(cx, |view, cx| view.dismiss_transient(cx)), "back lets the session go on");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(!view.running.as_ref().unwrap().timer.is_paused()));

    cx.update(|window, cx| view.update(cx, |view, cx| view.request_finish(window, cx)));
    cx.run_until_parked();
    click("focus-finish-end", cx);
    view.read_with(cx, |view, _| assert!(view.running.is_none()));
    assert_eq!(store.focus_sessions().unwrap().len(), 1);

    end_after(10, false, &view, cx);
    click("focus-finish-discard", cx);
    view.read_with(cx, |view, _| assert!(view.running.is_none()));
    assert_eq!(store.focus_sessions().unwrap().len(), 1);
}

#[gpui::test]
fn a_long_stopwatch_is_reviewed_inside_the_page(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    for width in [390., 820.] {
        let (view, cx) = page_window(&store, gpui::size(px(width), px(844.)), cx);
        let windows = cx.windows().len();
        end_after(90, true, &view, cx);
        assert_eq!(cx.windows().len(), windows);
        assert!(view.update(cx, |view, cx| view.dismiss_transient(cx)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("focus-review").is_none());
        view.read_with(cx, |view, _| assert!(!view.running.as_ref().unwrap().timer.is_paused()));

        cx.update(|window, cx| view.update(cx, |view, cx| view.request_finish(window, cx)));
        cx.run_until_parked();
        click("focus-review-save", cx);
        view.read_with(cx, |view, _| assert!(view.running.is_none() && !view.finish_prompt));
        assert!(cx.debug_bounds("focus-review").is_none());
    }
    assert_eq!(store.focus_sessions().unwrap().len(), 2);
}

const PHONE: gpui::Size<Pixels> = gpui::Size { width: px(390.), height: px(844.) };

#[gpui::test]
fn a_phone_opens_the_timers_and_the_records_from_the_timer(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx) = page_window(&store, PHONE, cx);
    for (button, pane) in [("focus-open-timers", "focus-timers-pane"), ("focus-open-records", "focus-records-pane")] {
        assert!(cx.debug_bounds("focus-timer-pane").is_some());
        click(button, cx);
        assert!(cx.debug_bounds(pane).is_some());
        click("focus-pane-back", cx);
        assert!(cx.debug_bounds(pane).is_none());
    }
    let goes_back = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| view.update(cx, |view, cx| view.go_back(window, cx)))
    };
    assert!(!goes_back(cx), "the timer is where the section starts");
    click("focus-open-records", cx);
    assert!(goes_back(cx));
}

#[gpui::test]
fn a_timer_picked_from_the_list_shows_the_running_clock(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Write the report").unwrap();
    store.set_due(task.id, Some(Local::now().date_naive()), None).unwrap();
    let row: &'static str = Box::leak(format!("focus-task-{}", task.id).into_boxed_str());
    let (view, cx) = page_window(&store, PHONE, cx);
    click("focus-open-timers", cx);
    click(row, cx);
    assert!(cx.debug_bounds("focus-timer-pane").is_some());
    let started = view.read_with(cx, |view, _| view.running.as_ref().unwrap().timer.started_at);

    view.update(cx, |view, _| view.running.as_mut().unwrap().timer.started_at -= 10 * MINUTE);
    click("focus-open-timers", cx);
    click(row, cx);
    assert!(cx.debug_bounds("focus-finish-question").is_some(), "a stray tap doesn't end the session");
    click("focus-finish-continue", cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.running.as_ref().unwrap().timer.started_at, started - 10 * MINUTE);
    });
    click(row, cx);
    click("focus-finish-end", cx);
    assert_eq!(store.focus_sessions().unwrap().len(), 1);
    view.read_with(cx, |view, _| {
        assert!(view.running.as_ref().unwrap().timer.started_at >= started, "the picked task starts by itself");
    });

    view.update(cx, |view, cx| {
        view.finish(cx);
        view.start_mode(true, cx);
        view.running.as_mut().unwrap().timer.started_at -= 20 * MINUTE;
    });
    click("focus-open-timers", cx);
    click(row, cx);
    assert!(cx.debug_bounds("focus-finish-question").is_some(), "a stopwatch asks too");
}

#[gpui::test]
fn every_statistics_tab_fits_a_phone(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (view, cx) = page_window(&store, PHONE, cx);
    view.update(cx, |view, cx| view.open_stats_overview(cx));
    cx.run_until_parked();
    for tab in ["statistics-tab-0", "statistics-tab-1", "statistics-tab-2"] {
        click(tab, cx);
        let content = cx.debug_bounds("statistics-content").unwrap();
        assert!(content.left() >= px(0.) && content.right() <= PHONE.width);
    }
    click("statistics-back", cx);
    view.read_with(cx, |view, _| assert!(view.stats.is_none()));
}

#[gpui::test]
fn a_page_discarded_while_it_asks_asks_again(cx: &mut TestAppContext) {
    for (minutes, stopwatch, asks) in [(10, false, "focus-finish-question"), (90, true, "focus-review")] {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let (view, cx) = page_window(&store, PHONE, cx);
        end_after(minutes, stopwatch, &view, cx);
        let timer = view.read_with(cx, |view, _| view.running.as_ref().unwrap().timer);

        let (reopened, cx) = page_window(&store, PHONE, cx);
        assert!(cx.debug_bounds(asks).is_some());
        reopened.read_with(cx, |view, _| assert_eq!(view.running.as_ref().unwrap().timer, timer));
        reopened.update(cx, |view, cx| view.dismiss_transient(cx));
        cx.run_until_parked();
        reopened.read_with(cx, |view, _| assert!(!view.running.as_ref().unwrap().timer.is_paused()));
    }
}

#[gpui::test]
fn a_tap_right_after_a_suspension_finds_the_pomodoro_recorded(cx: &mut TestAppContext) {
    for pauses in [true, false] {
        let store = Rc::new(Store::open_in_memory().unwrap());
        let (view, cx) = page_window(&store, PHONE, cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.start(None, cx);
                view.running.as_mut().unwrap().timer.started_at -= 90 * MINUTE;
                if pauses { view.toggle_pause(cx) } else { view.request_finish(window, cx) }
            })
        });
        assert_eq!(store.focus_sessions().unwrap().len(), 1);
        view.read_with(cx, |view, _| {
            assert_eq!(view.running.as_ref().unwrap().on_break, Some(BreakKind::Short));
            assert!(!view.finish_prompt);
        });
    }
}

#[gpui::test]
fn a_stopwatch_at_its_limit_says_so_again(cx: &mut TestAppContext) {
    let store = Rc::new(Store::open_in_memory().unwrap());
    let view = page_view(&store, cx);
    view.update(cx, |view, cx| view.start_mode(true, cx));
    suspend_for(13 * 60, &view, cx);
    for _ in 0..2 {
        page_view(&store, cx).read_with(cx, |view, _| {
            assert!(view.message.is_some() && view.running.as_ref().unwrap().timer.is_paused());
        });
    }
}
