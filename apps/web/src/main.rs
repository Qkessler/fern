//! Fern in the browser: a thin shell that mounts the shared views. Build it with `script/web-build`.

#[cfg(target_arch = "wasm32")]
mod app;
#[cfg(target_arch = "wasm32")]
mod attention_bar;
#[cfg(target_arch = "wasm32")]
mod connect_form;
#[cfg(target_arch = "wasm32")]
mod connection;
#[cfg(target_arch = "wasm32")]
mod page;
#[cfg(target_arch = "wasm32")]
mod reminders;
#[cfg(target_arch = "wasm32")]
mod shell;
#[cfg(target_arch = "wasm32")]
mod storage;
#[cfg(target_arch = "wasm32")]
mod sync;
#[cfg(target_arch = "wasm32")]
mod sync_state;
#[cfg(all(target_arch = "wasm32", feature = "test-hooks"))]
mod test_hooks;
#[cfg(target_arch = "wasm32")]
mod text_fields;

#[cfg(target_arch = "wasm32")]
fn main() {
    app::run();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("Fern's web app runs in a browser. Build it with script/web-build.");
    std::process::exit(1);
}
