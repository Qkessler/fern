//! Starts GPUI in the page, installs the globals the shared views expect and opens the window.

use std::rc::Rc;

use anyhow::{Context as _, Result};
use assets::Assets;
use desktop_common::logging::{log_error, log_warn};
use fern_core::Store;
use fern_i18n::{CurrentLocale, Locale};
use futures::channel::mpsc::unbounded;
use gpui::{App, AppContext as _, WindowOptions};

use crate::shell::WebShell;
use crate::storage::Progress;
use crate::sync::Sync;
use crate::{page, storage, text_fields};

pub fn run() {
    page::report_panics();
    let platform = gpui_platform::current_platform(false);
    let text_system = platform.text_system();
    gpui::Application::with_platform(platform)
        .with_assets(Assets)
        .run(move |cx| {
            ui::init_label_metrics(text_system, cx);
            match open(cx) {
                Ok(()) => page::ready(),
                Err(err) => page::failed(&format!("{err:#}")),
            }
        });
}

fn open(cx: &mut App) -> Result<()> {
    let mut store = storage::open().context("cannot open the tasks")?;
    let (save_later, commits_to_save) = unbounded();
    let (send_later, commits_to_send) = unbounded();
    let progress = Progress::default();
    // The first save is for what opening the store may have migrated or created.
    progress.note_commit();
    let committed = progress.clone();
    store.on_commit(move || {
        committed.note_commit();
        save_later.unbounded_send(()).ok();
        send_later.unbounded_send(()).ok();
    })?;
    let store = Rc::new(store);
    init_globals(&store, cx)?;
    if page::has_touch() {
        ui::InputMode::Touch.set(cx);
        text_fields::install(cx);
    }
    storage::keep_saved(store.clone(), progress, commits_to_save, cx);
    let sync = cx.new(|cx| Sync::new(store.clone(), commits_to_send, cx));
    #[cfg(feature = "test-hooks")]
    crate::test_hooks::install(store.clone(), sync.clone(), cx.to_async(), cx.global::<CurrentLocale>().0);
    cx.open_window(WindowOptions::default(), |window, cx| cx.new(|cx| WebShell::new(store, sync, window, cx)))
        .context("cannot open the window")?;
    Ok(())
}

fn init_globals(store: &Rc<Store>, cx: &mut App) -> Result<()> {
    desktop_common::RuntimeConfig::init(cx);
    desktop_common::zoom::UiZoom::load(store).install(store.clone(), cx);
    theme::init(cx);
    let preferences = store.preferences()?;
    desktop_common::ActivePreferences::sync_from_preferences(
        &preferences,
        desktop_common::sound::enabled(store),
        cx,
    );
    Assets.load_fonts(cx).context("cannot load the fonts")?;
    let locale = store
        .setting("locale")?
        .and_then(|code| Locale::from_code(&code))
        .unwrap_or_else(Locale::system);
    cx.set_global(CurrentLocale(locale));
    match desktop_common::keymap::reload(&Assets, cx) {
        Ok(errors) => errors.iter().for_each(|err| log_warn("keymap", err)),
        Err(err) => log_error("keymap", format!("failed to load the keymap: {err:#}")),
    }
    Ok(())
}
