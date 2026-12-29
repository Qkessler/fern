//! The page's only window. It shows the Tasks view until the shared app shell replaces it.

use std::rc::Rc;

use desktop_common::user_themes;
use fern_core::{Store, ThemeMode};
use gpui::{AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use theme::ActiveTheme as _;
use todo_ui::TodoView;

pub struct WebShell {
    store: Rc<Store>,
    /// Waits for the window's first size: until then it is 0 wide, which looks like a phone.
    tasks: Option<Entity<TodoView>>,
}

impl WebShell {
    pub fn new(store: Rc<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shell = Self { store, tasks: None };
        shell.apply_theme(window, cx);
        cx.observe_window_appearance(window, |shell, window, cx| {
            if shell.store.preferences().unwrap_or_default().theme.mode == ThemeMode::System {
                shell.apply_theme(window, cx);
            }
        })
        .detach();
        shell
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
        div()
            .size_full()
            .flex()
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .children(self.tasks.clone())
    }
}
