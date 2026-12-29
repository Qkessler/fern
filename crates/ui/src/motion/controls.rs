use std::{cell::Cell, rc::Rc};

use gpui::{
    App, Bounds, BoxShadow, ElementId, HitboxBehavior, Hsla, IntoElement, LongPressEvent, MouseButton, MouseUpEvent,
    Pixels, ScrollWheelEvent, StatefulInteractiveElement, Styled, TouchDragEvent, TouchPhase, Window, canvas, fill,
    point, px, size, RenderOnce,
};
use theme::ActiveTheme as _;

use super::{MICRO, NORMAL, Track, state, tint, values};
use crate::InputMode;

#[derive(Clone, Copy, Default)]
struct Pointer {
    hover: bool,
    down: bool,
}

struct ControlState {
    pointer: Rc<Cell<Pointer>>,
    amount: Track<2>,
}

/// A button face is drawn behind the label at its natural size. Only the paint
/// contracts on press. The full target remains available to the pointer.
pub struct Feedback {
    pointer: Rc<Cell<Pointer>>,
    owner: gpui::EntityId,
    pub hover: f32,
    pub press: f32,
}

impl Feedback {
    pub fn new(id: ElementId, window: &mut Window, cx: &App) -> Self {
        let now = cx.background_executor().now();
        state(window, id, |s: Option<ControlState>, window| {
            let mut s = s.unwrap_or_else(|| ControlState {
                pointer: Rc::default(),
                amount: Track::at([0.; 2], now),
            });
            let pointer = s.pointer.get();
            // The pointer stays where a finger last tapped.
            let hovers = pointer.hover && (pointer.down || !InputMode::of(cx).is_touch());
            let target = [f32::from(hovers), f32::from(pointer.down && !cx.reduce_motion())];
            let [hover, press] = s.amount.update(target, now, MICRO, cx.reduce_motion());
            if [hover, press] != target {
                window.request_animation_frame();
            }
            (Self { pointer: s.pointer.clone(), owner: window.current_view(), hover, press }, s)
        })
    }

    pub fn hovered(&self) -> bool { self.pointer.get().hover }

    pub fn bind<E: StatefulInteractiveElement>(self, el: E) -> E {
        let owner = self.owner;
        let hover = self.pointer.clone();
        let press = self.pointer.clone();
        let release = self.pointer.clone();
        el.on_hover(move |on, _, cx| {
            let previous = hover.get();
            hover.set(Pointer { hover: *on, down: *on && previous.down });
            cx.notify(owner);
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            press.set(Pointer { hover: true, down: true });
            cx.notify(owner);
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| {
            if release.get().down {
                release.set(Pointer { down: false, ..release.get() });
                cx.notify(owner);
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            if self.pointer.get().down {
                self.pointer.set(Pointer::default());
                cx.notify(owner);
            }
        })
    }

    pub fn surface(&self, base: Hsla, hover: Hsla, border: Option<Hsla>) -> impl IntoElement + use<> {
        let press = self.press;
        let color = tint(base, hover, self.hover).opacity(1. - 0.12 * press);
        let pointer = self.pointer.clone();
        let owner = self.owner;
        canvas(
            |bounds, window, cx| {
                InputMode::of(cx).is_touch().then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal))
            },
            move |bounds, hitbox, window, _| {
                if let Some(hitbox) = hitbox {
                    show_touch(pointer, owner, hitbox, window);
                }
                let inset_x = (bounds.size.width * 0.015).min(px(2.)) * press;
                let inset_y = bounds.size.height * (0.025 * press);
                let frame = Bounds::new(
                    bounds.origin + point(inset_x, inset_y),
                    bounds.size - size(inset_x * 2., inset_y * 2.),
                );
                let mut quad = fill(frame, color).corner_radii(px(6.));
                if let Some(border) = border {
                    quad = quad.border_widths(px(1.)).border_color(border);
                }
                window.paint_quad(quad);
            },
        ).absolute().inset_0()
    }
}

/// GPUI clicks when the finger lifts. This shows the press while it is down, until it turns out to
/// scroll or to open a menu.
fn show_touch(pointer: Rc<Cell<Pointer>>, owner: gpui::EntityId, hitbox: gpui::Hitbox, window: &mut Window) {
    let set = move |down: bool, cx: &mut App| {
        if pointer.get().down != down {
            pointer.set(Pointer { hover: down, down });
            cx.notify(owner);
        }
    };
    let release_to_scroll = set.clone();
    let release_to_menu = set.clone();
    let release = set.clone();
    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
        if phase.bubble() && event.phase == TouchPhase::Started {
            set(hitbox.is_hovered(window), cx);
        }
    });
    window.on_mouse_event(move |_: &ScrollWheelEvent, phase, _, cx| {
        if phase.capture() {
            release_to_scroll(false, cx);
        }
    });
    window.on_mouse_event(move |_: &LongPressEvent, phase, _, cx| {
        if phase.capture() {
            release_to_menu(false, cx);
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase.capture() {
            release(false, cx);
        }
    });
}

/// Shows a finger's press on its parent, which must be `relative()`. For rows that are not one of
/// this crate's controls.
#[derive(IntoElement)]
pub struct TouchHighlight {
    id: ElementId,
}

impl TouchHighlight {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self { id: id.into() }
    }
}

impl RenderOnce for TouchHighlight {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let hover = cx.theme().colors().element_hover;
        Feedback::new(self.id, window, cx).surface(hover.opacity(0.), hover, None)
    }
}

