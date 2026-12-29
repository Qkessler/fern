use std::cell::{Cell, RefCell};

use gpui::{Focusable as _, IntoElement, Modifiers, Render, TestAppContext, VisualTestContext, div, prelude::*, px, size};
use ui::{InputMode, popover};

use super::*;
use crate::text_input::{Changed, MultiLinePasted, Submitted, Undo};

/// Stands in for a browser: remembers what its fields hold and which one has the keyboard.
#[derive(Default)]
struct Browser {
    fields: RefCell<Vec<NativeField>>,
    writes: RefCell<Vec<String>>,
    keyboard: Cell<Option<FieldId>>,
}

impl NativeFieldHost for Browser {
    fn show(&self, fields: &[NativeField]) -> Option<Active> {
        self.writes.borrow_mut().extend(fields.iter().filter_map(|field| Some(field.write.as_ref()?.text.to_string())));
        if let Some(focused) = fields.iter().find(|field| field.focused) {
            self.keyboard.set(Some(focused.id));
        }
        let shows_keyboard = |id: &FieldId| fields.iter().any(|field| field.id == *id && field.focused);
        self.keyboard.set(self.keyboard.get().filter(shows_keyboard));
        *self.fields.borrow_mut() = fields
            .iter()
            .map(|field| NativeField {
                placeholder: field.placeholder.clone(),
                style: field.style.clone(),
                write: field.write.clone(),
                ..*field
            })
            .collect();
        self.keyboard.get().map(|id| Active { id, text_height: None })
    }

    fn write(&self, _: FieldId, text: &FieldText) {
        self.writes.borrow_mut().push(text.text.to_string());
    }
}

struct Form {
    inputs: Vec<Entity<TextInput>>,
    covered: bool,
    scrolled_out: bool,
    corner_covered: bool,
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .text_size(px(14.))
            .line_height(px(20.))
            .child(crate::touch::track_input(window, cx))
            .when(self.scrolled_out, |form| form.overflow_hidden().pt(px(700.)))
            .children(self.inputs.iter().map(|input| div().h(px(40.)).w(px(300.)).child(input.clone())))
            .when(self.corner_covered, |form| form.child(popover(cx).absolute().top_0().left(px(200.)).size(px(200.))))
            .when(self.covered, |form| form.child(popover(cx).absolute().top_0().left_0().size_full()))
    }
}

fn setup<'a>(modes: &[Mode], cx: &'a mut TestAppContext) -> (Rc<Browser>, Entity<Form>, &'a mut VisualTestContext) {
    let browser = Rc::new(Browser::default());
    let host = browser.clone();
    cx.update(|cx| {
        theme::init(cx);
        assets::Assets.load_fonts(cx).unwrap();
        InputMode::Touch.set(cx);
        crate::keymap::reload(&assets::Assets, cx).unwrap();
        install(host, cx);
    });
    let modes = modes.to_vec();
    let (form, cx) = cx.add_window_view(|_, cx| Form {
        inputs: modes.into_iter().map(|mode| cx.new(|cx| TextInput::new(mode, "Placeholder", cx))).collect(),
        covered: false,
        scrolled_out: false,
        corner_covered: false,
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    cx.run_until_parked();
    (browser, form, cx)
}

fn input(form: &Entity<Form>, index: usize, cx: &mut VisualTestContext) -> (Entity<TextInput>, FieldId) {
    let input = cx.update(|_, cx| form.read(cx).inputs[index].clone());
    let id = input.entity_id().as_u64();
    (input, id)
}

fn send(id: FieldId, event: FieldEvent, cx: &mut VisualTestContext) {
    cx.cx.update(|cx| handle(id, event, cx));
    cx.run_until_parked();
}

fn typed(text: &str) -> FieldEvent {
    let end = text.encode_utf16().count();
    FieldEvent::Edited { text: text.to_owned(), selection: end..end, composing: false }
}

fn is_focused(input: &Entity<TextInput>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| input.read(cx).focus_handle.is_focused(window))
}

#[gpui::test]
fn a_real_field_lies_over_every_visible_input(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine, Mode::MultiLine], cx);
    let (first, id) = input(&form, 0, cx);
    {
        let fields = browser.fields.borrow();
        assert_eq!(fields.iter().map(|field| field.kind).collect::<Vec<_>>(), [FieldKind::SingleLine, FieldKind::MultiLine]);
        assert_eq!(fields[0].id, id);
        assert_eq!(fields[0].style.font_size, px(14.));
        assert_eq!(fields[0].bounds.size.height, px(20.));
        assert_eq!(fields[1].bounds.origin.y, px(40.));
    }
    cx.update(|_, cx| form.update(cx, |form, cx| {
        form.covered = true;
        cx.notify();
    }));
    cx.run_until_parked();
    assert!(browser.fields.borrow().is_empty(), "nothing takes a finger's tap through a popover");
    cx.update(|_, cx| form.update(cx, |form, cx| {
        form.covered = false;
        form.inputs.remove(1);
        cx.notify();
    }));
    cx.run_until_parked();
    assert_eq!(browser.fields.borrow().len(), 1);
    drop(first);
}

