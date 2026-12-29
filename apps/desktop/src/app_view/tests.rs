use super::*;
use super::sync_loop::format_sync_error;
use desktop_common::plugin_bus::PluginNavAction;

fn shell(app: &gpui::Entity<AppView>, cx: &App) -> gpui::Entity<AppShell> {
    app.read(cx).shell.clone()
}

#[gpui::test]
fn update_notification_opens_the_installed_notes_without_an_updater(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    ReleaseNotes::new(release_notes::CURRENT_VERSION, "https://example.com/fern", "- Cached release changes.")
        .cache_for_restart(&store)
        .unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));

    cx.simulate_resize(gpui::size(px(900.), px(400.)));
    let bell = cx.debug_bounds("notification-bell").unwrap();
    let notice = cx.debug_bounds("update-notice").unwrap();
    let button = cx.debug_bounds("updated-whats-new").unwrap();
    assert!(notice.left() >= bell.right());
    assert_eq!(notice.bottom(), bell.bottom());
    assert!(notice.top() >= cx.update(|window, cx| title_bar::height(window, cx)) && notice.bottom() <= px(400.));
    assert!(cx.update(|_, cx| app.read(cx).settings.is_none()));
    cx.simulate_click(button.center(), gpui::Modifiers::default());
    let settings_window = cx.update(|_, cx| {
        app.read(cx).settings.unwrap()
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("update-notice").is_none());
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    assert!(settings_cx.debug_bounds("release-notes-page").is_some());
}

#[gpui::test]
fn settings_shortcut_opens_the_cloud_mcp_guide_without_enabling_sync(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), true, window, cx));
    cx.simulate_keystrokes("secondary-,");
    let handle = cx.update(|_, cx| app.read(cx).settings.unwrap());
    let mut settings = gpui::VisualTestContext::from_window(handle.into(), cx);
    let nav = settings.debug_bounds("settings-sync").unwrap();
    settings.simulate_click(nav.center(), gpui::Modifiers::default());
    assert!(settings.debug_bounds("cloud-mcp-scope").is_some());
    assert!(settings.debug_bounds("cloud-mcp-address").is_none());

    // Move past the existing account button, then exercise reverse tab order and activation.
    settings.simulate_keystrokes("tab tab enter");
    settings.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    assert!(settings.debug_bounds("cloud-mcp-steps").is_some());
    settings.simulate_keystrokes("tab shift-tab space");
    settings.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("space").unwrap(),
    });
    assert!(settings.debug_bounds("cloud-mcp-steps").is_none());
    settings.simulate_keystrokes("escape");
    cx.update(|_, cx| assert!(app.read(cx).settings.is_none()));
    assert!(store.cloud_meta().unwrap().is_none());
    assert_eq!(store.sync_mode().unwrap(), fern_core::sync::SyncMode::Off);
}

#[gpui::test]
fn escape_dismisses_focused_ui_and_keeps_the_main_view(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));

    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(!app.read(cx).todo.focus_handle(cx).is_focused(window)));

    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            app.settings.unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        assert!(app.read(cx).settings.is_none());
        assert_eq!(cx.windows().len(), 1);
    });
    cx.simulate_keystrokes("escape escape");
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::Tasks);
        assert!(app.read(cx).settings.is_none());
    });
}

#[gpui::test]
fn user_escape_minimize_respects_text_inputs_and_transient_ui(cx: &mut gpui::TestAppContext) {
    let user_keymap = r#"[{"context": "Workspace && !TextInput", "bindings": {"escape": "fern::MinimizeWindow"}}]"#;
    cx.update(|cx| {
        theme::init(cx);
        let errors = crate::keymap::load_with_user(&assets::Assets, Some(user_keymap), cx).unwrap();
        assert!(errors.is_empty(), "keymap errors: {errors:?}");
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));

    // 1. Focus is initially in quick-add TextInput: Esc blurs to task list without minimizing.
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        assert!(!app.read(cx).todo.focus_handle(cx).is_focused(window));
        assert_eq!(app.read(cx).minimized_count, 0);
    });

    // 2. When a transient overlay (notices popover) is open, Esc closes it instead of minimizing.
    cx.update(|_, cx| shell(&app, cx).update(cx, |shell, cx| shell.set_notices_open(true, cx)));
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| {
        assert!(!app.read(cx).shell.read(cx).notices_open());
        assert_eq!(app.read(cx).minimized_count, 0);
    });

    // 3. When no TextInput or transient UI is active, Esc triggers MinimizeWindow.
    cx.simulate_keystrokes("escape");
    cx.update(|_, cx| assert_eq!(app.read(cx).minimized_count, 1));
}

