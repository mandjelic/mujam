// SPDX-License-Identifier: AGPL-3.0-only

//! What surrounds the page: the window, its frame and its colours. It has the colours of the page from the
//! first moment on, so that nothing flashes while the page is still on its way.

use std::cell::Cell;

use tauri::{AppHandle, Manager, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::settings::Theme;

/// The page has its colours from this file, and the window reads them there too.
const COLOURS: &str = include_str!("../../ui/theme.css");

thread_local! {
    /// What the reader has chosen. Only the thread of the window uses it.
    static CHOSEN: Cell<Theme> = const { Cell::new(Theme::System) };
}

/// Opens the window that `tauri.conf.json` describes. It is hidden until it has its colours.
pub fn open(app: &AppHandle, theme: Theme) -> tauri::Result<()> {
    CHOSEN.set(theme);
    // The web view looks at the theme when it is made.
    app.set_theme(theme.fixed());
    let config = &app.config().app.windows[0];
    let window = WebviewWindowBuilder::from_config(app, config)?.build()?;
    #[cfg(target_os = "linux")]
    {
        crate::web_process::reload_after_crash(&window)?;
        frame::set_up(&window)?;
    }
    dress(&window)?;
    let dressed = window.clone();
    window.on_window_event(move |event| {
        // The system has changed between light and dark.
        if let WindowEvent::ThemeChanged(_) = event {
            let _ = dress(&dressed);
        }
    });
    window.show()
}

/// Changes the colours of the window and of the page in it.
pub fn set_theme(app: &AppHandle, theme: Theme) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    app.set_theme(theme.fixed());
    app.run_on_main_thread(move || {
        CHOSEN.set(theme);
        let _ = dress(&window);
    })
}

/// Gives the window the colours that the page has. This runs on the thread of the window.
fn dress(window: &WebviewWindow) -> tauri::Result<()> {
    let chosen = CHOSEN.get();
    let theme = match chosen.fixed() {
        Some(theme) => theme,
        None => window.theme()?,
    };
    #[cfg(target_os = "linux")]
    let theme = frame::dress(chosen, theme);
    window.set_background_color(colour("surface", theme).and_then(|colour| colour.parse().ok()))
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

    use super::{colour, Cell, Theme};

    /// The mark of our window, so that the dialogs of GTK keep their looks.
    const CLASS: &str = "mujam";

    thread_local! {
        /// The looks of the frame. GTK has one thread, and everything of it stays there.
        static LOOKS: gtk::CssProvider = gtk::CssProvider::new();
        /// Whether the theme of GTK was set here, and is not the one of the desktop.
        static IS_SET_HERE: Cell<bool> = const { Cell::new(false) };
    }

    pub fn set_up(window: &WebviewWindow) -> tauri::Result<()> {
        let frame = window.gtk_window()?;
        frame.style_context().add_class(CLASS);
        if let Some(screen) = gtk::prelude::GtkWindowExt::screen(&frame) {
            LOOKS.with(|looks| {
                let priority = gtk::STYLE_PROVIDER_PRIORITY_APPLICATION;
                gtk::StyleContext::add_provider_for_screen(&screen, looks, priority);
            });
        }
        if let Some(settings) = gtk::Settings::default() {
            let window = window.clone();
            settings.connect_gtk_theme_name_notify(move |_| {
                let _ = super::dress(&window);
            });
        }
        Ok(())
    }

    /// Gives the frame the colours of the toolbar under it, and returns whether the page is light or dark.
    pub fn dress(chosen: Theme, theme: tauri::Theme) -> tauri::Theme {
        let theme = match gtk::Settings::default() {
            Some(settings) => as_the_page(&settings, chosen, theme),
            None => theme,
        };
        if let Some(looks) = looks(theme) {
            LOOKS.with(|provider| {
                // GTK writes about a mistake in it itself.
                let _ = provider.load_from_data(looks.as_bytes());
            });
        }
        theme
    }

    /// WebKitGTK draws the page dark when the theme of GTK has a dark name, whatever else is wished for. So
    /// does this. Only when the reader has chosen light colours, the light sister of that theme takes its place.
    fn as_the_page(settings: &gtk::Settings, chosen: Theme, theme: tauri::Theme) -> tauri::Theme {
        // This variable goes before the setting, so nothing can be done about it here.
        if std::env::var("GTK_THEME").is_ok_and(|name| light_sister(&name).is_some()) {
            return tauri::Theme::Dark;
        }
        // Each change of the name leads here again. So it is only changed when it has to be, or this never ends.
        if chosen != Theme::Light && IS_SET_HERE.take() {
            settings.reset_property("gtk-theme-name");
        }
        let name = settings.gtk_theme_name();
        let light = name.as_deref().and_then(light_sister);
        if let (Some(light), Theme::Light) = (light, chosen) {
            IS_SET_HERE.set(true);
            settings.set_gtk_theme_name(Some(light));
        }
        match chosen {
            Theme::System if light.is_some() => tauri::Theme::Dark,
            _ => theme,
        }
    }

    /// The name of a dark theme without its mark. `None` when WebKitGTK does not take it for a dark one.
    pub fn light_sister(name: &str) -> Option<&str> {
        ["-dark", "-Dark", ":dark"]
            .iter()
            .find_map(|mark| name.strip_suffix(mark))
    }

    /// Flat, as the toolbar under it is. Its buttons are as round as those of the toolbar.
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
                border: 0; border-radius: 5px; box-shadow: none; background: none; color: inherit;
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

    #[cfg(target_os = "linux")]
    #[test]
    fn a_dark_theme_of_gtk_has_a_light_sister() {
        let names = ["Adwaita-dark", "Mint-Y-Dark", "Adwaita:dark", "Adwaita"];
        assert_eq!(
            names.map(frame::light_sister),
            [Some("Adwaita"), Some("Mint-Y"), Some("Adwaita"), None]
        );
    }
}