#[gpui::test]
fn focus_follows_the_real_field_and_the_other_way_around(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine, Mode::SingleLine], cx);
    let (first, first_id) = input(&form, 0, cx);
    let (second, second_id) = input(&form, 1, cx);
    browser.keyboard.set(Some(first_id));
    send(first_id, FieldEvent::Focused, cx);
    assert!(is_focused(&first, cx));

    cx.update(|window, cx| window.focus(&second.focus_handle(cx), cx));
    cx.run_until_parked();
    assert_eq!(browser.keyboard.get(), Some(second_id));
    cx.update(|_, cx| {
        assert!(first.read(cx).in_native_field.is_none());
        assert!(second.read(cx).in_native_field.is_some());
    });

    send(second_id, FieldEvent::Blurred, cx);
    assert!(!is_focused(&second, cx), "closing the keyboard ends editing");
}

#[gpui::test]
fn typing_reaches_the_input_without_being_written_back(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine], cx);
    let (input, id) = input(&form, 0, cx);
    let changes = Rc::new(Cell::new(0));
    let seen = changes.clone();
    cx.update(|_, cx| cx.subscribe(&input, move |_, _: &Changed, _| seen.set(seen.get() + 1)).detach());
    send(id, FieldEvent::Focused, cx);
    browser.writes.borrow_mut().clear();
    send(id, typed("Bäckerei 🥐"), cx);
    cx.update(|_, cx| {
        assert_eq!(input.read(cx).text(), "Bäckerei 🥐");
        assert_eq!(input.read(cx).selection(), 14..14);
    });
    assert_eq!(changes.get(), 1);
    assert!(browser.writes.borrow().is_empty());

    cx.update(|window, cx| input.update(cx, |input, cx| input.clear(window, cx)));
    cx.run_until_parked();
    assert_eq!(*browser.writes.borrow(), [""]);
}

#[gpui::test]
fn undo_takes_a_whole_composition_back(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine], cx);
    let (input, id) = input(&form, 0, cx);
    send(id, FieldEvent::Focused, cx);
    send(id, typed("買う "), cx);
    for text in ["買う g", "買う ぎゅ", "買う ぎゅうにゅう", "買う 牛乳"] {
        let end = text.encode_utf16().count();
        send(id, FieldEvent::Edited { text: text.to_owned(), selection: end..end, composing: true }, cx);
    }
    send(id, typed("買う 牛乳"), cx);
    browser.writes.borrow_mut().clear();
    cx.update(|window, cx| input.update(cx, |input, cx| input.undo(&Undo, window, cx)));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(input.read(cx).text(), "買う "));
    assert_eq!(*browser.writes.borrow(), ["買う "]);
}

#[gpui::test]
fn return_submits_one_line_and_continues_a_list(cx: &mut TestAppContext) {
    let (_, form, cx) = setup(&[Mode::SingleLine, Mode::MultiLine], cx);
    let (line, line_id) = input(&form, 0, cx);
    let (notes, notes_id) = input(&form, 1, cx);
    let submitted = Rc::new(RefCell::new(Vec::new()));
    let seen = submitted.clone();
    cx.update(|_, cx| cx.subscribe(&line, move |_, event: &Submitted, _| seen.borrow_mut().push(event.0.clone())).detach());
    let enter = || Keystroke { key: "enter".to_owned(), ..Default::default() };

    send(line_id, FieldEvent::Focused, cx);
    send(line_id, typed("Buy milk"), cx);
    assert!(cx.cx.update(|cx| press_key(line_id, enter(), cx)));
    assert_eq!(*submitted.borrow(), ["Buy milk"]);

    send(notes_id, FieldEvent::Focused, cx);
    send(notes_id, typed("Plain"), cx);
    assert!(!cx.cx.update(|cx| press_key(notes_id, enter(), cx)), "the real field adds the line");
    send(notes_id, typed("- milk"), cx);
    assert!(cx.cx.update(|cx| press_key(notes_id, enter(), cx)));
    cx.update(|_, cx| assert_eq!(notes.read(cx).text(), "- milk\n- "));
}

#[gpui::test]
fn pasted_lines_become_tasks_or_spaces(cx: &mut TestAppContext) {
    let (_, form, cx) = setup(&[Mode::SingleLine, Mode::MultiLine], cx);
    let (line, line_id) = input(&form, 0, cx);
    let (_, notes_id) = input(&form, 1, cx);
    assert!(!cx.cx.update(|cx| paste(line_id, "milk".to_owned(), cx)));
    assert!(!cx.cx.update(|cx| paste(notes_id, "milk\neggs".to_owned(), cx)));
    assert!(cx.cx.update(|cx| paste(line_id, "milk\r\neggs".to_owned(), cx)));
    cx.update(|_, cx| assert_eq!(line.read(cx).text(), "milk eggs"));

    let lines = Rc::new(RefCell::new(Vec::new()));
    let seen = lines.clone();
    cx.update(|_, cx| {
        line.update(cx, |input, _| input.intercept_multiline_paste = true);
        cx.subscribe(&line, move |_, event: &MultiLinePasted, _| seen.borrow_mut().extend(event.0.clone())).detach();
    });
    assert!(cx.cx.update(|cx| paste(line_id, "milk\neggs".to_owned(), cx)));
    assert_eq!(*lines.borrow(), ["milk", "eggs"]);
}