#[gpui::test]
fn window_close_and_quit_finish_the_calendar_draft(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = cx.add_window_view(|window, cx| {
        let app = AppView::new(store.clone(), true, window, cx);
        app.shell.update(cx, |shell, cx| shell.select(Section::Calendar, window, cx));
        app
    });
    cx.update(|window, cx| AppView::register_window_actions(window.window_handle().downcast().unwrap(), cx));
    cx.simulate_resize(gpui::size(px(1200.), px(650.)));

    for (index, (title, action)) in [
        ("Native close", None),
        ("Quit action", Some(Box::new(Quit) as Box<dyn gpui::Action>)),
        ("Close action", Some(Box::new(CloseWindow) as Box<dyn gpui::Action>)),
    ].into_iter().enumerate() {
        let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
        cx.simulate_click(add, gpui::Modifiers::default());
        cx.simulate_input(title);
        assert_eq!(store.tasks().unwrap().len(), index);

        if let Some(action) = action {
            cx.update(|window, cx| window.dispatch_action(action, cx));
        } else {
            assert!(cx.simulate_close());
        }

        let tasks = store.tasks().unwrap();
        assert_eq!(tasks.len(), index + 1);
        assert!(tasks.iter().any(|task| task.title == title));
    }
}

#[gpui::test]
fn tray_quit_finishes_the_calendar_draft(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (_, cx) = cx.add_window_view(|window, cx| {
        let app = AppView::new(store.clone(), true, window, cx);
        app.shell.update(cx, |shell, cx| shell.select(Section::Calendar, window, cx));
        app
    });
    let (tx, rx) = futures::channel::mpsc::unbounded();
    cx.update(|window, cx| {
        crate::tray::connect(rx, window.window_handle().downcast().unwrap(), store.clone(), cx);
    });
    cx.simulate_resize(gpui::size(px(1200.), px(650.)));

    let add = cx.debug_bounds("calendar-add-frame").unwrap().center();
    cx.simulate_click(add, gpui::Modifiers::default());
    cx.simulate_input("Tray quit");
    assert!(store.tasks().unwrap().is_empty());

    tx.unbounded_send(crate::tray::TrayAction::Quit).unwrap();
    cx.run_until_parked();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Tray quit");
}

#[gpui::test]
fn settings_scroll_below_the_header_in_a_short_window(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, ScrollDelta, ScrollWheelEvent, TouchPhase, point, size};

    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));
    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            app.settings.unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_resize(size(px(900.), px(400.)));
    settings_window.update(&mut settings_cx, |settings, _, cx| {
        settings.set_page(settings_window::Page::More, cx);
    }).unwrap();
    let header = settings_cx.debug_bounds("settings-header").unwrap();
    let page = settings_cx.debug_bounds("settings-page").unwrap();
    let language = settings_cx.debug_bounds("settings-language").unwrap();
    assert_eq!(header.top(), px(0.));
    assert_eq!(page.top(), header.bottom());
    assert!(page.bottom() <= px(400.));
    assert!(language.top() >= page.top());

    let position = page.center();
    let modifiers = Modifiers::default();
    settings_cx.simulate_mouse_move(position, None, modifiers);
    settings_cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-160.))),
        modifiers,
        touch_phase: TouchPhase::Moved,
    });
    assert!(settings_cx.debug_bounds("settings-language").unwrap().top() < language.top());
    assert_eq!(settings_cx.debug_bounds("settings-header"), Some(header));

    for page in [settings_window::Page::SmartList, settings_window::Page::More] {
        settings_window.update(&mut settings_cx, |settings, _, cx| settings.set_page(page, cx)).unwrap();
    }
    assert_eq!(settings_cx.debug_bounds("settings-language"), Some(language));
}

