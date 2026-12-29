//! What the desktop adds to the shared shell.

use std::sync::Arc;

use gpui::{App, AppContext as _, Focusable as _, RenderImage, WeakEntity, Window, WindowHandle};
use plugin_ui::{PluginView, PluginViewEvent};
use ui::IconName;

use super::AppView;
use crate::app_shell::{PluginPage, ShellPlatform, WindowCommand};
use crate::i18n;

pub(super) struct DesktopPlatform {
    view: WeakEntity<AppView>,
    window: Option<WindowHandle<AppView>>,
}

impl DesktopPlatform {
    pub(super) fn new(view: WeakEntity<AppView>, window: Option<WindowHandle<AppView>>) -> Self {
        Self { view, window }
    }
}

impl ShellPlatform for DesktopPlatform {
    fn dismiss_overlay(&self, window: &mut Window, cx: &mut App) -> bool {
        let canceled_exit = self.view.update(cx, |view, cx| view.cancel_draft_exit(window, cx)).unwrap_or(false);
        canceled_exit || super::dismiss_plugin_modal(cx)
    }

    fn minimize(&self, window: &mut Window, cx: &mut App) {
        #[cfg(test)]
        {
            let _ = window;
            self.view.update(cx, |view, _| view.minimized_count += 1).ok();
        }
        #[cfg(not(test))]
        {
            let _ = cx;
            if !crate::tray::hide_to_tray_if_enabled() {
                window.minimize_window();
            }
        }
    }

    fn window_commands(&self, window: &Window, cx: &mut App) -> Vec<WindowCommand> {
        let strings = i18n::t(cx);
        let fullscreen = window.is_fullscreen();
        let mut commands = vec![WindowCommand {
            id: "account-fullscreen",
            icon: if fullscreen { IconName::WindowRestore } else { IconName::WindowMaximize },
            label: strings.fullscreen,
            checked: fullscreen,
            run: Box::new(|window, cx| window.dispatch_action(Box::new(crate::actions::ToggleFullscreen), cx)),
        }];
        if !desktop_common::is_wayland_session()
            && let Ok(store) = self.view.read_with(cx, |view, _| view.store.clone())
        {
            let topmost = crate::tray::TrayPrefs::current(&store, cx).always_on_top;
            commands.push(WindowCommand {
                id: "account-always-on-top",
                icon: if topmost { IconName::PinOff } else { IconName::Pin },
                label: strings.tray_always_on_top,
                checked: topmost,
                run: Box::new(move |_, cx| {
                    if let Err(err) = crate::tray::set_always_on_top(&store, !topmost, cx) {
                        desktop_common::logging::log_error("tray", format!("failed to toggle always_on_top: {err:#}"));
                    }
                }),
            });
        }
        commands
    }

    fn plugin_page(&self, plugin_id: &str, view_id: &str, window: &mut Window, cx: &mut App) -> Option<PluginPage> {
        let page = cx.new(|cx| PluginView::new(plugin_id.to_owned(), view_id.to_owned(), cx));
        let main_window = self.window;
        window
            .subscribe(&page, cx, move |_, PluginViewEvent::OpenLogs { plugin_id }, _, cx| {
                let plugin_id = plugin_id.clone();
                cx.defer(move |cx| {
                    if let Some(main_window) = main_window {
                        main_window.update(cx, |view, window, cx| view.open_requested_plugin_logs(plugin_id, window, cx)).ok();
                    }
                });
            })
            .detach();
        let mounted = page.clone();
        Some(PluginPage {
            focus: page.focus_handle(cx),
            view: page.into(),
            unmount: Box::new(move |cx| mounted.update(cx, |page, cx| page.unmount(cx))),
        })
    }

    fn plugin_icon(&self, svg: &str, size: u32, ink: (u8, u8, u8), cx: &App) -> Option<Arc<RenderImage>> {
        plugin_ui::rasterize_svg(svg, size, size, ink, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usvg_safe_options_disables_external_and_data_image_resolvers() {
        let opts = plugin_ui::safe_usvg_options();
        assert!((opts.image_href_resolver.resolve_string)("C:\\Windows\\win.ini", &opts).is_none());
        assert!((opts.image_href_resolver.resolve_string)("\\\\attacker\\share\\a.png", &opts).is_none());
        assert!((opts.image_href_resolver.resolve_data)("image/svg+xml", Arc::new(Vec::new()), &opts).is_none());
    }

    #[gpui::test]
    fn a_plugin_icon_is_drawn_from_valid_svg_only(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            theme::init(cx);
            let platform = DesktopPlatform::new(WeakEntity::new_invalid(), None);
            assert!(platform.plugin_icon("not-valid-svg", 40, (0, 0, 0), cx).is_none());
            let valid = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" fill="currentColor"/></svg>"#;
            assert!(platform.plugin_icon(valid, 40, (0, 0, 0), cx).is_some());
        });
    }
}