/// A selected child reports its bounds in prepaint. A sibling behind the children
/// paints the interpolated selection in parent-local coordinates, including variable
/// label widths and padding. No hitboxes, remeasurement or timers are needed.
#[derive(Clone, Default)]
pub struct Indicator(Rc<Cell<Option<Bounds<Pixels>>>>);

impl Indicator {
    pub fn marker(&self) -> impl IntoElement + use<> {
        let marker = self.0.clone();
        canvas(move |bounds, _, _| marker.set(Some(bounds)), |_, (), _, _| {})
            .absolute().inset_0()
    }

    pub fn background(
        &self, id: ElementId, color: Hsla, border: Option<Hsla>, radius: Pixels,
    ) -> impl IntoElement + use<> {
        let marker = self.0.clone();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let Some(target) = marker.get() else { return };
                let delta = target.origin - bounds.origin;
                let [x, y, w, h] = values(
                    id,
                    [delta.x.into(), delta.y.into(), target.size.width.into(), target.size.height.into()],
                    NORMAL, window, cx,
                );
                let frame = Bounds::new(
                    bounds.origin + point(px(x), px(y)), size(px(w), px(h)),
                );
                let mut quad = fill(frame, color).corner_radii(radius);
                if let Some(border) = border {
                    window.paint_drop_shadows(frame, radius.into(), &[
                        BoxShadow::new(px(0.), px(1.), gpui::black().opacity(0.10)).blur_radius(px(3.))
                    ]);
                    quad = quad.border_widths(px(1.)).border_color(border);
                }
                window.paint_quad(quad);
            },
        ).absolute().inset_0()
    }
}

/// Two halves of a play triangle become the two pause bars. Its layout and
/// center of mass stay fixed while the click action switches immediately.
#[derive(IntoElement)]
pub struct Playback {
    pub playing: bool,
    pub size: Pixels,
    pub color: Hsla,
}

impl gpui::RenderOnce for Playback {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = super::value("playback", f32::from(self.playing), NORMAL, window, cx);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let p = |x: f32, y: f32| bounds.origin + point(
                    bounds.size.width * (x / 20.), bounds.size.height * (y / 20.),
                );
                let mid = super::mix(11., 8., t);
                let far = super::mix(11., 12., t);
                let inner = super::mix(6.5, 3., t);
                let tip = super::mix(10., 3., t);
                for points in [
                    [p(4., 3.), p(mid, inner), p(mid, 20. - inner), p(4., 17.)],
                    [p(far, inner), p(super::mix(18., 16., t), tip),
                     p(super::mix(18., 16., t), 20. - tip), p(far, 20. - inner)],
                ] {
                    let mut path = gpui::PathBuilder::fill();
                    path.move_to(points[0]);
                    for point in &points[1..] { path.line_to(*point); }
                    path.close();
                    if let Ok(shape) = path.build() {
                        window.paint_path(shape, self.color);
                    }
                }
            },
        ).size(self.size)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, PlatformInput, TestAppContext, TouchEvent, TouchId, VisualTestContext};

    use super::*;
    use crate::prelude::*;

    struct Host {
        hover: Rc<Cell<f32>>,
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let feedback = Feedback::new("control".into(), window, cx);
            self.hover.set(feedback.hover);
            let surface = feedback.surface(gpui::transparent_black(), gpui::black(), None);
            feedback.bind(div().id("control").relative().size_full()).child(surface)
        }
    }

    fn control(mode: InputMode, cx: &mut TestAppContext) -> (Rc<Cell<f32>>, &mut VisualTestContext) {
        cx.update(theme::init);
        cx.update(|cx| mode.set(cx));
        let hover = Rc::new(Cell::new(0.));
        let (_, cx) = cx.add_window_view(|_, _| Host { hover: hover.clone() });
        cx.run_until_parked();
        (hover, cx)
    }

    fn settle(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.executor().advance_clock(NORMAL);
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }

    fn touch(phase: TouchPhase, y: f32, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            let touch = TouchEvent { id: TouchId(1), phase, position: point(px(20.), px(y)), ..Default::default() };
            window.dispatch_event(PlatformInput::Touch(touch), cx);
        });
        settle(cx);
    }

    #[gpui::test]
    fn a_control_stays_highlighted_under_a_mouse(cx: &mut TestAppContext) {
        let (hover, cx) = control(InputMode::Mouse, cx);
        cx.simulate_mouse_move(point(px(20.), px(20.)), None, Modifiers::default());
        cx.simulate_click(point(px(20.), px(20.)), Modifiers::default());
        settle(cx);
        assert_eq!(hover.get(), 1.);
    }

    #[gpui::test]
    fn a_control_is_highlighted_only_while_a_finger_presses_it(cx: &mut TestAppContext) {
        let (hover, cx) = control(InputMode::Touch, cx);
        touch(TouchPhase::Started, 20., cx);
        assert_eq!(hover.get(), 1.);
        touch(TouchPhase::Ended, 20., cx);
        assert_eq!(hover.get(), 0.);
    }

    #[gpui::test]
    fn scrolling_takes_the_highlight_away(cx: &mut TestAppContext) {
        let (hover, cx) = control(InputMode::Touch, cx);
        touch(TouchPhase::Started, 20., cx);
        touch(TouchPhase::Moved, 60., cx);
        assert_eq!(hover.get(), 0.);
    }
}
