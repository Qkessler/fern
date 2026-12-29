//! The desktop's main window: the shared [`AppShell`] with the window frame, sync, plugins,
//! Settings in their own window and everything else only the desktop has.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use desktop_common::plugin_bus::PluginBus;
use fern_core::{Store, link::DeepLink};
use gpui::Focusable as _;
use plugin_ui::{PluginHost, render_plugin_overlays};
use ui::prelude::*;

mod draft_exit;
use draft_exit::ExitIntent;
mod platform;
mod plugins;
mod sync_loop;

use crate::actions::{CloseWindow, Quit, ToggleFullscreen};
use app_shell::{AppShell, Section, ShellEvent, cloud_needs_sign_in};
use crate::i18n;
use crate::release_notes::{self, ReleaseNotes};
use crate::reminders;
use crate::settings_window::{self, SettingsEvent, SettingsWindow};
use crate::title_bar::{self, ShowReleaseNotes, TitleBar};
use platform::DesktopPlatform;

/// Handles Escape for an active plugin modal: closes any open `Select` popover inside a `View`
/// modal first, otherwise dismisses the modal via `plugin_ui::dismiss_active_plugin_modal`
/// (resolving pending `Confirm`/`Prompt` promises, unmounting `"__modal__"` handlers, and
/// bumping `modal_generation`).
pub(crate) fn dismiss_plugin_modal(cx: &mut App) -> bool {
    plugin_ui::handle_plugin_modal_escape(cx)
}

pub struct AppView {
    pub(crate) store: Rc<Store>,
    pub(crate) shell: gpui::Entity<AppShell>,
    /// The shell's own. The shell can't be read while it asks the platform for something.
    todo: gpui::Entity<todo_ui::TodoView>,
    window_handle: Option<gpui::WindowHandle<Self>>,
    title_bar: gpui::Entity<TitleBar>,
    draft_exit: Option<draft_exit::DraftExit>,
    sync: crate::sync::SyncStatus,
    sync_task: Option<gpui::Task<()>>,
    sync_generation: u64,
    cloud_sse_stop: Option<Arc<AtomicBool>>,
    cloud_sse_task: Option<gpui::Task<()>>,
    cloud_push_debounce: Option<gpui::Task<()>>,
    /// Cached `store.sync_mode() != SyncMode::Off` so `render` never queries SQLite every frame.
    pub(crate) has_sync_config: bool,
    /// Cached tray tooltip derived from `focus.running_clock()` so unchanged notifications
    /// skip redundant Win32 `Shell_NotifyIconW` calls and full `AppView` re-renders.
    last_tray_tooltip: String,
    pub(crate) settings: Option<gpui::WindowHandle<SettingsWindow>>,
    _modal_escape_sub: gpui::Subscription,
    last_window_state: Option<desktop_common::window_state::MainWindowState>,
    window_bounds_save_task: Option<gpui::Task<()>>,
    #[cfg(test)]
    minimized_count: usize,
}

impl AppView {
    pub fn try_quit(main_window: gpui::WindowHandle<Self>, cx: &mut App) -> bool {
        let can_quit = main_window
            .update(cx, |view, window, cx| {
                let ok = view.prepare_exit(ExitIntent::Quit, window, cx);
                if !ok {
                    crate::tray::restore_main_window();
                    window.activate_window();
                } else {
                    view.flush_window_state(cx);
                    view.unmount_all_plugin_views(cx);
                    view.close_settings(cx);
                }
                ok
            })
            .unwrap_or(true);
        if !can_quit {
            return false;
        }
        crate::shutdown::AppShutdown::run_once(cx);
        cx.quit();
        true
    }

    pub fn register_window_actions(main_window: gpui::WindowHandle<Self>, cx: &mut App) {
        // Action dispatch may be using the active window. Wait until GPUI has put it back.
        cx.on_action(move |_: &CloseWindow, cx| {
            let target = cx.active_window().unwrap_or_else(|| main_window.into());
            cx.defer(move |cx| {
                if target == main_window.into() {
                    let _ = main_window.update(cx, |view, window, cx| {
                        if crate::tray::hide_to_tray() {
                            return;
                        }
                        if view.prepare_exit(ExitIntent::Close, window, cx) {
                            view.shutdown_for_main_window_close(cx);
                            window.remove_window();
                        }
                    });
                } else if let Some(settings) = target.downcast::<SettingsWindow>() {
                    let _ = settings.update(cx, |settings, window, cx| settings.close(window, cx));
                } else if let Some(sticky) = target.downcast::<crate::sticky_note::StickyNote>() {
                    // StickyNote handles CloseWindow itself when focused; if Ctrl+W bubbles here
                    // while unfocused, forget it before removing its window across every OS.
                    let _ = sticky.update(cx, |note, window, cx| note.close_and_forget(window, cx));
                } else {
                    let _ = target.update(cx, |_, window, _| window.remove_window());
                }
            });
        });
        cx.on_action(move |_: &Quit, cx| {
            cx.defer(move |cx| {
                Self::try_quit(main_window, cx);
            });
        });
    }

