//! The page's only window: the shared app shell, with Settings and the connection form over it.

use std::rc::Rc;

use app_shell::{AppShell, ShellEvent, ShellPlatform};
use desktop_common::logging::ResultExt as _;
use desktop_common::user_themes;
use fern_core::{Store, ThemeMode};
use gpui::{Entity, Focusable as _, FocusHandle, Subscription};
use settings_ui::{Page, SettingsEvent, SettingsHost, SettingsWindow};
use ui::prelude::*;

use crate::attention_bar::AttentionBar;
use crate::connect_form::{Closed, ConnectForm};
use crate::connection::Connection;
use crate::storage::SaveState;
use crate::sync::{Problem, Sync};
use crate::sync_state::{self, OpenForm};
use crate::reminders;

/// Set once the connection form has been closed, so that it doesn't greet every visit.
const CONNECT_LATER: &str = "web_connect_later";

struct Browser;

impl ShellPlatform for Browser {
    fn has_shortcut_settings(&self) -> bool {
        false
    }
}

struct OpenSettings {
    view: Entity<SettingsWindow>,
    return_focus: Option<FocusHandle>,
    _events: Subscription,
}

pub struct WebShell {
    store: Rc<Store>,
    /// Waits for the window's first size: until then it is 0 wide, which looks like a phone.
    shell: Option<Entity<AppShell>>,
    sync: Entity<Sync>,
    settings: Option<OpenSettings>,
    form: Option<(Entity<ConnectForm>, Subscription)>,
    attention_bar: Entity<AttentionBar>,
    warns: bool,
}

impl WebShell {
    pub fn new(store: Rc<Store>, sync: Entity<Sync>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let open_form = Self::form_opener(cx);
        let attention_bar = cx.new(|cx| AttentionBar::new(sync.clone(), open_form, cx));
        let mut this = Self { store, shell: None, sync, settings: None, form: None, attention_bar, warns: false };
        this.apply_theme(window, cx);
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.store.preferences().unwrap_or_default().theme.mode == ThemeMode::System {
                this.apply_theme(window, cx);
            }
        })
        .detach();
        cx.observe(&this.sync, |this, _, cx| this.show_sync(cx)).detach();
        cx.observe_global::<SaveState>(|this, cx| this.show_warning(cx)).detach();
        let put_off = this.store.setting(CONNECT_LATER).log_err("shell").flatten().is_some();
        if this.sync.read(cx).config().is_none() && !put_off {
            this.open_form(None, window, cx);
        }
        this
    }

    fn form_opener(cx: &mut Context<Self>) -> OpenForm {
        let this = cx.weak_entity();
        Rc::new(move |problem, window, cx| {
            this.update(cx, |this, cx| this.open_form(problem, window, cx)).ok();
        })
    }

    fn open_form(&mut self, problem: Option<Problem>, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| ConnectForm::new(self.sync.clone(), problem, window, cx));
        let closed = cx.subscribe_in(&form, window, |this, _, _: &Closed, window, cx| {
            this.form = None;
            this.store.set_setting(CONNECT_LATER, "1").log_err("shell");
            if let Some(settings) = &this.settings {
                window.focus(&settings.view.focus_handle(cx), cx);
            } else if let Some(shell) = &this.shell {
                shell.update(cx, |shell, cx| shell.focus_section(window, cx));
            }
            cx.notify();
        });
        self.form = Some((form, closed));
        cx.notify();
    }

    fn mount_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shell.is_some() || window.viewport_size().width <= px(0.) {
            return;
        }
        let store = self.store.clone();
        let preferences = store.preferences().log_err("shell").unwrap_or_default();
        let shell = cx.new(|cx| {
            let shell = AppShell::new(store.clone(), &preferences, Rc::new(Browser), window, cx);
            reminders::start(store, cx);
            shell.focus.update(cx, |focus, cx| focus.run_in_page(cx));
            shell
        });
        cx.subscribe_in(&shell, window, |this, _, event, window, cx| match event {
            ShellEvent::OpenSettings { page, .. } => this.open_settings(*page, window, cx),
            ShellEvent::SyncRequested => this.sync.update(cx, |sync, cx| sync.sync_now(cx)),
            ShellEvent::RunPluginCommand { .. } => {}
        })
        .detach();
        self.shell = Some(shell);
        self.show_sync(cx);
    }

    fn open_settings(&mut self, page: Option<Page>, window: &mut Window, cx: &mut Context<Self>) {
        let return_focus = window.focused(cx);
        let open_form = Self::form_opener(cx);
        let connection = cx.new(|cx| Connection::new(self.sync.clone(), open_form, cx)).into();
        let host = SettingsHost::in_browser(connection, cx);
        let view = cx.new(|cx| SettingsWindow::embedded(self.store.clone(), host, page, window, cx));
        let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            SettingsEvent::Changed => {
                if let Some(shell) = &this.shell {
                    shell.update(cx, |shell, cx| shell.apply_settings_changes(window, cx));
                }
            }
            SettingsEvent::Dismissed => this.close_settings(window, cx),
        });
        self.settings = Some(OpenSettings { view, return_focus, _events: events });
        self.tell_shell_about_settings(cx);
    }

    fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Focusing a field again would bring up a phone's keyboard.
        if let Some(focus) = self.settings.take().and_then(|settings| settings.return_focus)
            && !ui::InputMode::of(cx).is_touch()
        {
            window.focus(&focus, cx);
        }
        self.tell_shell_about_settings(cx);
    }

    fn tell_shell_about_settings(&self, cx: &mut Context<Self>) {
        if let Some(shell) = &self.shell {
            shell.update(cx, |shell, cx| shell.set_settings_open(self.settings.is_some(), cx));
        }
        cx.notify();
    }

    fn show_sync(&mut self, cx: &mut Context<Self>) {
        if let Some(shell) = &self.shell {
            let status = sync_state::status(self.sync.read(cx), cx);
            shell.update(cx, |shell, cx| shell.set_sync_status(status, cx));
        }
        self.show_warning(cx);
    }

    fn show_warning(&mut self, cx: &mut Context<Self>) {
        let warns = sync_state::needs_attention(self.sync.read(cx), cx);
        if let Some(shell) = &self.shell
            && std::mem::replace(&mut self.warns, warns) != warns
        {
            let bar = warns.then(|| self.attention_bar.clone().into());
            shell.update(cx, |shell, cx| shell.set_banner(bar, cx));
        }
    }

    fn apply_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.store.preferences().unwrap_or_default().theme;
        user_themes::apply_theme(&selection, window, cx);
    }
}

impl Render for WebShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "test-hooks")]
        ui::painted::begin_frame();
        self.mount_shell(window, cx);
        let theme = cx.theme();
        let page = div()
            .size_full()
            .relative()
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .child(desktop_common::touch::track_input(window, cx));
        if let Some((form, _)) = &self.form {
            let form = form.clone();
            let changing = self.settings.is_some().then(|| {
                let form = form.downgrade();
                ui::on_swipe("form-swipe-back".into(), ui::Swipe::Back, window, cx, move |_, cx| {
                    form.update(cx, |_, cx| cx.emit(Closed)).ok();
                })
            });
            return page.child(form).children(changing);
        }
        page.children(self.shell.clone()).children(self.settings.as_ref().map(|settings| settings.view.clone()))
    }
}
