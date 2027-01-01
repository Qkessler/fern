use fern_core::matrix::{MatrixDate, MatrixKind, QuadrantRule};
use fern_core::Priority;
use gpui::FontWeight;
use ui::prelude::*;
use ui::{BottomSheet, Placement, PopoverAttachment, adaptive::TOUCH_TARGET, popover};

use desktop_common::habit_helpers::HABIT_EMOJI;
use fern_i18n as i18n;

use crate::MatrixView;
use crate::compact::{CARD_PRIORITY, CONFIRM_PRIORITY};

impl MatrixView {
    fn has_unsaved_edit(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|(quadrant, rule)| {
            let (_, title) = self.quadrant_title(*quadrant, i18n::t(cx));
            *rule != self.rules[*quadrant] || self.name_input.read(cx).text() != title.as_ref()
        })
    }

    /// Closes the dialog. A finger does that by accident too, so there it asks before it drops changes.
    pub(crate) fn close_edit(&mut self, cx: &mut Context<Self>) {
        if self.is_adapted(cx) && self.has_unsaved_edit(cx) {
            self.confirm_discard = true;
            cx.notify();
        } else {
            self.finish_edit(None, cx);
        }
    }

    /// The dialog "Edit Matrix": custom name (with emoji picker & validation), lists, tags
    /// (case-insensitive + unavailable tag chips), dates, priorities, and item type. A click outside
    /// the card does nothing.
    pub(crate) fn render_edit_dialog(
        &self,
        quadrant: usize,
        rule: &QuadrantRule,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let theme = cx.theme().clone();
        let compact = self.is_compact();
        let typed_name = self.name_input.read(cx).text().to_owned();
        let name_valid = QuadrantRule::validate_name(&typed_name);

        let chip = |id: SharedString, label: SharedString, on: bool, change: Box<dyn Fn(&mut QuadrantRule)>| {
            ToggleChip::new(id, label)
                .toggle_state(on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((_, rule)) = this.editing.as_mut() {
                        change(rule);
                    }
                    cx.notify();
                }))
        };
        fn toggle<T: PartialEq + Clone>(items: &mut Vec<T>, item: &T) {
            match items.iter().position(|i| i == item) {
                Some(at) => {
                    items.remove(at);
                }
                None => items.push(item.clone()),
            }
        }
        fn toggle_tag_ci(items: &mut Vec<String>, tag: &str) {
            let lower = tag.to_lowercase();
            match items.iter().position(|t| t.to_lowercase() == lower) {
                Some(at) => {
                    items.remove(at);
                }
                None => items.push(tag.to_owned()),
            }
        }
        let row = |label: &'static str, chips: Vec<ToggleChip>| {
            if compact {
                return v_flex()
                    .gap_2()
                    .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
                    .child(h_flex().min_w_0().flex_wrap().gap_2().children(chips))
                    .into_any_element();
            }
            h_flex()
                .gap_2()
                .items_start()
                .child(div().w(px(74.)).flex_none().pt_1().child(Label::new(label).size(LabelSize::Small).color(Color::Muted)))
                .child(div().flex_1().min_w_0().flex().flex_wrap().gap_1p5().children(chips))
                .into_any_element()
        };
        let all = |id: &'static str, empty: bool, clear: Box<dyn Fn(&mut QuadrantRule)>| {
            chip(id.into(), strings.filter_all.into(), empty, clear)
        };

        // Lists
        let mut list_chips = vec![all("matrix-lists-all", rule.lists.is_empty(), Box::new(|r: &mut QuadrantRule| r.lists.clear()))];
        let list_tree = fern_core::ListTree::build(&self.lists);
        let active_lists = list_tree.flatten_active_with_depth(|_| true);
        let active_list_ids: std::collections::HashSet<_> = active_lists.iter().map(|(list, _)| list.id).collect();
        let selected_lists: std::collections::HashSet<_> = rule.lists.iter().copied().collect();
        let unavailable_lists = rule
            .lists
            .iter()
            .flatten()
            .copied()
            .filter(|id| !active_list_ids.contains(id))
            .map(|id| {
                let label = self
                    .lists
                    .iter()
                    .find(|list| list.id == id)
                    .map_or_else(|| strings.matrix_unavailable_list.to_owned(), |list| list.name.clone());
                (Some(id), label)
            });
        let list_choices = std::iter::once((None, strings.inbox.to_owned()))
            .chain(active_lists.into_iter().map(|(list, _)| {
                (Some(list.id), list_tree.path_label(list.id, " / "))
            }))
            .chain(unavailable_lists);
        for (id, name) in list_choices {
            list_chips.push(chip(
                SharedString::from(format!("matrix-list-{}", id.map_or("inbox".to_owned(), |i| i.to_string()))),
                name.into(),
                selected_lists.contains(&id),
                Box::new(move |r: &mut QuadrantRule| toggle(&mut r.lists, &id)),
            ));
        }

        // Tags (case-insensitive matching + display stale/unavailable tags)
        let mut tag_chips = vec![all("matrix-tags-all", rule.tags.is_empty(), Box::new(|r: &mut QuadrantRule| r.tags.clear()))];
        let selected_tags: std::collections::HashSet<String> = rule.tags.iter().map(|t| t.to_lowercase()).collect();
        let known_tags: std::collections::HashSet<String> = self.tags.iter().map(|t| t.name.to_lowercase()).collect();
        for opt in task_ui::tag_picker::ordered_tag_options(&self.tags, &[], &std::collections::HashSet::new()) {
            let name = opt.name.clone();
            let active = selected_tags.contains(&name.to_lowercase());
            let label = if opt.depth > 0 { opt.path } else { opt.name };
            tag_chips.push(chip(
                SharedString::from(format!("matrix-tag-{name}")),
                label.into(),
                active,
                Box::new(move |r: &mut QuadrantRule| toggle_tag_ci(&mut r.tags, &name)),
            ));
        }
        for stale in rule
            .tags
            .iter()
            .filter(|rt| !known_tags.contains(&rt.to_lowercase()))
        {
            let label = format!("{stale} ({})", strings.matrix_unavailable_tag);
            let remove_name = stale.clone();
            tag_chips.push(chip(
                SharedString::from(format!("matrix-tag-stale-{stale}")),
                label.into(),
                true,
                Box::new(move |r: &mut QuadrantRule| toggle_tag_ci(&mut r.tags, &remove_name)),
            ));
        }

        // Dates
        let mut date_chips = vec![all("matrix-dates-all", rule.dates.is_empty(), Box::new(|r: &mut QuadrantRule| r.dates.clear()))];
        for (i, date) in MatrixDate::ALL.into_iter().enumerate() {
            date_chips.push(chip(
                SharedString::from(format!("matrix-date-{i}")),
                strings.matrix_dates[i].into(),
                rule.dates.contains(&date),
                Box::new(move |r: &mut QuadrantRule| toggle(&mut r.dates, &date)),
            ));
        }

        // Priorities
        let mut priority_chips =
            vec![all("matrix-priorities-all", rule.priorities.is_empty(), Box::new(|r: &mut QuadrantRule| r.priorities.clear()))];
        for (priority, label) in [
            (Priority::High, strings.priority_high),
            (Priority::Medium, strings.priority_medium),
            (Priority::Low, strings.priority_low),
            (Priority::None, strings.priority_none),
        ] {
            priority_chips.push(chip(
                SharedString::from(format!("matrix-priority-{}", priority.to_i64())),
                label.into(),
                rule.priorities.contains(&priority),
                Box::new(move |r: &mut QuadrantRule| toggle(&mut r.priorities, &priority)),
            ));
        }

        // Type (All / Task / Note)
        let kind_chips: Vec<ToggleChip> = MatrixKind::ALL
            .into_iter()
            .enumerate()
            .map(|(i, kind)| {
                chip(
                    SharedString::from(format!("matrix-kind-{i}")),
                    strings.matrix_kinds[i].into(),
                    rule.kind == kind,
                    Box::new(move |r: &mut QuadrantRule| r.kind = kind),
                )
            })
            .collect();

        let name = v_flex()
            .flex_none()
            .gap_1()
            .child(
                h_flex()
                    .h(touch_size(px(34.), cx))
                    .px_2()
                    .gap_2()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if name_valid { theme.colors().border } else { theme.status().error })
                    .bg(theme.colors().background)
                    .child(Self::render_numeral(quadrant, &theme))
                    .child(div().flex_1().min_w_0().child(self.name_input.clone()))
                    .child(
                        div()
                            .relative()
                            .child(
                                IconButton::new("matrix-name-emoji", IconName::Smile)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::text(strings.habit_icon_tabs[1]))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.emoji_picker_open = !this.emoji_picker_open;
                                        cx.notify();
                                    })),
                            )
                            .when(self.emoji_picker_open, |el| {
                                el.child(PopoverAttachment::new(
                                    Placement::BelowRight,
                                    popover(cx)
                                        .w(px(236.))
                                        .p_2()
                                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                            this.emoji_picker_open = false;
                                            cx.notify();
                                        }))
                                        .child(div().flex().flex_wrap().gap_1().children(
                                            HABIT_EMOJI.iter().enumerate().map(|(i, emoji)| {
                                                div()
                                                    .id(SharedString::from(format!("matrix-em-{i}")))
                                                    .size(touch_size(px(28.), cx))
                                                    .rounded(px(6.))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(theme.colors().element_hover))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let current = this.name_input.read(cx).text().to_owned();
                                                        let next = if current.trim().is_empty() {
                                                            (*emoji).to_owned()
                                                        } else {
                                                            format!("{emoji} {current}")
                                                        };
                                                        this.name_input.update(cx, |inp, cx| inp.set_text(next, cx));
                                                        this.emoji_picker_open = false;
                                                        cx.notify();
                                                    }))
                                                    .child(*emoji)
                                            }),
                                        )),
                                ))
                            }),
                    ),
            )
            .when(!name_valid, |el| {
                el.child(Label::new(strings.matrix_invalid_name).size(LabelSize::XSmall).color(Color::Error))
            });
        let fields = v_flex()
            .gap_3()
            .child(row(strings.filter_lists, list_chips))
            .child(row(strings.tags, tag_chips))
            .child(row(strings.filter_date, date_chips))
            .child(row(strings.filter_priority, priority_chips))
            .child(row(strings.matrix_kind_label, kind_chips));
        if compact {
            return self.render_edit_sheet(name, fields, name_valid, window, cx);
        }

        let card = Modal::new("matrix-edit-backdrop")
            .width(px(500.))
            .max_height(px(600.))
            .child(
                h_flex()
                    .flex_none()
                    .justify_between()
                    .child(Label::new(strings.edit_matrix).size(LabelSize::Large).weight(FontWeight::SEMIBOLD))
                    .child(
                        IconButton::new("matrix-edit-x", IconName::X)
                            .icon_color(Color::Muted)
                            .tooltip(Tooltip::text(strings.close))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_edit(cx);
                            })),
                    ),
            )
            .child(name)
            .scrollable_body(fields)
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .pt_1()
                    .child(
                        Button::new("matrix-restore", strings.restore)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .on_click(cx.listener(|this, _, _, cx| this.finish_edit(Some(false), cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("matrix-close", strings.close)
                            .variant(ButtonVariant::Secondary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_edit(cx);
                            })),
                    )
                    .child(
                        Button::new("matrix-save", strings.save)
                            .variant(ButtonVariant::Primary)
                            .disabled(!name_valid)
                            .on_click(cx.listener(|this, _, _, cx| this.finish_edit(Some(true), cx))),
                    ),
            )
            .into_any_element();
        div()
            .absolute()
            .inset_0()
            .test_id(|| "matrix-edit-dialog".to_owned())
            .child(self.over_window(card, CARD_PRIORITY, window, cx))
            .children(self.render_confirm_discard(window, cx)).into_any_element()
    }

    /// Save stays at the top, where neither the keyboard nor a long list of chips hides it.
    fn render_edit_sheet(
        &self,
        name: impl IntoElement,
        fields: impl IntoElement,
        name_valid: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strings = i18n::t(cx);
        let header = h_flex()
            .flex_none()
            .min_h(TOUCH_TARGET)
            .gap_2()
            .child(
                div().flex_1().min_w_0().child(
                    Label::new(strings.edit_matrix).size(LabelSize::Large).weight(FontWeight::SEMIBOLD).truncate(),
                ),
            )
            .child(
                div().flex_none().test_id(|| "matrix-edit-save".to_owned()).child(
                    Button::new("matrix-save", strings.save)
                        .variant(ButtonVariant::Primary)
                        .disabled(!name_valid)
                        .on_click(cx.listener(|this, _, _, cx| this.finish_edit(Some(true), cx))),
                ),
            );
        let restore = Button::new("matrix-restore", strings.restore)
            .variant(ButtonVariant::Ghost)
            .on_click(cx.listener(|this, _, _, cx| this.finish_edit(Some(false), cx)));
        let body = v_flex().id("matrix-edit-fields").pt_1().pb_2().gap_5().child(fields).child(h_flex().child(restore));
        let content = v_flex()
            .test_id(|| "matrix-edit-sheet".to_owned())
            .h(BottomSheet::content_height(window))
            .px_2()
            .gap_3()
            .child(header)
            .child(name)
            .child(v_scroll("matrix-edit-scroll", body).flex_1().min_h_0());
        let view = cx.entity().downgrade();
        let sheet = BottomSheet::new("matrix-edit-sheet", content).priority(0).on_dismiss(move |_, cx| {
            view.update(cx, |this, cx| this.close_edit(cx)).ok();
        });
        div().child(sheet).children(self.render_confirm_discard(window, cx)).into_any_element()
    }

    fn render_confirm_discard(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let strings = i18n::t(cx);
        self.confirm_discard.then(|| {
            let dialog = ConfirmDialog::new(
                "matrix-discard-edit",
                strings.habit_discard_confirm,
                strings.cancel,
                strings.focus_discard,
            )
            .width(px(320.))
            .destructive(true)
            .on_cancel(cx.listener(|this, _, _, cx| {
                this.confirm_discard = false;
                cx.notify();
            }))
            .on_confirm(cx.listener(|this, _, _, cx| this.finish_edit(None, cx)))
            .into_any_element();
            self.over_window(dialog, CONFIRM_PRIORITY, window, cx)
        })
    }
}