#[gpui::test]
fn settings_window_is_separate_single_instance_and_updates_main_window_live(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), true, window, cx));

    let first = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            app.settings.unwrap()
        })
    });
    cx.update(|_, cx| assert_eq!(cx.windows().len(), 2));
    assert!(cx.debug_bounds("settings-header").is_none(), "settings must not render inside the main window");

    // Opening settings again reuses the existing window instead of spawning a second one.
    let second = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            app.settings.unwrap()
        })
    });
    assert_eq!(first, second);
    cx.update(|_, cx| assert_eq!(cx.windows().len(), 2));

    // Changing a feature in the separate Settings window updates the main window live while
    // keeping Settings open.
    let mut settings_cx = gpui::VisualTestContext::from_window(first.into(), cx);
    first.update(&mut settings_cx, |settings, _, cx| {
        settings.set_page(settings_window::Page::Features, cx);
    }).unwrap();
    cx.update(|window, cx| shell(&app, cx).update(cx, |shell, cx| assert!(shell.select(Section::Calendar, window, cx))));
    let calendar_toggle = settings_cx.debug_bounds("settings-feature-0").unwrap();
    settings_cx.simulate_click(calendar_toggle.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert!(!app.read(cx).shell.read(cx).features().calendar);
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::Tasks);
        assert!(app.read(cx).settings.is_some());
        assert_eq!(cx.windows().len(), 2);
    });

    // Clicking Shortcuts in Settings switches to Page::Shortcuts inside the Settings window.
    let shortcuts_item = settings_cx.debug_bounds("settings-shortcuts").unwrap();
    settings_cx.simulate_click(shortcuts_item.center(), gpui::Modifiers::default());
    cx.update(|_, cx| {
        assert!(app.read(cx).settings.is_some());
        assert_eq!(cx.windows().len(), 2);
        let page = first.read_with(cx, |settings, _| settings.current_page()).unwrap();
        assert_eq!(page, settings_window::Page::Shortcuts);
    });
    assert!(settings_cx.debug_bounds("settings-shortcuts-page").is_some());

    // Closing Settings via native close clears AppView::settings.
    assert!(settings_cx.simulate_close());
    // `simulate_close` only runs `on_window_should_close`; mirror the OS removing the window.
    first.update(&mut settings_cx, |_, window, _| window.remove_window()).unwrap();
    cx.update(|_, cx| {
        assert!(app.read(cx).settings.is_none());
        assert_eq!(cx.windows().len(), 1);
    });

    // ShowShortcuts opens Settings directly on Page::Shortcuts.
    let shortcuts_win = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Shortcuts, window, cx);
            app.settings.unwrap()
        })
    });
    cx.update(|_, cx| {
        let page = shortcuts_win.read_with(cx, |settings, _| settings.current_page()).unwrap();
        assert_eq!(page, settings_window::Page::Shortcuts);
    });
    let mut reopened_cx = gpui::VisualTestContext::from_window(shortcuts_win.into(), cx);
    assert!(reopened_cx.simulate_close());
    shortcuts_win.update(&mut reopened_cx, |_, window, _| window.remove_window()).unwrap();
    cx.update(|_, cx| {
        assert!(app.read(cx).settings.is_none());
        assert_eq!(cx.windows().len(), 1);
    });

    // Reopen Settings and verify closing the main window also closes the Settings window.
    cx.update(|window, cx| app.update(cx, |app, cx| app.open_settings(None, window, cx)));
    cx.update(|_, cx| {
        assert!(app.read(cx).settings.is_some());
        assert_eq!(cx.windows().len(), 2);
    });
    assert!(cx.simulate_close());
    cx.update(|_, cx| {
        assert!(app.read(cx).settings.is_none());
        assert_eq!(cx.windows().len(), 1);
    });
}

