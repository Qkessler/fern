//! Swipes that do something other than scroll.

use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, ElementId, HitboxBehavior, IntoElement, Pixels, Point, ScrollWheelEvent, Styled, TouchPhase, Window,
    canvas, point, px,
};

use crate::InputMode;

/// How near the left edge a swipe back starts, as on a phone's own screens.
const EDGE: Pixels = px(28.);
const DISTANCE: Pixels = px(56.);

#[derive(Clone, Copy, PartialEq)]
pub enum Swipe {
    /// From the left edge to the right.
    Back,
    Down,
    /// To what lies on the right, as to the next page. It moves the finger to the left.
    ToNext,
    /// To what lies on the left. It starts clear of the window's edge, which belongs to [`Self::Back`].
    ToPrevious,
}

#[derive(Clone, Copy, Default)]
enum Progress {
    #[default]
    None,
    Undecided,
    Moved(Pixels),
    Done,
    /// A finger came down while the momentum of a finished swipe was still running.
    /// Whether it may still begin another.
    Caught(bool),
}

impl Swipe {
    fn starts_at(self, position: Point<Pixels>, bounds: Bounds<Pixels>) -> bool {
        match self {
            Self::Back => position.x < bounds.left() + EDGE,
            Self::ToPrevious => position.x >= EDGE,
            Self::Down | Self::ToNext => true,
        }
    }

    /// How far a movement goes this way. GPUI keeps a finger's movement to one axis.
    fn along(self, delta: Point<Pixels>) -> Pixels {
        match self {
            Self::Back | Self::ToPrevious => delta.x,
            Self::ToNext => -delta.x,
            Self::Down => delta.y,
        }
    }
}

