use gpui::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Stateful,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point, prelude::FluentBuilder as _, px,
};
use theme::ActiveTheme;

use crate::{TestId as _, adaptive, tokens::{radius, spacing}};

type Dismiss = Box<dyn Fn(&mut Window, &mut App) + 'static>;

const GRABBER_AREA: Pixels = px(20.);
/// The top of a sheet, where pulling it down closes it. Below it, the finger scrolls the content.
const PULL_AREA: Pixels = px(56.);
/// Enough of the page stays in view to show what the sheet belongs to.
const MAX_SHARE: f32 = 0.88;

/// A panel over the bottom of the window, for what a popover shows where there is no room beside
/// its button. It stays above the on-screen keyboard and scrolls what does not fit.
///
/// The content's own `on_mouse_down_out` closes it, as it closes a popover; `on_dismiss` is for
/// content without one.
#[derive(IntoElement)]
pub struct BottomSheet {
    id: ElementId,
    content: AnyElement,
    priority: usize,
    on_dismiss: Option<Dismiss>,
}

impl BottomSheet {
    pub fn new(id: impl Into<ElementId>, content: impl IntoElement) -> Self {
        Self { id: id.into(), content: content.into_any_element(), priority: 1, on_dismiss: None }
    }

    /// Sheets opened from inside another one paint above it.
    pub fn priority(mut self, priority: usize) -> Self {
        self.priority = priority;
        self
    }

    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }

    /// The height left for content before it scrolls.
    pub fn content_height(window: &Window) -> Pixels {
        let visible = adaptive::visible_bounds(window).size.height;
        (visible * MAX_SHARE - GRABBER_AREA - spacing::SM).max(px(0.))
    }
}

/// Popover frames and fixed widths belong beside a button; across the window they would show as a
/// box inside the sheet.
fn fill_width(mut content: AnyElement) -> AnyElement {
    fn unframe(el: &mut impl Styled) {
        let style = el.style();
        style.size.width = Some(gpui::relative(1.).into());
        style.min_size.width = Some(px(0.).into());
        style.max_size.width = Some(gpui::relative(1.).into());
        style.border_widths = Default::default();
        style.corner_radii = Default::default();
        style.box_shadow = Some(Vec::new());
    }
    if let Some(el) = content.downcast_mut::<Div>() {
        unframe(el);
    } else if let Some(el) = content.downcast_mut::<Stateful<Div>>() {
        unframe(el);
    }
    content
}