#[gpui::test]
fn typing_beside_a_title_link_keeps_the_link(cx: &mut TestAppContext) {
    let (_, form, cx) = setup(&[Mode::SingleLine], cx);
    let (input, id) = input(&form, 0, cx);
    cx.update(|_, cx| input.update(cx, |input, cx| {
        input.title_document = Some(fern_core::title_links::TitleDocument::new(""));
        input.set_text("Read [Fern](https://example.test) today", cx);
    }));
    cx.run_until_parked();
    send(id, typed("Read Fern tonight"), cx);
    cx.update(|_, cx| assert_eq!(input.read(cx).text(), "Read [Fern](https://example.test) tonight"));
}

#[gpui::test]
fn a_finger_gets_no_painted_caret_or_menu(cx: &mut TestAppContext) {
    let (_, form, cx) = setup(&[Mode::SingleLine], cx);
    let (input, _) = input(&form, 0, cx);
    cx.update(|_, cx| input.update(cx, |input, cx| input.set_text("Buy milk", cx)));
    let position = point(px(20.), px(10.));
    cx.simulate_mouse_down(position, gpui::MouseButton::Right, Modifiers::default());
    cx.update(|_, cx| assert!(!input.read(cx).has_context_menu()));
    cx.simulate_click(position, Modifiers::default());
    assert!(is_focused(&input, cx));
    cx.update(|_, cx| assert_eq!(input.read(cx).selection(), 8..8, "the real field places the caret"));
}

#[gpui::test]
fn two_frames_in_one_go_keep_the_fields(cx: &mut TestAppContext) {
    let (browser, _, cx) = setup(&[Mode::SingleLine], cx);
    cx.update(|window, cx| {
        for _ in 0..2 {
            window.refresh();
            window.draw(cx).clear(cx);
        }
    });
    assert_eq!(browser.fields.borrow().len(), 1);
}

#[gpui::test]
fn a_key_right_after_return_starts_a_new_text(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine], cx);
    let (input, id) = input(&form, 0, cx);
    cx.update(|_, cx| {
        cx.subscribe(&input, |input, _: &Submitted, cx| input.update(cx, |input, cx| input.set_text("", cx))).detach()
    });
    browser.keyboard.set(Some(id));
    send(id, FieldEvent::Focused, cx);
    send(id, typed("Buy milk"), cx);
    browser.writes.borrow_mut().clear();

    cx.cx.update(|cx| press_key(id, Keystroke::parse("enter").unwrap(), cx));
    assert_eq!(*browser.writes.borrow(), [""], "the real field is empty before a frame is drawn");
    cx.run_until_parked();
    assert_eq!(browser.writes.borrow().len(), 1);
}

#[gpui::test]
fn scrolling_the_edited_field_out_of_sight_keeps_the_keyboard(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine, Mode::SingleLine], cx);
    let (_, id) = input(&form, 0, cx);
    browser.keyboard.set(Some(id));
    send(id, FieldEvent::Focused, cx);
    cx.update(|_, cx| form.update(cx, |form, cx| {
        form.scrolled_out = true;
        cx.notify();
    }));
    cx.run_until_parked();
    let fields = browser.fields.borrow();
    assert_eq!(fields.iter().map(|field| field.id).collect::<Vec<_>>(), [id]);
    assert!(fields[0].visible.is_empty());
    assert_eq!(browser.keyboard.get(), Some(id));
}

#[gpui::test]
fn showing_a_password_keeps_its_text(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine], cx);
    let (input, id) = input(&form, 0, cx);
    send(id, typed("secret"), cx);
    browser.writes.borrow_mut().clear();
    cx.update(|_, cx| input.update(cx, |input, cx| input.set_masked(true, cx)));
    cx.run_until_parked();
    assert_eq!(*browser.writes.borrow(), ["secret"], "it gets a new real field");
}

#[gpui::test]
fn fern_draws_the_text_of_a_field_under_the_edge_of_a_popover(cx: &mut TestAppContext) {
    let (browser, form, cx) = setup(&[Mode::SingleLine], cx);
    let (input, id) = input(&form, 0, cx);
    browser.keyboard.set(Some(id));
    send(id, FieldEvent::Focused, cx);
    assert!(cx.update(|_, cx| input.read(cx).in_native_field.is_some()));
    cx.update(|_, cx| form.update(cx, |form, cx| {
        form.corner_covered = true;
        cx.notify();
    }));
    cx.run_until_parked();
    assert!(browser.fields.borrow()[0].partly_covered);
    assert_eq!(browser.keyboard.get(), Some(id));
    assert!(cx.update(|_, cx| input.read(cx).in_native_field.is_none()));
}