#[gpui::test]
fn title_bar_overlays_full_height_columns_above_header_controls(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Check merged title bar").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.update(|_, cx| {
        let todo = app.read(cx).todo.clone();
        todo.update(cx, |todo, cx| todo.select(task.id, cx));
    });

    let bar = cx.debug_bounds("title-bar").unwrap();
    let sidebar = cx.debug_bounds("sidebar").unwrap();
    let lists = cx.debug_bounds("lists-column").unwrap();
    let sort = cx.debug_bounds("task-sort-menu-trigger").unwrap();
    let priority = cx.debug_bounds("task-detail-priority").unwrap();
    assert_eq!(bar.top(), px(0.));
    assert_eq!(bar.bottom(), cx.update(|window, cx| title_bar::height(window, cx)));
    assert_eq!(sidebar.top(), px(0.));
    assert_eq!(sidebar.bottom(), px(700.));
    assert_eq!(lists.top(), px(0.));
    assert_eq!(lists.bottom(), px(700.));
    assert!(sort.top() >= bar.bottom());
    assert!(priority.top() >= bar.bottom());

    cx.update(|window, cx| shell(&app, cx).update(cx, |shell, cx| assert!(shell.select(Section::Calendar, window, cx))));
    let more = cx.debug_bounds("calendar-more-button").unwrap();
    assert!(more.top() >= bar.bottom());

    cx.update(|window, cx| shell(&app, cx).update(cx, |shell, cx| assert!(shell.select(Section::Matrix, window, cx))));
    let matrix_more = cx.debug_bounds("matrix-header-menu-trigger").unwrap();
    assert!(matrix_more.top() >= bar.bottom());
}

#[gpui::test]
fn tray_focus_starts_pomo_and_stopwatch_without_switching_section(cx: &mut gpui::TestAppContext) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    // Starting Pomo from tray starts a countdown timer while keeping the main section unchanged.
    cx.update(|_, cx| app.update(cx, |app, cx| app.start_focus_from_tray(false, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = app.read(cx);
        assert_eq!(view.shell.read(cx).section(), &Section::Tasks);
        let now = chrono::Local::now().timestamp_millis();
        let (_, _, running, paused) = view.shell.read(cx).focus.read(cx).clock_state(now, i18n::t(cx));
        assert!(running);
        assert!(!paused);
    });

    // Starting Stopwatch switches the timer to stopwatch mode and runs it.
    cx.update(|_, cx| app.update(cx, |app, cx| app.start_focus_from_tray(true, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let view = app.read(cx);
        assert_eq!(view.shell.read(cx).section(), &Section::Tasks);
        let now = chrono::Local::now().timestamp_millis();
        let (clock, _, running, paused) = view.shell.read(cx).focus.read(cx).clock_state(now, i18n::t(cx));
        assert!(running);
        assert!(!paused);
        assert!(clock.starts_with("00:"), "expected stopwatch starting at 00:.., got {clock}");
    });
}

#[test]
fn format_sync_error_localizes_protocol_and_e2ee_and_redacts_secrets() {
    let mismatch = anyhow::Error::new(fern_core::sync::IncompatibleProtocol {
        client: 2,
        server: 5,
        min_server: 3,
    });
    for locale in [i18n::Locale::En, i18n::Locale::Ru, i18n::Locale::ZhCn] {
        let strings = locale.strings();
        let locked = anyhow::Error::new(desktop_common::sync::CloudApiError::NotSignedIn)
            .context("background Cloud sync");
        assert_eq!(format_sync_error(&locked, strings), strings.cloud_reauth_hint);
        let msg = format_sync_error(&mismatch, strings);
        assert!(msg.contains("v2") && msg.contains("v5"), "{locale:?}: {msg}");
        assert!(!msg.contains("{client}") && !msg.contains("{server}"));

        let req = anyhow::Error::new(fern_core::e2ee::E2eeError::PassphraseRequired);
        assert_eq!(format_sync_error(&req, strings), strings.sync_e2ee_passphrase_required);

        let wrong = anyhow::Error::new(fern_core::e2ee::E2eeError::WrongPassphrase);
        assert_eq!(format_sync_error(&wrong, strings), strings.sync_e2ee_wrong_passphrase);
    }

    let leaky = anyhow::anyhow!(
        "POST https://private.example.org:8443/sync failed: Bearer tok_secret_99 passphrase=my-pass"
    );
    let redacted = format_sync_error(&leaky, &i18n::EN);
    assert!(redacted.contains("https://<redacted-host>"), "{redacted}");
    assert!(!redacted.contains("private.example.org"), "{redacted}");
    assert!(!redacted.contains("tok_secret_99"), "{redacted}");
    assert!(!redacted.contains("my-pass"), "{redacted}");
}

#[gpui::test]
fn complete_sync_updates_live_sync_status_global_with_localized_error(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        cx.set_global(i18n::CurrentLocale(i18n::Locale::En));
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));

    cx.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.complete_sync(
                Err(anyhow::Error::new(fern_core::e2ee::E2eeError::WrongPassphrase)),
                cx,
            );
        });
    });
    cx.update(|_, cx| {
        let live = &cx.global::<crate::LiveSyncStatus>().0;
        assert_eq!(
            live,
            &crate::sync::SyncStatus::Failed(i18n::EN.sync_e2ee_wrong_passphrase.to_owned())
        );
    });
}

