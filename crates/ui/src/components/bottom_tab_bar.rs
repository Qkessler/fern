use gpui::{
    App, ClickEvent, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder as _, px,
};
use icons::IconName;
use smallvec::SmallVec;
use theme::ActiveTheme;

use crate::traits::ClickHandler;
use crate::{Clickable, Color, Icon, IconSize, Label, LabelSize, TestId as _, Toggleable, adaptive};

/// One destination in a [`BottomTabBar`].
pub struct BottomTab {
    id: ElementId,
    icon: IconName,
    label: SharedString,
    selected: bool,
    on_click: Option<ClickHandler>,
}

impl BottomTab {
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), icon, label: label.into(), selected: false, on_click: None }
    }
}

impl Toggleable for BottomTab {
    fn toggle_state(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
}

impl Clickable for BottomTab {
    fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

/// The main sections along the bottom of a compact window. It pads itself above the home
/// indicator, so what lies over it must not.
#[derive(IntoElement, Default)]
pub struct BottomTabBar {
    tabs: SmallVec<[BottomTab; 5]>,
}

impl BottomTabBar {
    pub const HEIGHT: Pixels = px(52.);

    pub fn new() -> Self {
        Self::default()
    }

    pub fn tab(mut self, tab: BottomTab) -> Self {
        self.tabs.push(tab);
        self
    }

    pub fn tabs(mut self, tabs: impl IntoIterator<Item = BottomTab>) -> Self {
        self.tabs.extend(tabs);
        self
    }
}

impl RenderOnce for BottomTabBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .id("bottom-tab-bar")
            .flex()
            .flex_none()
            .w_full()
            .pb(adaptive::covered_bottom(window))
            .bg(colors.surface_background)
            .border_t_1()
            .border_color(colors.border_variant)
            .role(gpui::Role::TabList)
            .children(self.tabs.into_iter().map(|tab| {
                let feedback = crate::motion::Feedback::new(tab.id.clone(), window, cx);
                let surface = feedback.surface(gpui::transparent_black(), colors.element_hover, None);
                let color = if tab.selected { Color::Accent } else { Color::Muted };
                let selector = format!("bottom-tab-{}", tab.id);
                let tab_element = crate::v_flex()
                    .id(tab.id);
                feedback.bind(tab_element)
                    .test_id(move || selector)
                    .role(gpui::Role::Tab)
                    .aria_label(tab.label.clone())
                    .aria_selected(tab.selected)
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(Self::HEIGHT)
                    .items_center()
                    .justify_center()
                    .gap_0p5()
                    .cursor_pointer()
                    .when_some(tab.on_click, |el, handler| el.on_click(handler))
                    .child(surface)
                    .child(Icon::new(tab.icon).size(IconSize::Large).color(color))
                    .child(div().max_w_full().px_0p5().child(Label::new(tab.label).size(LabelSize::XSmall).color(color).truncate()))
            }))
    }
}
