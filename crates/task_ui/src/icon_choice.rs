//! Icons to choose from in a row. A mouse learns what they mean from their tooltips. A finger has
//! none, so there the words are below the icons.

use gpui::px;
use ui::prelude::*;
use ui::InputMode;

const WORDED_HEIGHT: Pixels = px(56.);

/// The height of a choice that has `height` for a mouse.
pub fn choice_height(height: Pixels, cx: &App) -> Pixels {
    if InputMode::of(cx).is_touch() { WORDED_HEIGHT } else { height }
}

pub fn icon_choice(icon: Icon, words: &'static str, cx: &App) -> AnyElement {
    if !InputMode::of(cx).is_touch() {
        return icon.into_any_element();
    }
    v_flex()
        .w_full()
        .min_w_0()
        .items_center()
        .gap_1()
        .child(icon)
        .child(
            div()
                .w_full()
                .px(px(2.))
                .text_center()
                .text_size(LabelSize::XSmall.pixels())
                .line_height(px(13.))
                .text_color(cx.theme().colors().text_muted)
                .line_clamp(2)
                .child(words),
        )
        .into_any_element()
}