#[gpui::test]
fn plugin_bus_nav_actions_and_rail_reordering_work_with_plugins(cx: &mut gpui::TestAppContext) {
    use desktop_common::plugin_bus::PluginSidebarViewSpec;

    cx.update(|cx| {
        theme::init(cx);
        let _ = crate::keymap::load_default(&assets::Assets, cx);
        PluginBus::update(cx, |bus| {
            bus.sidebar_views.push(PluginSidebarViewSpec {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
                title: "Demo Panel".into(),
                icon_svg: None,
            });
        });
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let task = store.add_task("Bus task").unwrap();
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store.clone(), false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    // PluginBus OpenPluginView and OpenTask drain and dispatch cleanly.
    cx.update(|_, cx| {
        PluginBus::update(cx, |bus| {
            bus.pending_nav.push_back(PluginNavAction::OpenPluginView {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
            });
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            app.read(cx).shell.read(cx).section(),
            &Section::Plugin {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
            }
        );
        assert!(app.read(cx).shell.read(cx).plugin_page_ids().contains(&("demo".into(), "panel".into())));
        PluginBus::update(cx, |bus| {
            bus.pending_nav.push_back(PluginNavAction::OpenTask(task.id));
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(app.read(cx).shell.read(cx).section(), &Section::Tasks));
}

#[gpui::test]
fn settings_window_reopen_while_closing_spawns_fresh_window_and_ignores_stale_dismiss(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(theme::init);
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));

    let first = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings(None, window, cx);
            app.settings.unwrap()
        })
    });

    // Start closing the first Settings window (`closing = true`, deferred `remove_window()`),
    // then immediately reopen before deferred removal executes.
    let second = cx.update(|window, cx| {
        first
            .update(cx, |settings, settings_win, cx| {
                settings.close(settings_win, cx);
            })
            .unwrap();
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Plugins, window, cx);
            app.settings.unwrap()
        })
    });
    assert_ne!(first, second, "must not reuse a closing SettingsWindow handle");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).settings, Some(second));
        assert_eq!(
            second.read_with(cx, |s, _| s.current_page()).unwrap(),
            settings_window::Page::Plugins
        );
    });
}

#[gpui::test]
fn open_plugin_view_validates_target_and_escape_dismisses_plugin_modal_first(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        let _ = crate::keymap::load_default(&assets::Assets, cx);
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));

    // Unknown plugin view target must be ignored (not switched to).
    cx.update(|_, cx| {
        PluginBus::update(cx, |bus| {
            bus.pending_nav.push_back(PluginNavAction::OpenPluginView {
                plugin_id: "nonexistent".into(),
                view_id: "ghost".into(),
            });
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::Tasks);
        assert!(app.read(cx).shell.read(cx).plugin_page_ids().is_empty());
    });

    // Open a plugin modal while notices popover is also open -> Escape closes modal first.
    cx.update(|_, cx| {
        use desktop_common::plugin_bus::{PluginModalKind, PluginModalSpec};
        shell(&app, cx).update(cx, |shell, cx| shell.set_notices_open(true, cx));
        PluginBus::update(cx, |bus| {
            bus.open_modal(PluginModalSpec {
                plugin_id: "demo".into(),
                view_id: "panel".into(),
                title: "Confirm".into(),
                kind: PluginModalKind::Confirm {
                    body: "Proceed?".into(),
                    request_id: 7,
                },
            });
        });
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(cx.global::<PluginBus>().active_modal.is_none());
        assert!(app.read(cx).shell.read(cx).notices_open(), "notices must remain open after Escape closes modal");
    });
}

