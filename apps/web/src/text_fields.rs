//! The browser's own text fields over Fern's, made by `page/native_fields.js`. They hold secrets as
//! well, so nothing here logs what is typed.

use std::rc::Rc;

use assets::Assets;
use desktop_common::text_input::native_field::{self, Active, FieldEvent, FieldId, FieldKind, FieldText, NativeField, NativeFieldHost};
use gpui::{App, AsyncApp, FontWeight, Hsla, Keystroke, Modifiers, Pixels, Rgba, px};
use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

const FONTS: [(&str, &str, FontWeight); 5] = [
    ("IBM Plex Sans", "fonts/IBMPlexSans-Regular.ttf", FontWeight::NORMAL),
    ("IBM Plex Sans", "fonts/IBMPlexSans-Medium.ttf", FontWeight::MEDIUM),
    ("IBM Plex Sans", "fonts/IBMPlexSans-SemiBold.ttf", FontWeight::SEMIBOLD),
    ("IBM Plex Sans", "fonts/IBMPlexSans-Bold.ttf", FontWeight::BOLD),
    ("IBM Plex Serif", "fonts/IBMPlexSerif-Regular.ttf", FontWeight::NORMAL),
];

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = __fernPage, js_name = startTextFields)]
    fn start(handlers: &JsValue, fonts: &Array) -> PageFields;

    type PageFields;

    #[wasm_bindgen(method)]
    fn show(this: &PageFields, places: &Array) -> JsValue;

    #[wasm_bindgen(method)]
    fn write(this: &PageFields, id: f64, text: &str, selection_start: u32, selection_end: u32);
}

struct Host(PageFields);

pub fn install(cx: &mut App) {
    let fonts = FONTS
        .iter()
        .filter_map(|(family, path, weight)| {
            let font = Assets::get(path)?;
            let data = Uint8Array::from(font.data.as_ref());
            Some(object([("family", (*family).into()), ("weight", weight.0.into()), ("data", data.into())]))
        })
        .collect::<Array>();
    let fields = start(&handlers(cx.to_async()), &fonts);
    native_field::install(Rc::new(Host(fields)), cx);
}

fn handlers(app: AsyncApp) -> JsValue {
    let on_focus = app.clone();
    let focused = Closure::<dyn Fn(f64)>::new(move |id: f64| {
        on_focus.update(|cx| native_field::handle(id as u64, FieldEvent::Focused, cx));
    });
    let on_blur = app.clone();
    let blurred = Closure::<dyn Fn(f64)>::new(move |id: f64| {
        on_blur.update(|cx| native_field::handle(id as u64, FieldEvent::Blurred, cx));
    });
    let on_edit = app.clone();
    let edited = Closure::<dyn Fn(f64, String, u32, u32, bool)>::new(
        move |id: f64, text: String, start: u32, end: u32, composing: bool| {
            let edit = FieldEvent::Edited { text, selection: start as usize..end as usize, composing };
            on_edit.update(|cx| native_field::handle(id as u64, edit, cx));
        },
    );
    let on_paste = app.clone();
    let pasted = Closure::<dyn Fn(f64, String) -> bool>::new(move |id: f64, text: String| {
        on_paste.update(|cx| native_field::paste(id as u64, text, cx))
    });
    let key = Closure::<dyn Fn(f64, String, bool, bool, bool) -> bool>::new(
        move |id: f64, key: String, shortcut: bool, shift: bool, alt: bool| {
            let modifiers = Modifiers { shift, alt, ..if shortcut { Modifiers::secondary_key() } else { Modifiers::default() } };
            app.update(|cx| native_field::press_key(id as u64, Keystroke { modifiers, key, key_char: None }, cx))
        },
    );
    object([
        ("focused", focused.into_js_value()),
        ("blurred", blurred.into_js_value()),
        ("edited", edited.into_js_value()),
        ("pasted", pasted.into_js_value()),
        ("key", key.into_js_value()),
    ])
}

impl NativeFieldHost for Host {
    fn show(&self, fields: &[NativeField]) -> Option<Active> {
        let places = fields.iter().map(place).collect::<Array>();
        let active = self.0.show(&places);
        let number = |name: &str| Reflect::get(&active, &name.into()).ok()?.as_f64();
        Some(Active { id: number("id")? as u64, text_height: number("height").map(|height| px(height as f32)) })
    }

    fn write(&self, id: FieldId, FieldText { text, selection }: &FieldText) {
        self.0.write(id as f64, text, selection.start as u32, selection.end as u32);
    }
}

fn place(field: &NativeField) -> JsValue {
    let NativeField { bounds, visible, style, .. } = field;
    let kind = match field.kind {
        FieldKind::SingleLine => "single-line",
        FieldKind::MultiLine => "multi-line",
        FieldKind::Password => "password",
    };
    let place = object([
        ("id", (field.id as f64).into()),
        ("kind", kind.into()),
        ("x", pixels(bounds.origin.x)),
        ("y", pixels(bounds.origin.y)),
        ("width", pixels(bounds.size.width)),
        ("height", pixels(bounds.size.height)),
        ("clipTop", pixels(visible.top() - bounds.top())),
        ("clipRight", pixels(bounds.right() - visible.right())),
        ("clipBottom", pixels(bounds.bottom() - visible.bottom())),
        ("clipLeft", pixels(visible.left() - bounds.left())),
        ("fontFamily", font_family(&style.font_family).into()),
        ("fontSize", pixels(style.font_size)),
        ("fontWeight", style.font_weight.0.into()),
        ("lineHeight", pixels(style.line_height)),
        ("text", css_color(style.text).into()),
        ("placeholderColor", css_color(style.placeholder).into()),
        ("caret", css_color(style.caret).into()),
        ("placeholder", field.placeholder.as_ref().into()),
        ("readOnly", field.read_only.into()),
        ("focused", field.focused.into()),
        ("partlyCovered", field.partly_covered.into()),
        ("looksNative", field.looks_native.into()),
    ]);
    if let Some(write) = &field.write {
        set(&place, "value", &write.text.as_ref().into());
        set(&place, "selectionStart", &(write.selection.start as f64).into());
        set(&place, "selectionEnd", &(write.selection.end as f64).into());
    }
    place
}

/// The browser has only the bundled fonts, and GPUI uses IBM Plex Sans in place of any other.
fn font_family(name: &str) -> &'static str {
    if name == "IBM Plex Serif" { "'IBM Plex Serif', system-ui" } else { "'IBM Plex Sans', system-ui" }
}

fn css_color(color: Hsla) -> String {
    let Rgba { r, g, b, a } = color.into();
    let byte = |channel: f32| (channel * 255.).round();
    format!("rgba({}, {}, {}, {a})", byte(r), byte(g), byte(b))
}

fn pixels(value: Pixels) -> JsValue {
    f32::from(value).into()
}

fn object<const COUNT: usize>(entries: [(&str, JsValue); COUNT]) -> JsValue {
    let object = Object::new();
    for (name, value) in entries {
        set(&object, name, &value);
    }
    object.into()
}

fn set(object: &JsValue, name: &str, value: &JsValue) {
    Reflect::set(object, &name.into(), value).unwrap_or_else(|error| wasm_bindgen::throw_val(error));
}
