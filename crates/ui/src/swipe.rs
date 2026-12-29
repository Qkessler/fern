//! Swipes that do something other than scroll.

use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, ElementId, Global, HitboxBehavior, IntoElement, Pixels, PlatformInput, Point, ScrollWheelEvent, Styled,
    TouchEvent, TouchId, TouchPhase, Window, canvas, point, px,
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
}

/// What is left of a swipe that counted. Any swipe area takes it, as the one swiped over may be gone.
#[derive(Clone, Copy, Default, PartialEq)]
enum Rest {
    #[default]
    None,
    Finger,
    Momentum,
}

impl Global for Rest {}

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
                let lifted = matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
                let rest = cx.try_global::<Rest>().copied().unwrap_or_default();
                if rest == Rest::Momentum || rest == Rest::Finger && event.touch_phase != TouchPhase::Started {
                    cx.stop_propagation();
                    if rest == Rest::Finger && lifted {
                        end_momentum(window, cx);
                    }
                    return;
                }
                if event.touch_phase == TouchPhase::Started {
                    let starts = swipe.starts_at(event.position, bounds) && hitbox.is_hovered(window);
                    progress.set(if starts { Progress::Undecided } else { Progress::None });
                    cx.set_global(Rest::None);
                }
                let before = match progress.get() {
                    Progress::None => return,
                    // A finger that stops a fling starts without having moved.
                    Progress::Undecided if delta == Point::default() => return,
                    Progress::Undecided if swipe.along(delta) <= px(0.) => {
                        progress.set(Progress::None);
                        return;
                    }
                    Progress::Undecided => px(0.),
                    Progress::Moved(distance) => distance,
                };
                cx.stop_propagation();
                let distance = before + swipe.along(delta);
                if distance >= DISTANCE {
                    progress.set(Progress::None);
                    cx.set_global(Rest::Finger);
                    handler(window, cx);
                    if lifted {
                        end_momentum(window, cx);
                    }
                } else if lifted {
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

/// GPUI keeps scrolling after a finger lifts, and the next tap would only stop that. A touch that is
/// cancelled at once stops it here and does nothing else.
fn end_momentum(window: &mut Window, cx: &mut App) {
    cx.set_global(Rest::Momentum);
    window.defer(cx, |window, cx| {
        let position = point(px(-1.), px(-1.));
        for phase in [TouchPhase::Started, TouchPhase::Cancelled] {
            let touch = TouchEvent { id: TouchId(u64::MAX), phase, position, ..Default::default() };
            window.dispatch_event(PlatformInput::Touch(touch), cx);
        }
        cx.set_global(Rest::None);
    });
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
        Context, InteractiveElement, ParentElement, Render, StatefulInteractiveElement, TestAppContext,
        VisualTestContext, div, size,
    };

    use super::*;

    #[derive(Clone)]
    struct Page {
        swipe: Swipe,
        /// Whether what was swiped over goes away, as a sheet does.
        closes: bool,
        swipes: Rc<Cell<usize>>,
        scrolls: Rc<Cell<usize>>,
        taps: Rc<Cell<usize>>,
    }

    impl Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (swipes, scrolls, taps) = (self.swipes.clone(), self.scrolls.clone(), self.taps.clone());
            let content = div()
                .id("content")
                .size_full()
                .on_scroll_wheel(move |_, _, _| scrolls.set(scrolls.get() + 1))
                .on_click(move |_, _, _| taps.set(taps.get() + 1));
            let open = !self.closes || swipes.get() == 0;
            div()
                .relative()
                .size_full()
                .child(content)
                .children(self.closes.then(|| on_swipe("page".into(), Swipe::Back, window, cx, |_, _| {})))
                .children(open.then(|| {
                    on_swipe("swipe".into(), self.swipe, window, cx, move |window, _| {
                        swipes.set(swipes.get() + 1);
                        window.refresh();
                    })
                }))
        }
    }

    fn page(swipe: Swipe, closes: bool, cx: &mut TestAppContext) -> (Page, &mut VisualTestContext) {
        let page = Page { swipe, closes, swipes: Rc::default(), scrolls: Rc::default(), taps: Rc::default() };
        cx.update(|cx| InputMode::Touch.set(cx));
        let shown = page.clone();
        let (_, cx) = cx.add_window_view(|_, _| shown);
        cx.simulate_resize(size(px(390.), px(844.)));
        (page, cx)
    }

    fn touch(phase: TouchPhase, (x, y): (f32, f32), cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            let touch = TouchEvent { id: TouchId(1), phase, position: point(px(x), px(y)), ..Default::default() };
            window.dispatch_event(PlatformInput::Touch(touch), cx);
        });
        cx.run_until_parked();
    }

    fn tap(at: (f32, f32), cx: &mut VisualTestContext) {
        touch(TouchPhase::Started, at, cx);
        touch(TouchPhase::Ended, at, cx);
    }

    fn swipe(from: (f32, f32), to: (f32, f32), cx: &mut VisualTestContext) {
        touch(TouchPhase::Started, from, cx);
        for step in 1..=10 {
            let share = step as f32 / 10.;
            touch(TouchPhase::Moved, (from.0 + (to.0 - from.0) * share, from.1 + (to.1 - from.1) * share), cx);
        }
        touch(TouchPhase::Ended, to, cx);
    }

    /// How often a swipe counted, and whether it also scrolled.
    fn after(kind: Swipe, from: (f32, f32), to: (f32, f32), cx: &mut TestAppContext) -> (usize, bool) {
        let (page, cx) = page(kind, false, cx);
        swipe(from, to, cx);
        (page.swipes.get(), page.scrolls.get() > 0)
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
    fn pages_turn_both_ways_and_leave_the_edge_and_scrolling_alone(cx: &mut TestAppContext) {
        assert_eq!(after(Swipe::ToNext, (300., 400.), (120., 410.), cx), (1, false));
        assert_eq!(after(Swipe::ToNext, (120., 400.), (300., 410.), cx), (0, true));
        assert_eq!(after(Swipe::ToPrevious, (120., 400.), (300., 410.), cx), (1, false));
        assert_eq!(after(Swipe::ToPrevious, (6., 400.), (200., 410.), cx), (0, true));
        assert_eq!(after(Swipe::ToPrevious, (120., 600.), (125., 400.), cx), (0, true));
    }

    #[gpui::test]
    fn a_tap_right_after_turning_a_page_counts(cx: &mut TestAppContext) {
        let (page, cx) = page(Swipe::ToNext, false, cx);
        swipe((300., 400.), (120., 400.), cx);
        tap((200., 500.), cx);
        tap((200., 500.), cx);
        assert_eq!((page.swipes.get(), page.taps.get()), (1, 2));
    }

    #[gpui::test]
    fn a_tap_right_after_a_swipe_counts(cx: &mut TestAppContext) {
        let (page, cx) = page(Swipe::Back, false, cx);
        swipe((6., 400.), (300., 410.), cx);
        tap((200., 200.), cx);
        assert_eq!((page.swipes.get(), page.taps.get()), (1, 1));
    }

    #[gpui::test]
    fn a_tap_counts_after_a_swipe_that_removed_what_it_was_over(cx: &mut TestAppContext) {
        let (page, cx) = page(Swipe::Down, true, cx);
        swipe((200., 100.), (205., 500.), cx);
        tap((200., 200.), cx);
        assert_eq!((page.swipes.get(), page.taps.get(), page.scrolls.get()), (1, 1, 0));
    }

    #[gpui::test]
    fn a_tap_that_stops_a_fling_only_stops_it(cx: &mut TestAppContext) {
        let (page, cx) = page(Swipe::Back, false, cx);
        swipe((200., 600.), (200., 200.), cx);
        tap((200., 200.), cx);
        assert_eq!(page.taps.get(), 0);
        tap((200., 200.), cx);
        assert_eq!(page.taps.get(), 1);
    }

    #[gpui::test]
    fn a_pull_down_counts_anywhere(cx: &mut TestAppContext) {
        assert_eq!(after(Swipe::Down, (200., 400.), (205., 520.), cx), (1, false));
    }
}