    #[cfg(test)]
    pub fn new(store: Rc<Store>, first_start: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial_prefs = store.preferences().unwrap_or_default();
        Self::new_with_preferences(store, initial_prefs, first_start, window, cx)
    }

    pub fn new_with_preferences(
        store: Rc<Store>,
        initial_prefs: fern_core::Preferences,
        first_start: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let app_view = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            #[cfg(not(windows))]
            if crate::tray::hide_to_tray() {
                return false;
            }
            app_view.update(cx, |view, cx| {
                if !view.prepare_exit(ExitIntent::Close, window, cx) {
                    return false;
                }
                view.shutdown_for_main_window_close(cx);
                true
            }).unwrap_or(true)
        });
        let window_handle = window.window_handle().downcast::<Self>();
        let platform = Rc::new(DesktopPlatform::new(cx.weak_entity(), window_handle));
        let shell = cx.new(|cx| AppShell::new(store.clone(), &initial_prefs, platform, window, cx));
        cx.subscribe_in(&shell, window, |this, _, event: &ShellEvent, window, cx| match event {
            ShellEvent::OpenSettings { page, notes } => this.open_settings_at(notes.clone(), *page, window, cx),
            ShellEvent::SyncRequested => this.sync_or_sign_in(window, cx),
            ShellEvent::RunPluginCommand { plugin_id, command_id, arg } => {
                PluginHost::run_command_async(plugin_id.clone(), command_id.clone(), arg.clone(), cx);
            }
        })
        .detach();
        cx.observe(&shell, |this, _, cx| this.sync_title_bar_appearance(cx)).detach();
        let todo = shell.read(cx).todo.clone();
        let focus = shell.read(cx).focus.clone();
        cx.observe(&focus, |this, focus, cx| {
            let tip = match focus.read(cx).running_clock() {
                Some((clock, true)) => format!("Fern — {clock} (Paused)"),
                Some((clock, false)) => format!("Fern — {clock}"),
                None => "Fern".to_owned(),
            };
            if this.last_tray_tooltip != tip {
                crate::tray::set_tooltip(&tip);
                this.last_tray_tooltip = tip;
            }
        })
        .detach();
        let has_sync_config =
            !matches!(store.sync_mode(), Ok(fern_core::sync::SyncMode::Off) | Err(_));
        // Development builds can share the user database and must leave its update notice intact.
        let update_notice = if cfg!(all(debug_assertions, not(test))) {
            None
        } else {
            release_notes::take_update_notice(&store, first_start)
                .unwrap_or_else(|err| {
                    desktop_common::logging::log_error("app", format!("failed to read the update notification: {err:#}"));
                    None
                })
                .map(Rc::new)
        };
        let title_bar = cx.new(TitleBar::new);
        cx.subscribe_in(&title_bar, window, |this, _, ShowReleaseNotes(notes), window, cx| {
            this.open_settings(Some(notes.clone()), window, cx);
        })
        .detach();
        shell.update(cx, |shell, cx| shell.set_update_notice(update_notice, cx));
        let menu_shell = shell.clone();
        cx.observe_global::<crate::tray::TrayPrefs>(move |_, cx| menu_shell.update(cx, |_, cx| cx.notify())).detach();
        cx.observe_global::<PluginBus>(|this, cx| {
            this.on_plugin_bus_changed(cx);
        })
        .detach();
        cx.observe_global::<i18n::CurrentLocale>(|_, cx| {
            let code = cx.global::<i18n::CurrentLocale>().0.code().to_owned();
            PluginHost::set_appearance(Some(code), None, cx);
        })
        .detach();
        cx.observe_global::<desktop_common::data_version::DataVersion>(|this, cx| {
            this.schedule_cloud_push_debounce(cx);
        })
        .detach();
        cx.observe_global::<desktop_common::sync::LiveCloudSnapshot>(|this, cx| {
            // Settings can discover a missing vault before the sync worker does.
            if cloud_needs_sign_in(cx)
                && (this.cloud_sse_task.is_some() || this.sync_task.is_some() || this.cloud_push_debounce.is_some())
            {
                this.handle_cloud_session_expired(cx);
            }
            cx.notify();
        })
        .detach();
        let _modal_escape_sub = cx.intercept_keystrokes(|event, _window, cx| {
            if event.keystroke.key == "escape"
                && !event.keystroke.modifiers.modified()
                && dismiss_plugin_modal(cx)
            {
                cx.stop_propagation();
            }
        });
        // Mutated only by the debug-build dev state below.
        #[cfg_attr(not(debug_assertions), allow(unused_mut))]
        let mut this = Self {
            title_bar,
            store,
            shell,
            todo,
            window_handle,
            draft_exit: None,
            sync: crate::sync::SyncStatus::Off,
            sync_task: None,
            sync_generation: 0,
            cloud_sse_stop: None,
            cloud_sse_task: None,
            cloud_push_debounce: None,
            has_sync_config,
            last_tray_tooltip: "Fern".to_owned(),
            settings: None,
            _modal_escape_sub,
            last_window_state: (!window.is_fullscreen()).then(|| desktop_common::window_state::capture(window)),
            window_bounds_save_task: None,
            #[cfg(test)]
            minimized_count: 0,
        };
        cx.observe_window_bounds(window, |this, window, cx| {
            this.schedule_save_window_state(window, cx);
            this.title_bar.update(cx, |_, cx| cx.notify());
        })
        .detach();
        let reminded = this.store.clone();
        let reminded_window = window.window_handle();
        this.shell.update(cx, |_, cx| reminders::start(reminded, reminded_window, cx));
        cx.set_global(crate::LiveSyncStatus(this.sync.clone()));
        this.start_sync(cx);
        settings_window::apply(&initial_prefs, window, cx);
        // "Follow System Dark Mode" tracks the system's appearance while the app runs.
        cx.observe_window_appearance(window, |this, window, cx| {
            let preferences = this.store.preferences().unwrap_or_default();
            if preferences.theme.mode == fern_core::ThemeMode::System {
                settings_window::apply(&preferences, window, cx);
            }
        })
        .detach();
        #[cfg(debug_assertions)]
        crate::dev_state::apply(&mut this, window, cx);
        this.show_sync_status(cx);
        this.sync_title_bar_appearance(cx);
        this
    }

    fn schedule_save_window_state(&mut self, window: &Window, cx: &mut Context<Self>) {
        if desktop_common::is_dev_state() || window.is_fullscreen() {
            return;
        }
        let state = desktop_common::window_state::capture(window);
        self.last_window_state = Some(state.clone());
        let store = self.store.clone();
        self.window_bounds_save_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            desktop_common::window_state::save(&store, &state);
        }));
    }

    fn flush_window_state(&mut self, cx: &App) {
        self.shell.read(cx).todo.read(cx).save_tab_session();
        self.window_bounds_save_task = None;
        if let Some(state) = &self.last_window_state {
            desktop_common::window_state::save(&self.store, state);
        }
    }

    fn shutdown_for_main_window_close(&mut self, cx: &mut Context<Self>) {
        self.stop_cloud_realtime(cx);
        self.flush_window_state(cx);
        self.unmount_all_plugin_views(cx);
        self.close_settings(cx);
        PluginHost::shutdown(cx);
    }

    pub fn prepare_for_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.prepare_to_leave_calendar(window, cx);
        self.shutdown_for_main_window_close(cx);
    }

    fn prepare_to_leave_calendar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.shell.update(cx, |shell, cx| shell.prepare_to_leave_calendar(window, cx))
    }

    fn unmount_all_plugin_views(&mut self, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.unmount_plugin_pages(cx));
    }

    pub(crate) fn reload_from_external(&mut self, cx: &mut Context<Self>) {
        crate::sticky_note::data_changed(cx.entity_id(), cx);
        self.reload_all(cx);
    }

    pub(crate) fn sync_title_bar_appearance(&self, cx: &mut Context<Self>) {
        let appearance = self.shell.read(cx).caption_appearance(cx);
        self.title_bar
            .update(cx, |bar, cx| bar.set_caption_appearance(appearance, cx));
    }

    pub fn open_task(&mut self, task: fern_core::Id, window: &mut Window, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.open_task(task, window, cx));
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(settings) = self.settings.take() {
            self.shell.update(cx, |shell, cx| shell.set_settings_open(false, cx));
            let _ = settings.update(cx, |settings, window, cx| settings.close_now(window, cx));
        }
    }

    fn apply_settings_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shell.update(cx, |shell, cx| shell.apply_settings_changes(window, cx));
        self.has_sync_config =
            !matches!(self.store.sync_mode(), Ok(fern_core::sync::SyncMode::Off) | Err(_));
        self.sync_generation = self.sync_generation.wrapping_add(1);
        self.refresh_cloud_snapshot_from_store(cx);
        if self.has_sync_config {
            self.start_sync(cx);
        } else {
            self.sync_task = None;
            self.stop_cloud_realtime(cx);
            if self.sync != crate::sync::SyncStatus::Off {
                self.set_sync_status(crate::sync::SyncStatus::Off, cx);
            }
        }
        self.show_sync_status(cx);
    }

    pub(crate) fn open_settings(&mut self, notes: Option<Rc<ReleaseNotes>>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(notes, None, window, cx);
    }

    fn sync_or_sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if cloud_needs_sign_in(cx) {
            self.open_settings_page(settings_window::Page::Cloud, window, cx);
        } else {
            self.sync_now(cx);
        }
    }

    pub(crate) fn open_settings_page(
        &mut self,
        page: settings_window::Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings_at(None, Some(page), window, cx);
    }

    fn open_settings_at(
        &mut self,
        notes: Option<Rc<ReleaseNotes>>,
        initial_page: Option<settings_window::Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell.update(cx, |shell, cx| {
            if notes.is_some() {
                shell.close_search(window, cx);
            }
            shell.set_account_menu(false, cx);
        });
        if let Some(settings) = self.settings {
            let reused = settings.update(cx, |settings, settings_window, cx| {
                if settings.is_closing() {
                    return false;
                }
                if let Some(notes) = notes.clone() {
                    settings.show_release_notes(notes, settings_window, cx);
                } else {
                    if let Some(page) = initial_page {
                        settings.set_page(page, cx);
                    }
                    settings_window.focus(&settings.focus_handle(cx), cx);
                }
                settings_window.activate_window();
                true
            });
            if matches!(reused, Ok(true)) {
                cx.notify();
                return;
            }
            self.settings = None;
        }
        let weak_for_sync = cx.weak_entity();
        let sync_now_cb: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
            let _ = weak_for_sync.update(cx, |this, cx| this.sync_now(cx));
        });
        let handle = match settings_window::open(
            self.store.clone(),
            notes,
            initial_page,
            sync_now_cb,
            window,
            cx,
        ) {
            Ok(handle) => handle,
            Err(err) => {
                desktop_common::logging::log_error("settings", format!("failed to open Settings: {err:#}"));
                return;
            }
        };
        if let Ok(settings) = handle.update(cx, |_, _, cx| cx.entity()) {
            cx.subscribe_in(&settings, window, move |this, _, event, window, cx| match event {
                SettingsEvent::Changed => this.apply_settings_changes(window, cx),
                SettingsEvent::Dismissed => {
                    if this.settings == Some(handle) {
                        this.settings = None;
                        this.shell.update(cx, |shell, cx| shell.set_settings_open(false, cx));
                    }
                }
            })
            .detach();
        }
        self.settings = Some(handle);
        self.shell.update(cx, |shell, cx| shell.set_settings_open(true, cx));
        cx.notify();
    }

    /// Dispatches any parsed `fern://` deep link (`task` or `plugin`).
    pub fn open_deep_link(&mut self, link: DeepLink, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            DeepLink::Task(id) => self.open_task(id, window, cx),
            DeepLink::Plugin {
                plugin_id,
                command,
                params,
            } => {
                let arg = if params.is_empty() {
                    None
                } else if params.len() == 1 && params[0].0 == "arg" {
                    Some(params[0].1.clone())
                } else {
                    let map: serde_json::Map<String, serde_json::Value> = params
                        .into_iter()
                        .map(|(k, v)| (k, serde_json::Value::String(v)))
                        .collect();
                    Some(serde_json::Value::Object(map).to_string())
                };
                PluginHost::run_command_async(plugin_id, command, arg, cx);
            }
        }
    }

    pub(super) fn toggle_fullscreen(&mut self, _: &ToggleFullscreen, window: &mut Window, cx: &mut Context<Self>) {
        window.toggle_fullscreen();
        self.title_bar.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Starts a Pomodoro (`stopwatch == false`) or stopwatch (`stopwatch == true`) from the tray
    /// without opening the main window, and opens the floating mini clock.
    pub fn start_focus_from_tray(&mut self, stopwatch: bool, cx: &mut Context<Self>) {
        let focus = self.shell.read(cx).focus.clone();
        focus.update(cx, |focus, cx| focus.start_mode(stopwatch, cx));
        crate::focus_view::focus_mini::open(focus, cx);
    }

    /// Opens or closes the floating focus mini window (global shortcut).
    pub fn toggle_focus_mini(&mut self, cx: &mut Context<Self>) {
        crate::focus_view::focus_mini::toggle(self.shell.read(cx).focus.clone(), cx);
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let root = div()
            .relative()
            .size_full()
            .bg(colors.background)
            .text_color(colors.text)
            .on_action(cx.listener(Self::toggle_fullscreen))
            .child(self.shell.clone())
            .child(self.title_bar.clone())
            .child(render_plugin_overlays(window, cx))
            .children(self.render_draft_exit(window, cx));
        title_bar::window_frame(root, window, cx)
    }
}

#[cfg(all(test, debug_assertions))]
mod tests;
