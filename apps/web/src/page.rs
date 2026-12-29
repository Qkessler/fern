//! The HTML around the canvas: the loading and error states in `page/boot.js`.

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__fernPage"], js_name = ready)]
    pub fn ready();

    #[wasm_bindgen(js_namespace = ["window", "__fernPage"], js_name = failed)]
    pub fn failed(details: &str);
}

/// A panic leaves the app unusable, so the page has to say so, besides the console message.
pub fn report_panics() {
    gpui_platform::web_init();
    let log_to_console = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log_to_console(info);
        failed(&info.to_string());
    }));
}