impl RenderOnce for BottomSheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pull_id = (self.id.clone(), "sheet-pull").into();
        let pull = crate::on_swipe(pull_id, crate::Swipe::Down, window, cx, crate::tap_outside);
        let theme = cx.theme();
        let colors = theme.colors();
        let scrim = if theme.is_dark() { 0.50 } else { 0.35 };
        let progress = crate::motion::ease(crate::motion::enter(
            (self.id.clone(), "sheet-open"),
            crate::motion::PANEL,
            window,
            cx,
        ));
        let viewport = window.viewport_size();
        let sheet = crate::v_flex()
            .relative()
            .w_full()
            .occlude()
            .test_id(|| "bottom-sheet".to_owned())
            .rounded_t(radius::XL)
            .bg(colors.elevated_surface_background)
            .shadow_lg()
            .text_color(colors.text)
            .pb(adaptive::covered_bottom(window) + spacing::SM)
            .child(
                div()
                    .h(GRABBER_AREA)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(div().w(px(36.)).h(px(4.)).rounded_full().bg(colors.text_muted.opacity(0.4))),
            )
            .child(
                div()
                    .id((self.id.clone(), "sheet-content"))
                    .debug_selector(|| "bottom-sheet-content".to_owned())
                    .w_full()
                    .px(spacing::SM)
                    .max_h(Self::content_height(window))
                    .overflow_y_scroll()
                    .child(fill_width(self.content)),
            )
            .child(div().absolute().top_0().left_0().right_0().h(PULL_AREA).child(pull));
        let overlay = div()
            .id((self.id, "sheet-scrim"))
            .debug_selector(|| "bottom-sheet-scrim".to_owned())
            .occlude()
            .w(viewport.width)
            .h(viewport.height)
            .flex()
            .flex_col()
            .justify_end()
            .bg(gpui::black().opacity(scrim * progress))
            .when_some(self.on_dismiss, |el, dismiss| {
                el.on_click(move |_, window, cx| dismiss(window, cx))
            })
            .child(crate::motion::offset(sheet, 0., 32. * (1. - progress)));
        deferred(anchored().position(point(px(0.), px(0.))).child(overlay)).priority(self.priority)
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use gpui::{
        Bounds, Context, Modifiers, PlatformInput, Render, TestAppContext, TouchEvent, TouchId, TouchPhase,
        VisualContext, VisualTestContext, size,
    };

    use super::*;
    use crate::{InputMode, Placement, PopoverAttachment, popover};

    struct Page {
        open: Rc<Cell<bool>>,
        rows: usize,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let open = self.open.clone();
            div().size_full().child(div().relative().size(px(26.)).when(self.open.get(), |el| {
                let content = popover(cx)
                    .w(px(260.))
                    .on_mouse_down_out(move |_, window, _| {
                        open.set(false);
                        window.refresh();
                    })
                    .debug_selector(|| "menu".to_owned())
                    .children((0..self.rows).map(|_| div().h(px(40.)).flex_none()));
                el.child(PopoverAttachment::new(Placement::BelowLeft, content))
            }))
        }
    }

    fn page(rows: usize, width: f32, input: InputMode, cx: &mut TestAppContext) -> (Rc<Cell<bool>>, &mut VisualTestContext) {
        cx.update(theme::init);
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            input.set(cx);
        });
        let open = Rc::new(Cell::new(true));
        let page = Page { open: open.clone(), rows };
        let (_, cx) = cx.add_window_view(|_, _| page);
        cx.simulate_resize(size(px(width), px(844.)));
        cx.run_until_parked();
        (open, cx)
    }

    #[gpui::test]
    fn a_popover_is_a_full_width_sheet_only_for_a_finger_on_a_phone(cx: &mut TestAppContext) {
        let (_, cx) = page(3, 390., InputMode::Touch, cx);
        let menu = cx.debug_bounds("menu").unwrap();
        assert!(menu.size.width > px(360.), "{menu:?}");
        assert_eq!(cx.debug_bounds("bottom-sheet").unwrap().bottom(), px(844.));

        cx.simulate_resize(size(px(1280.), px(800.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("bottom-sheet").is_none());
        assert_eq!(cx.debug_bounds("menu").unwrap().size.width, px(260.));

        cx.simulate_resize(size(px(390.), px(844.)));
        cx.update(|_, cx| InputMode::Mouse.set(cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("bottom-sheet").is_none());
    }

    #[gpui::test]
    fn the_scrim_closes_the_sheet_and_its_content_does_not(cx: &mut TestAppContext) {
        let (open, cx) = page(3, 390., InputMode::Touch, cx);
        let menu = cx.debug_bounds("menu").unwrap();
        cx.simulate_click(menu.center(), Modifiers::default());
        assert!(open.get());
        cx.simulate_click(point(px(100.), px(60.)), Modifiers::default());
        assert!(!open.get());
    }

    #[gpui::test]
    fn pulling_the_top_down_closes_the_sheet(cx: &mut TestAppContext) {
        let (open, cx) = page(3, 390., InputMode::Touch, cx);
        let top = cx.debug_bounds("bottom-sheet").unwrap().top();
        let steps = [(TouchPhase::Started, 10.), (TouchPhase::Moved, 50.), (TouchPhase::Moved, 110.), (TouchPhase::Ended, 110.)];
        for (phase, below) in steps {
            let position = point(px(190.), top + px(below));
            cx.update(|window, cx| {
                let touch = TouchEvent { id: TouchId(1), phase, position, ..Default::default() };
                window.dispatch_event(PlatformInput::Touch(touch), cx);
            });
            cx.run_until_parked();
        }
        assert!(!open.get());
        assert_eq!(cx.update(|_, cx| InputMode::of(cx)), InputMode::Touch);
    }

    #[gpui::test]
    fn a_tall_sheet_keeps_above_the_keyboard(cx: &mut TestAppContext) {
        let (_, cx) = page(40, 390., InputMode::Touch, cx);
        let keyboard_top = px(508.);
        let window = cx.window_handle();
        cx.simulate_window_visual_viewport_change(
            window,
            Bounds::new(point(px(0.), px(0.)), size(px(390.), keyboard_top)),
        );
        cx.run_until_parked();
        let content = cx.debug_bounds("bottom-sheet-content").unwrap();
        assert!(content.bottom() <= keyboard_top, "{content:?}");
        assert!(content.top() > px(0.));
    }
}