#[gpui::test]
fn life_clock_title_bar_appearance_tracks_palette_section_and_statistics(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });

    // Entering Life Clock in default Classic B&W mode sets Light caption appearance.
    cx.update(|window, cx| {
        shell(&app, cx).update(cx, |shell, cx| assert!(shell.select(Section::LifeClock, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::LifeClock);
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    // Opening Statistics over Life Clock resets caption appearance; closing restores it.
    cx.update(|window, cx| shell(&app, cx).update(cx, |shell, cx| shell.open_statistics(window, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).shell.read(cx).statistics_open());
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(!app.read(cx).shell.read(cx).statistics_open());
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    // Switching to FernTheme clears the light override; switching back to Classic restores it.
    cx.update(|_, cx| {
        let lc = app.read(cx).shell.read(cx).life_clock.clone();
        lc.update(cx, |view, cx| view.dev_set_palette(life_clock_ui::LifeClockPaletteMode::FernTheme, cx));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
    cx.update(|_, cx| {
        let lc = app.read(cx).shell.read(cx).life_clock.clone();
        lc.update(cx, |view, cx| view.dev_set_palette(life_clock_ui::LifeClockPaletteMode::Classic, cx));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    // Leaving Life Clock clears the override.
    cx.update(|window, cx| {
        shell(&app, cx).update(cx, |shell, cx| assert!(shell.select(Section::Tasks, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
}

#[gpui::test]
fn disabling_life_clock_feature_falls_back_to_task_section(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(700.)));
    cx.run_until_parked();

    assert!(cx.debug_bounds("section-life-clock").is_some());
    cx.update(|window, cx| {
        shell(&app, cx).update(cx, |shell, cx| assert!(shell.select(Section::LifeClock, window, cx)));
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::LifeClock);
        assert_eq!(
            app.read(cx).title_bar.read(cx).caption_appearance(),
            Some(theme::Appearance::Light)
        );
    });

    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Features, window, cx);
            app.settings.unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_resize(gpui::size(px(900.), px(780.)));
    settings_cx.run_until_parked();

    let life_clock_toggle = settings_cx.debug_bounds("settings-feature-5").unwrap();
    settings_cx.simulate_click(life_clock_toggle.center(), gpui::Modifiers::default());
    settings_cx.run_until_parked();
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert!(!app.read(cx).shell.read(cx).features().life_clock);
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::Tasks);
        assert_eq!(app.read(cx).title_bar.read(cx).caption_appearance(), None);
    });
    assert!(cx.debug_bounds("section-life-clock").is_none());
}

#[gpui::test]
fn horizons_section_in_rail_and_disabling_feature_falls_back_cleanly(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
    cx.simulate_resize(gpui::size(px(1200.), px(760.)));
    cx.run_until_parked();

    // Horizons has its own left-rail icon and renders full-width without the Tasks lists column.
    let horizons_icon = cx
        .debug_bounds("section-horizons")
        .expect("Horizons rail icon must appear when features.horizons is enabled");
    cx.update(|_, cx| assert!(desktop_common::ActivePreferences::get(cx).horizons_enabled));

    cx.simulate_click(horizons_icon.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::Horizons);
    });
    assert!(cx.debug_bounds("lists-column").is_none());
    assert!(cx.debug_bounds("horizons-view").is_some());
    assert!(cx.debug_bounds("horizons-top-strip").is_some());

    // Turning off Settings -> Features -> Horizons syncs calendar::horizons_enabled() == false,
    // hides the left-rail icon, and falls back to Section::Tasks cleanly.
    let settings_window = cx.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.open_settings_page(settings_window::Page::Features, window, cx);
            app.settings.unwrap()
        })
    });
    let mut settings_cx = gpui::VisualTestContext::from_window(settings_window.into(), cx);
    settings_cx.simulate_resize(gpui::size(px(900.), px(880.)));
    settings_cx.run_until_parked();

    let horizons_toggle = settings_cx.debug_bounds("settings-feature-6").unwrap();
    settings_cx.simulate_click(horizons_toggle.center(), gpui::Modifiers::default());
    settings_cx.run_until_parked();
    cx.run_until_parked();

    cx.update(|_, cx| {
        assert!(!app.read(cx).shell.read(cx).features().horizons);
        assert!(!desktop_common::ActivePreferences::get(cx).horizons_enabled);
        assert_eq!(app.read(cx).shell.read(cx).section(), &Section::Tasks);
    });
    assert!(cx.debug_bounds("section-horizons").is_none());
    assert!(cx.debug_bounds("horizons-view").is_none());

    // Re-enabling Features -> Horizons restores the rail icon and calendar::horizons_enabled() == true.
    let horizons_toggle = settings_cx.debug_bounds("settings-feature-6").unwrap();
    settings_cx.simulate_click(horizons_toggle.center(), gpui::Modifiers::default());
    settings_cx.run_until_parked();
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(app.read(cx).shell.read(cx).features().horizons);
        assert!(desktop_common::ActivePreferences::get(cx).horizons_enabled);
    });
    assert!(cx.debug_bounds("section-horizons").is_some());
}

