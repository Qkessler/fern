//! The page's only window: the connection form on the first visit, then the Tasks view over the
//! sync state, until the shared app shell replaces it.

use std::rc::Rc;

use desktop_common::logging::ResultExt as _;
use desktop_common::user_themes;
use fern_core::{Store, ThemeMode};
use gpui::{Edges, Entity, Subscription};
use todo_ui::TodoView;
use ui::adaptive;
use ui::prelude::*;

use crate::connect_form::{Closed, ConnectForm};
use crate::storage::SaveState;
use crate::sync::{Problem, Sync};
use crate::sync_bar::SyncBar;

/// Set once the connection form has been closed, so that it doesn't greet every visit.
const CONNECT_LATER: &str = "web_connect_later";

pub struct WebShell {
    store: Rc<Store>,
    /// Waits for the window's first size: until then it is 0 wide, which looks like a phone.
    tasks: Option<Entity<TodoView>>,
    sync: Entity<Sync>,
    form: Option<(Entity<ConnectForm>, Subscription)>,
    /// What the Tasks view was last told about the bar under it.
    covered_edges: Edges<bool>,
}

impl WebShell {
    pub fn new(store: Rc<Store>, sync: Entity<Sync>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut shell = Self { store, tasks: None, sync, form: None, covered_edges: Edges::default() };
        shell.apply_theme(window, cx);
        cx.observe_window_appearance(window, |shell, window, cx| {
            if shell.store.preferences().unwrap_or_default().theme.mode == ThemeMode::System {
                shell.apply_theme(window, cx);
            }
        })
        .detach();
        cx.observe(&shell.sync, |_, _, cx| cx.notify()).detach();
        let mut save_failed = false;
        cx.observe_global::<SaveState>(move |_, cx| {
            let fails = matches!(cx.global::<SaveState>(), SaveState::Failed(_));
            if std::mem::replace(&mut save_failed, fails) != fails {
                cx.notify();
            }
        })
        .detach();
        let put_off = shell.store.setting(CONNECT_LATER).log_err("shell").flatten().is_some();
        if shell.sync.read(cx).config().is_none() && !put_off {
            shell.open_form(None, window, cx);
        }
        shell
    }

    fn open_form(&mut self, problem: Option<Problem>, window: &mut Window, cx: &mut Context<Self>) {
        let form = cx.new(|cx| ConnectForm::new(self.sync.clone(), problem, window, cx));
        let closed = cx.subscribe(&form, |shell, _, _: &Closed, cx| {
            shell.form = None;
            shell.store.set_setting(CONNECT_LATER, "1").log_err("shell");
            cx.notify();
        });
        self.form = Some((form, closed));
        cx.notify();
    }

    fn mount_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tasks.is_none() && window.viewport_size().width > px(0.) {
            let store = self.store.clone();
            self.tasks = Some(cx.new(|cx| TodoView::new(store, window, cx)));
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
        self.mount_tasks(window, cx);
        let theme = cx.theme();
        let page = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .child(desktop_common::touch::track_input(window, cx));
        if let Some((form, _)) = &self.form {
            return page.child(form.clone());
        }
        // Typing needs the room, and the keyboard covers the home indicator.
        let home_indicator = window.insets().safe_area.bottom;
        let keyboard_open = adaptive::covered_bottom(window) > home_indicator;
        if let Some(tasks) = &self.tasks {
            let edges = Edges { bottom: !keyboard_open, ..Default::default() };
            if std::mem::replace(&mut self.covered_edges, edges) != edges {
                tasks.update(cx, |tasks, cx| tasks.set_shell_edges(edges, cx));
            }
        }
        page.child(div().flex_1().min_h_0().w_full().flex().children(self.tasks.clone())).when(!keyboard_open, |page| {
            let shell = cx.entity().downgrade();
            let open_form = Box::new(move |problem, window: &mut Window, cx: &mut App| {
                shell.update(cx, |shell, cx| shell.open_form(problem, window, cx)).ok();
            });
            page.child(SyncBar::new(self.sync.clone(), home_indicator, open_form))
        })
    }
}
