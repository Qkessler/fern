//! What a layout adapts to: how wide the window is and whether a finger or a mouse drives it.
//! Never the platform: a phone browser, a tablet and a narrow desktop window share the rules.

use gpui::{
    App, Bounds, Global, IntoElement, LongPressEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, ScrollWheelEvent, Styled, TouchPhase, Window, canvas, point, px,
};

/// The smallest side of anything a finger has to hit.
pub const TOUCH_TARGET: Pixels = px(44.);

const MEDIUM_FROM: Pixels = px(600.);
const EXPANDED_ABOVE: Pixels = px(1000.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WidthClass {
    /// One pane at a time, as on a phone.
    Compact,
    /// Two panes, as on a tablet held upright.
    Medium,
    /// Every pane, as on a desktop.
    Expanded,
}

impl WidthClass {
    pub fn of(window: &Window) -> Self {
        Self::for_width(window.viewport_size().width)
    }

    pub fn for_width(width: Pixels) -> Self {
        if width < MEDIUM_FROM {
            Self::Compact
        } else if width <= EXPANDED_ABOVE {
            Self::Medium
        } else {
            Self::Expanded
        }
    }

    pub fn pane_count(self) -> usize {
        match self {
            Self::Compact => 1,
            Self::Medium => 2,
            Self::Expanded => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputMode {
    #[default]
    Mouse,
    Touch,
}

#[derive(Default)]
struct CurrentInput {
    mode: InputMode,
    synthesizing: bool,
}

impl Global for CurrentInput {}

impl InputMode {
    /// The last pointer used. Typing does not change it, so a sheet stays a sheet while its
    /// field is edited.
    pub fn of(cx: &App) -> Self {
        cx.try_global::<CurrentInput>().map_or(Self::default(), |current| current.mode)
    }

    /// Sets the mode before the first input, e.g. for a browser whose main pointer is a finger.
    pub fn set(self, cx: &mut App) {
        if Self::of(cx) != self {
            cx.default_global::<CurrentInput>().mode = self;
            cx.refresh_windows();
        }
    }

    pub fn is_touch(self) -> bool {
        self == Self::Touch
    }
}

/// Whether menus and pickers open as bottom sheets rather than beside their button.
pub fn uses_sheets(window: &Window, cx: &App) -> bool {
    WidthClass::of(window) == WidthClass::Compact && InputMode::of(cx).is_touch()
}

/// `size`, or a finger's target when that is larger and a finger is in use.
pub fn touch_size(size: Pixels, cx: &App) -> Pixels {
    if InputMode::of(cx).is_touch() { size.max(TOUCH_TARGET) } else { size }
}

/// How far the window's bottom edge is covered by the on-screen keyboard or the home indicator.
pub fn covered_bottom(window: &Window) -> Pixels {
    (window.viewport_size().height - visible_bounds(window).bottom()).max(px(0.))
}

/// How far the window's top edge is covered by a status bar or a notch.
pub fn covered_top(window: &Window) -> Pixels {
    visible_bounds(window).top().max(px(0.))
}

/// The part of the window that content may use.
pub fn visible_bounds(window: &Window) -> Bounds<Pixels> {
    #[cfg(debug_assertions)]
    if let Some(covered) = simulated::COVERED.get() {
        let viewport = window.viewport_size();
        return Bounds::from_corners(
            gpui::point(covered.left, covered.top),
            gpui::point(viewport.width - covered.right, viewport.height - covered.bottom),
        );
    }
    window.fully_visible_bounds()
}

/// Stands in for a notch or a keyboard in headless screenshots, whose windows have neither.
#[cfg(debug_assertions)]
pub mod simulated {
    use std::cell::Cell;

    use gpui::{Edges, Pixels};

    thread_local! {
        pub(super) static COVERED: Cell<Option<Edges<Pixels>>> = const { Cell::new(None) };
    }

    pub fn cover(edges: Option<Edges<Pixels>>) {
        COVERED.set(edges);
    }
}

/// Put this in a window's root element. It keeps [`InputMode`] current, and turns a long press
/// into a right click so that every context menu also opens under a finger.
pub fn track_input(window: &Window, cx: &mut App) -> impl IntoElement + use<> {
    if window.last_input_was_touch() {
        InputMode::Touch.set(cx);
    }
    canvas(
        |_, _, _| {},
        |_, (), window, _| {
            window.on_mouse_event(|_: &MouseMoveEvent, phase, window, cx| {
                if phase.capture() {
                    note_mouse(window, cx);
                }
            });
            window.on_mouse_event(|_: &MouseDownEvent, phase, window, cx| {
                if phase.capture() {
                    note_mouse(window, cx);
                }
            });
            window.on_mouse_event(|_: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && window.last_input_was_touch() {
                    window.defer(cx, lift_finger);
                }
            });
            window.on_mouse_event(|event: &LongPressEvent, phase, window, cx| {
                // The capture phase comes before tooltips, which would also claim the press.
                if !phase.capture() || event.phase != TouchPhase::Started || window.default_prevented() {
                    return;
                }
                window.prevent_default();
                cx.stop_propagation();
                let position = event.start_position;
                window.defer(cx, move |window, cx| press(MouseButton::Right, position, window, cx));
            });
        },
    )
    .absolute()
    .size_0()
}

fn note_mouse(window: &Window, cx: &mut App) {
    let mode = if window.last_input_was_touch() { InputMode::Touch } else { InputMode::Mouse };
    if !cx.try_global::<CurrentInput>().is_some_and(|current| current.synthesizing) {
        mode.set(cx);
    }
}

/// A lifted finger points at nothing, but GPUI keeps highlighting what is where it was, also on the
/// next screen. An empty scroll moves GPUI's pointer and leaves the last input a touch.
fn lift_finger(window: &mut Window, cx: &mut App) {
    let nowhere = ScrollWheelEvent { position: point(px(-1.), px(-1.)), ..Default::default() };
    window.dispatch_event(PlatformInput::ScrollWheel(nowhere), cx);
    window.refresh();
}

/// Clicks `position` without counting as a mouse in use.
pub(crate) fn press(button: MouseButton, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut App) {
    cx.default_global::<CurrentInput>().synthesizing = true;
    let down = MouseDownEvent { button, position, click_count: 1, ..Default::default() };
    let up = MouseUpEvent { button, position, click_count: 1, ..Default::default() };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
    cx.default_global::<CurrentInput>().synthesizing = false;
}

/// Panes from the outermost to the innermost, with the one the user last went to. A window
/// shows as many as fit, always including that one, so resizing never loses the place.
#[derive(Clone, Debug)]
pub struct PaneStack<Pane: 'static> {
    panes: &'static [Pane],
    current: usize,
}

impl<Pane: Copy + PartialEq> PaneStack<Pane> {
    pub fn new(panes: &'static [Pane], current: Pane) -> Self {
        let mut stack = Self { panes, current: 0 };
        stack.show(current);
        stack
    }

    pub fn current(&self) -> Pane {
        self.panes[self.current]
    }

    pub fn show(&mut self, pane: Pane) {
        if let Some(index) = self.panes.iter().position(|candidate| *candidate == pane) {
            self.current = index;
        }
    }

    pub fn visible(&self, width: WidthClass) -> &'static [Pane] {
        let first = self.first_visible(width);
        &self.panes[first..(first + width.pane_count()).min(self.panes.len())]
    }

    pub fn shows(&self, pane: Pane, width: WidthClass) -> bool {
        self.visible(width).contains(&pane)
    }

    pub fn can_go_back(&self, width: WidthClass) -> bool {
        self.first_visible(width) > 0
    }

    /// Uncovers the next pane outwards. False when the outermost one already shows.
    pub fn back(&mut self, width: WidthClass) -> bool {
        let first = self.first_visible(width);
        if first == 0 {
            return false;
        }
        self.current = first + width.pane_count() - 2;
        true
    }

    fn first_visible(&self, width: WidthClass) -> usize {
        (self.current + 1).saturating_sub(width.pane_count())
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc, time::Duration};

    use gpui::{
        Context, InteractiveElement, ParentElement, Render, TestAppContext, TouchEvent, TouchId,
        VisualTestContext, div, point, size,
    };

    use super::*;

    #[test]
    fn breakpoints_fall_at_600_and_1000() {
        let classes = [390., 599., 600., 820., 1000., 1001., 1280.].map(|width| WidthClass::for_width(px(width)));
        use WidthClass::*;
        assert_eq!(classes, [Compact, Compact, Medium, Medium, Medium, Expanded, Expanded]);
    }

    #[test]
    fn panes_go_back_one_at_a_time_and_survive_a_resize() {
        use WidthClass::*;
        let mut stack = PaneStack::new(&["lists", "tasks", "details"], "tasks");
        assert_eq!(stack.visible(Compact), ["tasks"]);
        assert_eq!(stack.visible(Medium), ["lists", "tasks"]);
        assert_eq!(stack.visible(Expanded), ["lists", "tasks", "details"]);

        stack.show("details");
        assert_eq!(stack.visible(Compact), ["details"]);
        assert_eq!(stack.visible(Medium), ["tasks", "details"]);
        assert!(!stack.can_go_back(Expanded));

        assert!(stack.back(Medium));
        assert_eq!(stack.visible(Medium), ["lists", "tasks"]);
        assert!(!stack.back(Medium));
        assert_eq!(stack.visible(Compact), ["tasks"]);

        assert!(stack.back(Compact));
        assert_eq!(stack.visible(Compact), ["lists"]);
        assert!(!stack.back(Compact));
        assert_eq!(stack.visible(Medium), ["lists", "tasks"]);
    }

    struct Root {
        right_clicks: Rc<Cell<usize>>,
    }

    impl Render for Root {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let right_clicks = self.right_clicks.clone();
            div()
                .size_full()
                .child(track_input(window, cx))
                .on_mouse_down(MouseButton::Right, move |_, _, _| right_clicks.set(right_clicks.get() + 1))
        }
    }

    fn touch(cx: &mut VisualTestContext, phase: TouchPhase) {
        cx.update(|window, cx| {
            let touch = TouchEvent {
                id: TouchId(1),
                phase,
                position: point(px(50.), px(50.)),
                predicted_position: None,
                force: None,
            };
            window.dispatch_event(PlatformInput::Touch(touch), cx);
        });
        cx.run_until_parked();
    }

    fn root(cx: &mut TestAppContext) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
        let right_clicks = Rc::new(Cell::new(0));
        let root = Root { right_clicks: right_clicks.clone() };
        let (_, cx) = cx.add_window_view(|_, _| root);
        cx.simulate_resize(size(px(390.), px(844.)));
        cx.run_until_parked();
        (right_clicks, cx)
    }

    #[gpui::test]
    fn a_lifted_finger_hovers_over_nothing(cx: &mut TestAppContext) {
        let (_, cx) = root(cx);
        touch(cx, TouchPhase::Started);
        touch(cx, TouchPhase::Ended);
        assert!(cx.update(|window, _| window.mouse_position().x < px(0.)));
        assert!(cx.update(|window, _| window.last_input_was_touch()));
    }

    #[gpui::test]
    fn the_last_pointer_decides_the_mode_and_typing_keeps_it(cx: &mut TestAppContext) {
        let (_, cx) = root(cx);
        let mode = |cx: &mut VisualTestContext| cx.update(|_, cx| InputMode::of(cx));
        assert_eq!(mode(cx), InputMode::Mouse);

        touch(cx, TouchPhase::Started);
        touch(cx, TouchPhase::Ended);
        assert_eq!(mode(cx), InputMode::Touch);
        assert!(cx.update(|window, cx| uses_sheets(window, cx)));

        cx.simulate_keystrokes("a");
        assert_eq!(mode(cx), InputMode::Touch);

        cx.simulate_mouse_move(point(px(10.), px(10.)), None, gpui::Modifiers::default());
        assert_eq!(mode(cx), InputMode::Mouse);
        assert!(!cx.update(|window, cx| uses_sheets(window, cx)));
    }

    #[gpui::test]
    fn a_long_press_is_a_right_click_and_stays_touch(cx: &mut TestAppContext) {
        let (right_clicks, cx) = root(cx);
        touch(cx, TouchPhase::Started);
        assert_eq!(right_clicks.get(), 0);
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        assert_eq!(right_clicks.get(), 1);
        assert_eq!(cx.update(|_, cx| InputMode::of(cx)), InputMode::Touch);
        touch(cx, TouchPhase::Ended);
        assert_eq!(right_clicks.get(), 1);
        assert_eq!(cx.update(|_, cx| InputMode::of(cx)), InputMode::Touch);
    }
}
