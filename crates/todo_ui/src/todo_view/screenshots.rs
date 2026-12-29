//! Renders the Tasks screen to PNG files without a display. `script/task-screenshots` seeds a
//! database, points Vulkan at a software renderer and runs this ignored test.

use super::*;
use gpui::{AnyWindowHandle, HeadlessAppContext, Size, size};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type Stage = fn(&mut TodoView, &mut Window, &mut Context<TodoView>);

struct Scene {
    name: &'static str,
    stage: Stage,
    /// A field has the focus, so a phone shows its keyboard.
    typing: bool,
}

const SCENES: &[Scene] = &[
    Scene { name: "today", typing: false, stage: |_, _, _| {} },
    Scene { name: "list", typing: false, stage: |view, window, cx| {
        let work = view.lists.iter().find(|list| list.name == "Work").map(|list| list.id);
        view.select_view(work.map_or(View::Inbox, View::List), window, cx);
    } },
    Scene { name: "details", typing: false, stage: |view, _, cx| {
        if let Some(id) = task_named(view, "quarterly review") {
            view.open_task(id, cx);
        }
    } },
    Scene { name: "task-menu", typing: false, stage: |view, window, cx| {
        if let Some(id) = task_named(view, "quarterly review") {
            view.open_context_menu(id, gpui::point(px(420.), px(200.)), true, window, cx);
        }
    } },
    Scene { name: "due", typing: false, stage: |view, window, cx| start(view, "due", window, cx) },
    Scene { name: "priority", typing: false, stage: |view, _, cx| open_popup(view, "priority", cx) },
    Scene { name: "sort-menu", typing: false, stage: |view, window, cx| view.open_sort_menu(window, cx) },
    Scene { name: "add", typing: true, stage: |view, window, cx| {
        view.focus_new_task(window, cx);
        view.quick_add.input.update(cx, |input, cx| input.set_text("Buy oat milk tomorrow at 9am", cx));
    } },
    Scene { name: "lists", typing: false, stage: |view, _, cx| view.show_pane(Pane::Lists, cx) },
    Scene { name: "more-menu", typing: false, stage: |view, _, cx| {
        view.overlays.header_menu_open = true;
        cx.notify();
    } },
    Scene { name: "move-to", typing: false, stage: |view, _, cx| open_popup(view, "list", cx) },
    Scene { name: "details-typing", typing: true, stage: |view, window, cx| start(view, "subtask", window, cx) },
    Scene { name: "list-dialog", typing: true, stage: |view, window, cx| view.start_new_list(window, cx) },
    Scene { name: "summary", typing: false, stage: |view, window, cx| view.select_view(View::Summary, window, cx) },
    Scene { name: "board", typing: false, stage: |view, _, cx| view.set_layout(true, false, cx) },
];

fn task_named(view: &TodoView, title: &str) -> Option<Id> {
    view.tasks.iter().find(|task| task.title.contains(title)).map(|task| task.id)
}

fn open_popup(view: &mut TodoView, popup: &str, cx: &mut Context<TodoView>) {
    if let Some(id) = task_named(view, "quarterly review") {
        view.open_task(id, cx);
        view.detail.update(cx, |detail, cx| detail.dev_open_popup(popup, cx));
    }
}

fn start(view: &mut TodoView, what: &str, window: &mut Window, cx: &mut Context<TodoView>) {
    if let Some(id) = task_named(view, "quarterly review") {
        view.start_detail(id, what, window, cx);
    }
}

struct Shot {
    size: Size<Pixels>,
    device: &'static str,
    input: ui::InputMode,
    /// Covered by the status bar and the home indicator.
    bars: (f32, f32),
    keyboard: f32,
}

const SHOTS: &[Shot] = &[
    Shot { size: size(px(1280.), px(800.)), device: "desktop", input: ui::InputMode::Mouse, bars: (0., 0.), keyboard: 0. },
    Shot { size: size(px(390.), px(844.)), device: "phone", input: ui::InputMode::Touch, bars: (47., 34.), keyboard: 336. },
    Shot { size: size(px(820.), px(1180.)), device: "tablet", input: ui::InputMode::Touch, bars: (24., 20.), keyboard: 400. },
];

fn capture(shot: &Shot, scene: &Scene, dark: bool, locale: i18n::Locale, target: &Path) -> anyhow::Result<()> {
    let platform = gpui_platform::current_platform(true);
    let mut cx = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    let database = std::env::var("FERN_SCREENSHOT_DB")?;
    let copy = tempfile::NamedTempFile::new()?;
    std::fs::copy(database, copy.path())?;
    let store = Rc::new(Store::open(copy.path())?);
    cx.update(|cx| -> anyhow::Result<()> {
        assets::Assets.load_fonts(cx)?;
        theme::init(cx);
        theme::set(if dark { theme::Theme::dark() } else { theme::Theme::light() }, cx);
        cx.set_global(CurrentLocale(locale));
        cx.set_reduce_motion(true);
        shot.input.set(cx);
        crate::keymap::load_default(&assets::Assets, cx)?;
        Ok(())
    })?;
    let bottom = if scene.typing { shot.keyboard.max(shot.bars.1) } else { shot.bars.1 };
    ui::adaptive::simulated::cover(Some(gpui::Edges {
        top: px(shot.bars.0),
        bottom: px(bottom),
        ..Default::default()
    }));
    let mut view = None;
    let window: AnyWindowHandle = cx
        .open_window(shot.size, |window, cx| {
            window.set_rem_size(px(16.));
            let todo = cx.new(|cx| TodoView::new(store, window, cx));
            todo.update(cx, |todo, cx| todo.select_view(View::Today, window, cx));
            view = Some(todo.clone());
            todo
        })?
        .into();
    let view = view.ok_or_else(|| anyhow::anyhow!("the window has no view"))?;
    settle(&mut cx, window)?;
    cx.update_window(window, |_, window, cx| view.update(cx, |view, cx| (scene.stage)(view, window, cx)))?;
    settle(&mut cx, window)?;
    cx.capture_screenshot(window)?.save(target)?;
    Ok(())
}

fn settle(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> anyhow::Result<()> {
    for _ in 0..4 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(250));
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })?;
    }
    Ok(())
}

#[test]
#[ignore = "needs Vulkan and a seeded database; run script/task-screenshots"]
fn task_screenshots() {
    let target = PathBuf::from(std::env::var("FERN_SCREENSHOT_DIR").expect("FERN_SCREENSHOT_DIR"));
    let filter = std::env::var("FERN_SCREENSHOT_FILTER").unwrap_or_default();
    let mut jobs = Vec::new();
    for shot in SHOTS {
        for scene in SCENES {
            for (appearance, dark) in [("light", false), ("dark", true)] {
                for (language, locale) in [("en", i18n::Locale::En), ("de", i18n::Locale::De)] {
                    let name = format!("{}-{}-{appearance}-{language}", shot.device, scene.name);
                    if name.contains(&filter) {
                        jobs.push((shot, scene, dark, locale, target.join(format!("{name}.png"))));
                    }
                }
            }
        }
    }
    let jobs = std::sync::Mutex::new(jobs);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                loop {
                    let Some((shot, scene, dark, locale, path)) = jobs.lock().unwrap().pop() else { break };
                    capture(shot, scene, dark, locale, &path)
                        .unwrap_or_else(|error| panic!("{}: {error:#}", path.display()));
                }
            });
        }
    });
}
