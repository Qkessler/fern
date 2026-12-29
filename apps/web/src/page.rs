//! The page around the canvas, in `page/boot.js`: its loading and error states and browser events.

use wasm_bindgen::prelude::*;

// Not through `window`: code of a page that is being reloaded can still run for a moment, and by then
// `window` is the next page.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = __fernPage, js_name = ready)]
    pub fn ready();

    #[wasm_bindgen(js_namespace = __fernPage, js_name = failed)]
    pub fn failed(details: &str);

    #[wasm_bindgen(js_namespace = __fernPage, js_name = signIn)]
    pub fn sign_in();

    /// Whether the browser has moved on to another page, or to this one again.
    #[wasm_bindgen(js_namespace = __fernPage, js_name = isLeft)]
    fn is_left() -> bool;

    /// Whether the main pointer is a finger.
    #[wasm_bindgen(js_namespace = __fernPage, js_name = hasTouch)]
    pub fn has_touch() -> bool;

    #[wasm_bindgen(js_namespace = __fernPage, js_name = onWake)]
    fn listen_for_wake(wake: &JsValue);
}

/// Calls `wake` when the user comes back to the page and when the connection does.
pub fn on_wake(wake: impl Fn() + 'static) {
    listen_for_wake(&Closure::<dyn Fn()>::new(wake).into_js_value());
}

/// A panic leaves the app unusable, so the page has to say so, besides the console message.
pub fn report_panics() {
    gpui_platform::web_init();
    let log_to_console = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // GPUI panics when a promise wakes it after its window is gone. Nobody is left to tell.
        if is_left() {
            return;
        }
        log_to_console(info);
        failed(&info.to_string());
    }));
}
