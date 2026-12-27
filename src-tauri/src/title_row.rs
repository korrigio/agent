//! The row at the top of the window takes the place of the system's title bar (`src/TabRow.tsx`). On Windows and Linux it has the
//! buttons of the window, on macOS those of the system stay in it.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::webview::WebviewWindowBuilder;
use tauri::{Manager, Runtime, WebviewWindow};

/// What a button in the row does with the window.
#[derive(Clone, Copy, Debug, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum WindowChange {
    Minimize,
    /// Or back to the size before.
    Maximize,
    /// Ends the app, because it has only this window.
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowShape {
    maximized: bool,
    /// Then macOS hides its buttons.
    fullscreen: bool,
}

pub fn shape_of(window: &WebviewWindow) -> tauri::Result<WindowShape> {
    Ok(WindowShape {
        maximized: window.is_maximized()?,
        fullscreen: window.is_fullscreen()?,
    })
}

pub fn change(window: &WebviewWindow, change: WindowChange) -> tauri::Result<()> {
    match change {
        WindowChange::Minimize => window.minimize(),
        WindowChange::Maximize if window.is_maximized()? => window.unmaximize(),
        WindowChange::Maximize => window.maximize(),
        WindowChange::Close => window.close(),
    }
}

/// Leaves the title bar of the system out.
#[cfg(not(target_os = "macos"))]
pub fn without_title_bar<'a, R: Runtime, M: Manager<R>>(
    window: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    window.decorations(false)
}

/// Lets the page begin at the upper edge, below the buttons of the system. `.tab-row.mac` in `src/style.css` has room for them.
#[cfg(target_os = "macos")]
pub fn without_title_bar<'a, R: Runtime, M: Manager<R>>(
    window: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    window
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        // In the middle of the row, whose height is `--row` in `src/style.css`: half of 42. The three buttons end before the 5rem
        // that `.tab-row.mac` leaves them.
        .traffic_light_position(tauri::LogicalPosition::new(14.0, 21.0))
}

/// The menu at the top of the screen, which every app has on macOS. The one that Tauri makes closes the window with Cmd+W, which
/// closes a tab here. Without the menu for editing Cmd+C and the like would do nothing.
#[cfg(target_os = "macos")]
pub fn set_menu_bar<R: Runtime>(app: &tauri::AppHandle<R>) -> tauri::Result<()> {
    use tauri::menu::{Menu, PredefinedMenuItem as Entry, Submenu};
    let line = || Entry::separator(app);
    let own = Submenu::with_items(
        app,
        "Korrigio Agent",
        true,
        &[
            &Entry::hide(app, Some("Korrigio Agent ausblenden"))?,
            &Entry::hide_others(app, Some("Andere ausblenden"))?,
            &Entry::show_all(app, Some("Alle einblenden"))?,
            &line()?,
            &Entry::quit(app, Some("Korrigio Agent beenden"))?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Bearbeiten",
        true,
        &[
            &Entry::undo(app, Some("Widerrufen"))?,
            &Entry::redo(app, Some("Wiederholen"))?,
            &line()?,
            &Entry::cut(app, Some("Ausschneiden"))?,
            &Entry::copy(app, Some("Kopieren"))?,
            &Entry::paste(app, Some("Einsetzen"))?,
            &Entry::select_all(app, Some("Alles auswählen"))?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Fenster",
        true,
        &[
            &Entry::minimize(app, Some("Im Dock ablegen"))?,
            &Entry::maximize(app, Some("Zoomen"))?,
            &Entry::fullscreen(app, Some("Vollbild"))?,
        ],
    )?;
    app.set_menu(Menu::with_items(app, &[&own, &edit, &window])?)?;
    Ok(())
}

/// Lets GTK draw the shadow and the edges by which the window gets another size. On Wayland the window already has a title bar of
/// GTK that is empty, so nothing else appears.
#[cfg(target_os = "linux")]
pub fn add_shadow(window: &WebviewWindow) {
    use gtk::prelude::*;
    match window.gtk_window() {
        Ok(window) if window.titlebar().is_some() => window.set_decorated(true),
        // On X11 there is no such title bar, and the window has no shadow.
        Ok(_) => {}
        Err(error) => eprintln!("the window gets no shadow: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    /// Without them a refusal is silent, and with more the page could do what only the app's own commands are for.
    #[test]
    fn the_page_may_move_and_enlarge_the_window_and_nothing_else() {
        let allowed: Value =
            serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        assert_eq!(allowed["windows"], json!(["main"]));
        let row = [
            "core:window:allow-start-dragging",
            "core:window:allow-internal-toggle-maximize",
        ];
        assert_eq!(allowed["permissions"], json!(row));
    }
}
