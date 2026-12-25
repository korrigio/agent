//! Messages of Windows. It shows them only for an app that is installed, because it knows the app by its entry in the start
//! menu, to which the installer gives the app's identifier.

use tauri::{Manager, WebviewWindow};
use tauri_winrt_notification::Toast;

use super::{Text, come_to_front};

/// Shows a message without a sound.
pub fn show(window: &WebviewWindow, text: Text, clicked: impl Fn() + Send + 'static) {
    let toast = Toast::new(&window.config().identifier);
    let toast = toast.title(&text.title).text1(&text.body).sound(None);
    let window = window.clone();
    let toast = toast.on_activated(move |_| {
        come_to_front(&window);
        clicked();
        Ok(())
    });
    if let Err(error) = toast.show() {
        eprintln!("Windows shows no message: {error}");
    }
}