mod ux_perf_tests {
    use super::*;

    #[gpui::test]
    fn unconfigured_sync_skips_background_polling_and_leaves_status_off_with_db_path(
        cx: &mut gpui::TestAppContext,
    ) {
        let dir = std::env::temp_dir().join(format!("fern-sync-idle-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("tasks.db");
        let store = Rc::new(Store::open(&db_path).unwrap());
        cx.update(|cx| {
            theme::init(cx);
            cx.set_global(crate::DbPath(db_path.clone()));
        });
        let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, false, window, cx));
        cx.run_until_parked();

        cx.update(|_, cx| {
            let view = app.read(cx);
            assert!(!view.has_sync_config);
            assert!(view.sync_task.is_none());
            assert_eq!(view.sync, crate::sync::SyncStatus::Off);
        });

        // Manual sync_now when unconfigured must stay Off without starting background work.
        cx.update(|_, cx| app.update(cx, |app, cx| app.sync_now(cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(app.read(cx).sync, crate::sync::SyncStatus::Off);
        });

        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn sync_exchange_performs_paginated_pull_and_outbound_push() {
    let store = Store::open_in_memory().unwrap();
    store.add_task("Local task").unwrap();

    let mut seen_requests: Vec<serde_json::Value> = Vec::new();
    let mut call_ix = 0usize;
    let outcome = desktop_sync::exchange::run_sync_exchange(
        &store,
        desktop_sync::exchange::SyncPeer::Cloud,
        None,
        |body| {
            seen_requests.push(body.clone());
            call_ix += 1;
            if call_ix == 1 {
                Ok(serde_json::json!({
                    "protocol": fern_core::sync::SYNC_PROTOCOL_VERSION,
                    "position": 1,
                    "has_more": true,
                    "changes": []
                }))
            } else {
                Ok(serde_json::json!({
                    "protocol": fern_core::sync::SYNC_PROTOCOL_VERSION,
                    "position": call_ix as i64,
                    "has_more": false,
                    "changes": []
                }))
            }
        },
        |_| true,
    )
    .unwrap()
    .expect("sync valid");
    let _ = outcome;

    assert_eq!(seen_requests.len(), 2);
    assert!(seen_requests.iter().all(|body| body.get("limit").is_none()));
    assert!(
        !seen_requests[0]["changes"].as_array().unwrap().is_empty(),
        "first request must push local task changes"
    );
    assert_eq!(seen_requests[1]["since"].as_i64(), Some(1));
    assert!(seen_requests[1]["changes"].as_array().unwrap().is_empty());
}

#[gpui::test]
fn toggle_fullscreen_updates_window_state_without_overwriting_saved_bounds(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let (app, cx) = cx.add_window_view(|window, cx| AppView::new(store, true, window, cx));
    cx.run_until_parked();

    let saved_before = cx.update(|window, cx| {
        assert!(!window.is_fullscreen());
        app.read(cx).last_window_state.clone()
    });

    // Dispatching ToggleFullscreen enters fullscreen and skips clobbering saved windowed bounds.
    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.toggle_fullscreen(&crate::actions::ToggleFullscreen, window, cx);
        });
        assert!(window.is_fullscreen());
        app.update(cx, |view, cx| {
            view.schedule_save_window_state(window, cx);
        });
        assert_eq!(app.read(cx).last_window_state, saved_before);
    });

    // Toggling again exits fullscreen cleanly.
    cx.update(|window, cx| {
        app.update(cx, |view, cx| {
            view.toggle_fullscreen(&crate::actions::ToggleFullscreen, window, cx);
        });
        assert!(!window.is_fullscreen());
    });
}