/// Calls `handler` once a finger has swiped over the parent. What scrolls under the finger stays
/// where it is. Taps pass through. Make it the parent's last child, so that everything else learns
/// of the movement first.
pub fn on_swipe<Handler: Fn(&mut Window, &mut App) + 'static>(
    id: ElementId,
    swipe: Swipe,
    window: &mut Window,
    cx: &mut App,
    handler: Handler,
) -> impl IntoElement + use<Handler> {
    let progress = window.use_keyed_state(id, cx, |_, _| Rc::new(Cell::new(Progress::None))).read(cx).clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                if !phase.capture() || !InputMode::of(cx).is_touch() {
                    return;
                }
                let delta = event.delta.pixel_delta(window.line_height());
                if event.touch_phase == TouchPhase::Started {
                    let starts = swipe.starts_at(event.position, bounds) && hitbox.is_hovered(window);
                    let caught = matches!(progress.get(), Progress::Done) && delta == Point::default();
                    progress.set(match (starts, caught) {
                        (_, true) => Progress::Caught(starts),
                        (true, false) => Progress::Undecided,
                        (false, false) => Progress::None,
                    });
                }
                if let Progress::Caught(starts) = progress.get() {
                    if delta != Point::default() {
                        progress.set(if starts { Progress::Undecided } else { Progress::None });
                    } else if event.touch_phase == TouchPhase::Ended {
                        // GPUI spends this tap on stopping a scroll that nobody sees.
                        progress.set(Progress::None);
                        let position = event.position;
                        window.defer(cx, move |window, cx| {
                            crate::adaptive::press(gpui::MouseButton::Left, position, window, cx);
                        });
                    }
                }
                let before = match progress.get() {
                    Progress::None | Progress::Caught(_) => return,
                    // A finger that stops a fling starts without having moved.
                    Progress::Undecided if delta == Point::default() => return,
                    Progress::Undecided if swipe.along(delta) <= px(0.) => {
                        progress.set(Progress::None);
                        return;
                    }
                    Progress::Undecided => px(0.),
                    Progress::Moved(distance) => distance,
                    Progress::Done => {
                        cx.stop_propagation();
                        return;
                    }
                };
                cx.stop_propagation();
                let distance = before + swipe.along(delta);
                if distance >= DISTANCE {
                    progress.set(Progress::Done);
                    handler(window, cx);
                } else if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    progress.set(Progress::None);
                } else {
                    progress.set(Progress::Moved(distance));
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Presses beside whatever is open, which closes it.
pub fn tap_outside(window: &mut Window, cx: &mut App) {
    window.defer(cx, |window, cx| {
        crate::adaptive::press(gpui::MouseButton::Left, point(px(1.), px(1.)), window, cx);
    });
}

#[cfg(test)]
mod tests {
    use gpui::{
        Context, InteractiveElement, ParentElement, PlatformInput, Render, StatefulInteractiveElement, TestAppContext,
        TouchEvent, TouchId, VisualTestContext, div, size,
    };

    use super::*;

    struct Page {
        swipe: Swipe,
        swipes: Rc<Cell<usize>>,
        scrolls: Rc<Cell<usize>>,
        taps: Rc<Cell<usize>>,
    }

    impl Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (swipes, scrolls, taps) = (self.swipes.clone(), self.scrolls.clone(), self.taps.clone());
            div()
                .relative()
                .size_full()
                .child(
                    div()
                        .id("page")
                        .size_full()
                        .on_click(move |_, _, _| taps.set(taps.get() + 1))
                        .on_scroll_wheel(move |_, _, _| scrolls.set(scrolls.get() + 1)),
                )
                .child(on_swipe("swipe".into(), self.swipe, window, cx, move |_, _| swipes.set(swipes.get() + 1)))
        }
    }

    fn swipe(from: (f32, f32), to: (f32, f32), cx: &mut VisualTestContext) {
        let touch = |cx: &mut VisualTestContext, phase, share: f32| {
            let position = point(px(from.0 + (to.0 - from.0) * share), px(from.1 + (to.1 - from.1) * share));
            cx.update(|window, cx| {
                let touch = TouchEvent { id: TouchId(1), phase, position, ..Default::default() };
                window.dispatch_event(PlatformInput::Touch(touch), cx);
            });
            cx.run_until_parked();
        };
        touch(cx, TouchPhase::Started, 0.);
        for step in 1..=10 {
            touch(cx, TouchPhase::Moved, step as f32 / 10.);
        }
        touch(cx, TouchPhase::Ended, 1.);
    }

    /// How often a swipe counted, and whether it also scrolled.
    fn after(kind: Swipe, from: (f32, f32), to: (f32, f32), cx: &mut TestAppContext) -> (usize, bool) {
        let (swipes, scrolls) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let page = Page { swipe: kind, swipes: swipes.clone(), scrolls: scrolls.clone(), taps: Rc::default() };
        cx.update(|cx| InputMode::Touch.set(cx));
        let (_, cx) = cx.add_window_view(|_, _| page);
        cx.simulate_resize(size(px(390.), px(844.)));
        swipe(from, to, cx);
        (swipes.get(), scrolls.get() > 0)
    }

    #[gpui::test]
    fn a_swipe_from_the_edge_goes_back_once_and_does_not_scroll(cx: &mut TestAppContext) {
        assert_eq!(after(Swipe::Back, (6., 400.), (200., 410.), cx), (1, false));
    }

    #[gpui::test]
    fn other_swipes_only_scroll(cx: &mut TestAppContext) {
        assert_eq!(after(Swipe::Back, (120., 400.), (320., 410.), cx), (0, true));
        assert_eq!(after(Swipe::Back, (6., 400.), (10., 600.), cx), (0, true));
        assert_eq!(after(Swipe::Down, (120., 600.), (120., 400.), cx), (0, true));
    }

    #[gpui::test]
    fn a_short_swipe_does_nothing(cx: &mut TestAppContext) {
        assert_eq!(after(Swipe::Back, (6., 400.), (40., 400.), cx), (0, false));
    }

    #[gpui::test]
    fn a_pull_down_counts_anywhere(cx: &mut TestAppContext) {
        assert_eq!(after(Swipe::Down, (200., 400.), (205., 520.), cx), (1, false));
    }

    #[gpui::test]
    fn pages_turn_both_ways_and_leave_the_edge_and_scrolling_alone(cx: &mut TestAppContext) {
        assert_eq!(after(Swipe::ToNext, (300., 400.), (120., 410.), cx), (1, false));
        assert_eq!(after(Swipe::ToNext, (120., 400.), (300., 410.), cx), (0, true));
        assert_eq!(after(Swipe::ToPrevious, (120., 400.), (300., 410.), cx), (1, false));
        assert_eq!(after(Swipe::ToPrevious, (6., 400.), (200., 410.), cx), (0, true));
        assert_eq!(after(Swipe::ToPrevious, (120., 600.), (125., 400.), cx), (0, true));
    }

    #[gpui::test]
    fn a_tap_right_after_a_swipe_still_taps(cx: &mut TestAppContext) {
        let taps = Rc::new(Cell::new(0));
        let page = Page { swipe: Swipe::ToNext, swipes: Rc::default(), scrolls: Rc::default(), taps: taps.clone() };
        cx.update(|cx| InputMode::Touch.set(cx));
        let (_, cx) = cx.add_window_view(|_, _| page);
        cx.simulate_resize(size(px(390.), px(844.)));
        swipe((300., 400.), (120., 400.), cx);
        assert_eq!(taps.get(), 0);
        for expected in 1..=2 {
            swipe((200., 500.), (200., 500.), cx);
            assert_eq!(taps.get(), expected);
        }
    }
}
