// SPDX-License-Identifier: AGPL-3.0-only

//! What surrounds the page: the window, its frame and its colours. It has the colours of the page from the
//! first moment on, so that nothing flashes while the page is still on its way.

use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::settings::Theme;

/// The page has its colours from this file, and the window reads them there too.
const COLOURS: &str = include_str!("../../ui/theme.css");

/// Opens the window that `tauri.conf.json` describes. It is hidden until it has its colours.
pub fn open(app: &AppHandle, theme: Theme) -> tauri::Result<()> {
    // The web view looks at the theme when it is made.
    app.set_theme(theme.fixed());
    let config = &app.config().app.windows[0];
    let window = WebviewWindowBuilder::from_config(app, config)?.build()?;
    #[cfg(target_os = "linux")]
    {
        crate::web_process::reload_after_crash(&window)?;
        frame::set_up(&window)?;
    }
    dress(&window, resolved(&window, theme)?)?;
    let dressed = window.clone();
    window.on_window_event(move |event| {
        // The system has changed between light and dark.
        if let WindowEvent::ThemeChanged(theme) = event {
            let _ = dress(&dressed, *theme);
        }
    });
    window.show()
}

/// Changes the colours of the window and of the page in it.
pub fn set_theme(app: &AppHandle, theme: Theme) -> tauri::Result<()> {
    app.set_theme(theme.fixed());
    match app.get_webview_window("main") {
        Some(window) => dress(&window, resolved(&window, theme)?),
        None => Ok(()),
    }
}

/// Light or dark, also when the reader lets the system choose.
fn resolved(window: &WebviewWindow, theme: Theme) -> tauri::Result<tauri::Theme> {
    theme.fixed().map_or_else(|| window.theme(), Ok)
}

fn dress(window: &WebviewWindow, theme: tauri::Theme) -> tauri::Result<()> {
    window.set_background_color(colour("surface", theme).and_then(|colour| colour.parse().ok()))?;
    #[cfg(target_os = "linux")]
    frame::dress(window, theme)?;
    Ok(())
}

/// A colour of `theme.css`, where it stands as `--name: light-dark(#ffffff, #1e1e1e);`.
fn colour(name: &str, theme: tauri::Theme) -> Option<&'static str> {
    let (_, rest) = COLOURS.split_once(&format!("--{name}: light-dark("))?;
    let (light, dark) = rest.split_once(')')?.0.split_once(',')?;
    let is_dark = theme == tauri::Theme::Dark;
    Some(if is_dark { dark } else { light }.trim())
}

/// The frame that GTK draws. Some desktops, such as sway, draw their own and show nothing of it.
#[cfg(target_os = "linux")]
mod frame {
    use gtk::prelude::*;
    use tauri::WebviewWindow;

    use super::colour;

    /// The mark of our window, so that the dialogs of GTK keep their looks.
    const CLASS: &str = "mujam";

    thread_local! {
        /// The looks of the frame. GTK has one thread, and everything of it stays there.
        static LOOKS: gtk::CssProvider = gtk::CssProvider::new();
    }

    pub fn set_up(window: &WebviewWindow) -> tauri::Result<()> {
        let window = window.gtk_window()?;
        window.style_context().add_class(CLASS);
        if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&window) {
            LOOKS.with(|looks| {
                let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
                gtk::StyleContext::add_provider_for_screen(&screen, looks, priority);
            });
        }
        Ok(())
    }

    /// Gives the frame the colours of the toolbar under it.
    pub fn dress(window: &WebviewWindow, theme: tauri::Theme) -> tauri::Result<()> {
        window.run_on_main_thread(move || {
            if let Some(settings) = gtk::Settings::default() {
                follow(&settings, theme);
            }
            if let Some(looks) = looks(theme) {
                LOOKS.with(|provider| {
                    // GTK writes about a mistake in it itself.
                    let _ = provider.load_from_data(looks.as_bytes());
                });
            }
        })
    }

    /// A desktop can have a theme that is always dark, such as Adwaita-dark. GTK then ignores the wish for
    /// light colours, and the page with it. So its light sister takes its place while the window is light.
    fn follow(settings: &gtk::Settings, theme: tauri::Theme) {
        // The theme of the desktop, in place of one that was set here before.
        settings.reset_property("gtk-theme-name");
        let name = settings.gtk_theme_name();
        let light = name.as_deref().and_then(|name| name.strip_suffix("-dark"));
        if let (Some(light), tauri::Theme::Light) = (light, theme) {
            settings.set_gtk_theme_name(Some(light));
        }
    }

    /// Flat and with straight edges, as the page is.
    pub fn looks(theme: tauri::Theme) -> Option<String> {
        let [chrome, ink, muted, hover] =
            ["chrome", "ink", "ink-muted", "hover"].map(|name| colour(name, theme));
        let (chrome, ink, muted, hover) = (chrome?, ink?, muted?, hover?);
        Some(format!(
            "window.{CLASS} decoration {{ border-radius: 0; }}
            window.{CLASS} headerbar {{
                min-height: 32px; padding: 0 6px; border: 0; border-radius: 0; box-shadow: none;
                background: {chrome}; color: {ink};
            }}
            window.{CLASS} headerbar .title {{ font-weight: normal; }}
            window.{CLASS} headerbar:backdrop {{ color: {muted}; }}
            window.{CLASS} headerbar button {{
                min-width: 28px; min-height: 28px; margin: 0; padding: 0;
                border: 0; border-radius: 0; box-shadow: none; background: none; color: inherit;
            }}
            window.{CLASS} headerbar button:hover {{ background: {hover}; }}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use tauri::utils::config::Color;

    use super::*;

    #[test]
    fn the_window_finds_its_colours_in_the_style_of_the_page() {
        use tauri::Theme::{Dark, Light};

        for theme in [Light, Dark] {
            let surface = colour("surface", theme).unwrap();
            assert!(surface.parse::<Color>().is_ok(), "{surface}");
        }
        assert_ne!(colour("surface", Light), colour("surface", Dark));
        assert_eq!(colour("no-such-colour", Light), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_frame_has_all_its_colours() {
        for theme in [tauri::Theme::Light, tauri::Theme::Dark] {
            assert!(frame::looks(theme).is_some());
        }
    }
}
