//! The section's dialogs: a card in the middle of a wide window, a sheet within a thumb's reach in a
//! compact one.

use std::rc::Rc;

use ui::{BottomSheet, Modal, WidthClass};

use super::*;

pub(super) type Dismiss = Rc<dyn Fn(&mut App)>;

#[derive(IntoElement)]
pub(super) struct Panel {
    id: &'static str,
    compact: bool,
    width: Pixels,
    max_height: Option<Pixels>,
    padding: Pixels,
    gap: Pixels,
    on_dismiss: Option<Dismiss>,
    on_pull: Option<Dismiss>,
    children: Vec<AnyElement>,
}

impl Panel {
    pub(super) fn new(id: &'static str, window: &Window) -> Self {
        Self {
            id,
            compact: WidthClass::of(window) == WidthClass::Compact,
            width: px(420.),
            max_height: None,
            padding: px(20.),
            gap: px(12.),
            on_dismiss: None,
            on_pull: None,
            children: Vec::new(),
        }
    }

    pub(super) fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// For a card, whose content scrolls beyond it.
    pub(super) fn max_height(mut self, max_height: Pixels) -> Self {
        self.max_height = Some(max_height);
        self
    }

    pub(super) fn padding(mut self, padding: Pixels) -> Self {
        self.padding = padding;
        self
    }

    pub(super) fn gap(mut self, gap: Pixels) -> Self {
        self.gap = gap;
        self
    }

    /// Runs for a click beside it, and for pulling a sheet down.
    pub(super) fn on_dismiss(mut self, dismiss: Dismiss) -> Self {
        self.on_dismiss = Some(dismiss);
        self
    }

    /// As `on_dismiss`, but only for a sheet.
    pub(super) fn on_pull(mut self, dismiss: Dismiss) -> Self {
        self.on_pull = Some(dismiss);
        self
    }
}

impl ParentElement for Panel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl gpui::RenderOnce for Panel {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        if self.compact {
            let content = v_flex().px_2().pb_2().gap(self.gap).children(self.children);
            // Below the menus that open from it.
            let sheet = BottomSheet::new(self.id, content).priority(0);
            return match self.on_dismiss.or(self.on_pull) {
                Some(dismiss) => sheet.on_dismiss(move |_, cx| dismiss(cx)).into_any_element(),
                None => sheet.into_any_element(),
            };
        }
        Modal::new(self.id)
            .width(self.width)
            .padding(self.padding)
            .gap(self.gap)
            .when_some(self.max_height, |modal, max_height| modal.max_height(max_height))
            .when_some(self.on_dismiss, |modal, dismiss| modal.on_dismiss(move |_, _, cx| dismiss(cx)))
            .children(self.children)
            .into_any_element()
    }
}

impl FocusView {
    pub(super) fn dismiss_panel(&self, dismiss: fn(&mut Self, &mut Context<Self>), cx: &Context<Self>) -> Dismiss {
        let view = cx.entity().downgrade();
        Rc::new(move |cx| {
            view.update(cx, dismiss).ok();
        })
    }
}
