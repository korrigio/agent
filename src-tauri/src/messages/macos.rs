//! Messages of macOS.

use std::sync::OnceLock;

use mac_notification_sys::{Notification, NotificationResponse, set_application};
use tauri::{Manager, WebviewWindow};

use super::{Text, come_to_front};

/// Whether macOS knows the app by its identifier. Without that, the message would come in the name of another program.
static IS_KNOWN: OnceLock<bool> = OnceLock::new();

/// Shows a message without a sound.
pub fn show(window: &WebviewWindow, text: Text, clicked: impl FnOnce() + Send + 'static) {
    let window = window.clone();
    // It waits there until the message is gone, which can take long.
    std::thread::spawn(move || {
        let is_known = IS_KNOWN.get_or_init(|| {
            let known = set_application(&window.config().identifier);
            let known = known.inspect_err(|error| eprintln!("macOS shows no messages: {error}"));
            known.is_ok()
        });
        if !is_known {
            return;
        }
        let mut message = Notification::new();
        message.title(&text.title).message(&text.body);
        match message.wait_for_click(true).send() {
            Ok(NotificationResponse::Click | NotificationResponse::ActionButton(_)) => {
                come_to_front(&window);
                clicked();
            }
            Ok(_) => {}
            Err(error) => eprintln!("macOS shows no message: {error}"),
        }
    });
}
