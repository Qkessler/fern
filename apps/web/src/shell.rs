//! The page's only window. It shows the Tasks view until the shared app shell replaces it.

use std::rc::Rc;

use desktop_common::user_themes;
use fern_core::{Store, ThemeMode};
use gpui::{Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use theme::ActiveTheme as _;
use todo_ui::TodoView;

pub struct WebShell {
    store: Rc<Store>,
    tasks: Entity<TodoView>,
}

impl WebShell {
    pub fn new(store: Rc<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tasks = gpui::AppContext::new(cx, |cx| TodoView::new(store.clone(), window, cx));
        let shell = Self { store, tasks };
        shell.apply_theme(window, cx);
        cx.observe_window_appearance(window, |shell, window, cx| {
            if shell.store.preferences().unwrap_or_default().theme.mode == ThemeMode::System {
                shell.apply_theme(window, cx);
            }
        })
        .detach();
        shell
    }

    fn apply_theme(&self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.store.preferences().unwrap_or_default().theme;
        user_themes::apply_theme(&selection, window, cx);
    }
}

impl Render for WebShell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "test-hooks")]
        ui::painted::begin_frame();
        let theme = cx.theme();
        div()
            .size_full()
            .flex()
            .bg(theme.colors().background)
            .text_color(theme.colors().text)
            .child(self.tasks.clone())
    }
}
