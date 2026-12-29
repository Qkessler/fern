use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use icons::IconName;
use theme::ActiveTheme;

use crate::traits::ClickHandler;
use crate::{Clickable, Color, Icon, IconSize, TestId as _};

/// The round button for a screen's main action. The screen positions it.
#[derive(IntoElement)]
pub struct FloatingActionButton {
    id: ElementId,
    icon: IconName,
    label: SharedString,
    on_click: Option<ClickHandler>,
}

impl FloatingActionButton {
    pub const SIZE: Pixels = px(56.);

    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), icon, label: label.into(), on_click: None }
    }
}

impl Clickable for FloatingActionButton {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for FloatingActionButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let selector = self.id.to_string();
        div()
            .id(self.id)
            .test_id(move || selector)
            .role(gpui::Role::Button)
            .aria_label(self.label)
            .occlude()
            .flex_none()
            .size(Self::SIZE)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(colors.accent)
            .shadow_lg()
            .cursor_pointer()
            .active(|style| style.opacity(0.85))
            .when_some(self.on_click, |el, handler| el.on_click(handler))
            .child(Icon::new(self.icon).size(IconSize::Custom(px(26.))).color(Color::IconOnAccent))
    }
}