#[gpui::test]
fn project_tabs_native_close_and_quit_return_to_inactive_draft_without_submitting(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let source = store.create_list("Source").unwrap().id;
    let other = store.create_list("Other").unwrap().id;
    let cursor = store.changes_since(0).unwrap().1;
    let (app, cx) = cx.add_window_view(|window, cx| {
        let v = AppView::new(store.clone(), false, window, cx);
        v.shell.update(cx, |shell, cx| shell.show_view(fern_core::View::List(source), window, cx));
        v.todo.update(cx, |todo, cx| todo.focus_new_task(window, cx));
        v
    });
    cx.update(|window, cx| AppView::register_window_actions(window.window_handle().downcast().unwrap(), cx));
    cx.simulate_resize(gpui::size(px(960.), px(640.)));
    cx.simulate_input("Local draft");
    cx.run_until_parked();
    cx.update(|window, cx| shell(&app, cx).update(cx, |shell, cx| shell.show_view(fern_core::View::List(other), window, cx)));
    assert!(!cx.simulate_close());
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_some());
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_none());

    // A reminder can move the focus into the shell while the dialog shows.
    assert!(!cx.simulate_close());
    cx.update(|window, cx| shell(&app, cx).update(cx, |shell, cx| shell.focus_section(window, cx)));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    cx.update(|window, cx| window.dispatch_action(Box::new(Quit), cx));
    cx.run_until_parked();
    let back = cx.debug_bounds("draft-return").unwrap().center();
    cx.simulate_click(back, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    cx.update(|window, cx| app.update(cx, |app, cx| {
        assert!(app.todo.focus_handle(cx).is_focused(window));
        assert!(!app.prepare_update_exit(window, cx));
    }));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    assert!(store.tasks().unwrap().is_empty());
    assert!(store.changes_since(cursor).unwrap().0.is_empty());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let tasks = store.tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Local draft");
    assert_eq!(tasks[0].list_id, Some(source));
    cx.update(|win, cx| app.update(cx, |v, cx| assert!(v.prepare_update_exit(win, cx))));
}

#[gpui::test]
fn project_tabs_exit_prompt_click_never_commits_a_temporary_column(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        theme::init(cx);
        assert!(crate::keymap::load_default(&assets::Assets, cx).unwrap().is_empty());
    });
    let store = Rc::new(Store::open_in_memory().unwrap());
    let board = store.create_list("Board").unwrap().id;
    store.set_setting(&format!("kanban:list:{board}"), "1").unwrap();
    store.set_setting(&format!("kanban_workflow:list:{board}"), "1").unwrap();
    store.set_setting("kanban:quick_add", "0").unwrap();
    let (app, cx) = cx.add_window_view(|win, cx| {
        let v = AppView::new(store.clone(), false, win, cx);
        v.shell.update(cx, |shell, cx| shell.show_view(fern_core::View::List(board), win, cx));
        v.todo.update(cx, |todo, cx| todo.focus_new_task(win, cx));
        v
    });
    cx.simulate_resize(gpui::size(px(1100.), px(720.)));
    cx.run_until_parked();
    cx.simulate_input("Only after submit");
    cx.run_until_parked();
    cx.simulate_click(gpui::point(px(210.), px(4.)), gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.tasks().unwrap().is_empty(), "window controls cannot submit a task");
    let (tx, rx) = futures::channel::mpsc::unbounded();
    cx.update(|window, cx| crate::tray::connect(rx, window.window_handle().downcast().unwrap(), store.clone(), cx));
    tx.unbounded_send(crate::tray::TrayAction::Quit).unwrap();
    cx.run_until_parked();
    let back = cx.debug_bounds("draft-return").unwrap().center();
    cx.simulate_click(back, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(store.tasks().unwrap().is_empty());
    cx.update(|window, cx| app.update(cx, |v, cx| {
        assert!(!v.prepare_exit(ExitIntent::Close, window, cx));
        assert!(!v.prepare_exit(ExitIntent::Quit, window, cx));
    }));
    cx.run_until_parked();
    assert!(cx.debug_bounds("draft-exit-body").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(store.tasks().unwrap().is_empty());
    assert!(cx.debug_bounds("draft-exit-body").is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(store.tasks().unwrap()[0].title, "Only after submit");
}
