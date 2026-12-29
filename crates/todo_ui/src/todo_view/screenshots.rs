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
}

const SCENES: &[Scene] = &[
    Scene { name: "today", stage: |_, _, _| {} },
    Scene { name: "list", stage: |view, window, cx| {
        let work = view.lists.iter().find(|list| list.name == "Work").map(|list| list.id);
        view.select_view(work.map_or(View::Inbox, View::List), window, cx);
    } },
    Scene { name: "details", stage: |view, _, cx| {
        if let Some(id) = task_named(view, "quarterly review") {
            view.select(id, cx);
        }
    } },
    Scene { name: "task-menu", stage: |view, window, cx| {
        if let Some(id) = task_named(view, "quarterly review") {
            view.open_context_menu(id, gpui::point(px(420.), px(200.)), true, window, cx);
        }
    } },
    Scene { name: "due", stage: |view, window, cx| start(view, "due", window, cx) },
    Scene { name: "priority", stage: |view, window, cx| start(view, "priority", window, cx) },
    Scene { name: "sort-menu", stage: |view, window, cx| view.open_sort_menu(window, cx) },
    Scene { name: "add", stage: |view, window, cx| {
        view.focus_new_task(window, cx);
        view.quick_add.input.update(cx, |input, cx| input.set_text("Buy oat milk tomorrow at 9am", cx));
    } },
    Scene { name: "board", stage: |view, _, cx| view.set_layout(true, false, cx) },
];

fn task_named(view: &TodoView, title: &str) -> Option<Id> {
    view.tasks.iter().find(|task| task.title.contains(title)).map(|task| task.id)
}

fn start(view: &mut TodoView, what: &str, window: &mut Window, cx: &mut Context<TodoView>) {
    if let Some(id) = task_named(view, "quarterly review") {
        view.start_detail(id, what, window, cx);
    }
}

struct Shot {
    size: Size<Pixels>,
    device: &'static str,
}

const SHOTS: &[Shot] = &[Shot { size: size(px(1280.), px(800.)), device: "desktop" }];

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
        crate::keymap::load_default(&assets::Assets, cx)?;
        Ok(())
    })?;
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
