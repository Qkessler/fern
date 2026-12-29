//! Stable names for elements that tests look up. Native tests read them through GPUI's
//! `debug_bounds`. With the `test-hooks` feature the painted bounds are also kept in
//! [`painted`], which is how the browser scenarios find what to tap.

use gpui::{InteractiveElement, ParentElement};

pub trait TestId: InteractiveElement + ParentElement + Sized {
    fn test_id(self, id: impl FnOnce() -> String) -> Self {
        #[cfg(any(test, feature = "test-hooks"))]
        {
            let id = id();
            self.child(painted::probe(id.clone())).debug_selector(move || id)
        }
        #[cfg(not(any(test, feature = "test-hooks")))]
        self.debug_selector(id)
    }
}

impl<E: InteractiveElement + ParentElement> TestId for E {}

#[cfg(any(test, feature = "test-hooks"))]
pub mod painted {
    use std::cell::RefCell;

    use gpui::{Bounds, IntoElement, Pixels, Styled, canvas, px};

    #[derive(Clone, Debug, PartialEq)]
    pub struct PaintedElement {
        pub id: String,
        pub bounds: Bounds<Pixels>,
        /// The part of `bounds` left after clipping by the window and scrolling containers.
        pub visible: Bounds<Pixels>,
    }

    thread_local! {
        static FRAME: RefCell<Vec<PaintedElement>> = const { RefCell::new(Vec::new()) };
    }

    /// Forgets the previous frame. The root view calls this at the start of its render.
    pub fn begin_frame() {
        FRAME.with_borrow_mut(Vec::clear);
    }

    /// The named elements in the last frame that have a visible part, in paint order.
    pub fn visible_elements() -> Vec<PaintedElement> {
        FRAME.with_borrow(Clone::clone)
    }

    pub(super) fn probe(id: String) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                if visible.size.width > px(0.) && visible.size.height > px(0.) {
                    FRAME.with_borrow_mut(|frame| frame.push(PaintedElement { id, bounds, visible }));
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, IntoElement, Render, Styled, TestAppContext, Window, div, px};

    use super::painted::{begin_frame, visible_elements};
    use super::*;

    struct Clipped {
        show_second: bool,
    }

    impl Render for Clipped {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            begin_frame();
            let row = |name: &'static str| div().flex_none().h(px(30.)).test_id(move || name.to_owned());
            div()
                .w(px(100.))
                .h(px(40.))
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(row("first"))
                .children(self.show_second.then(|| row("second")))
                .child(row("last"))
        }
    }

    fn ids() -> Vec<String> {
        visible_elements().into_iter().map(|element| element.id).collect()
    }

    #[gpui::test]
    fn records_only_what_the_last_frame_shows(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Clipped { show_second: true });
        cx.run_until_parked();
        assert_eq!(ids(), ["first", "second"]);
        let second = visible_elements().remove(1);
        assert_eq!(second.bounds.size.height, px(30.));
        assert_eq!(second.visible.size.height, px(10.));
        assert_eq!(cx.debug_bounds("second"), Some(second.bounds));

        view.update(cx, |view, cx| {
            view.show_second = false;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(ids(), ["first", "last"]);
    }
}
