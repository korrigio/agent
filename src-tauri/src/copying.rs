//! Puts an answer on the clipboard. The window does not do this by itself, because WebKit removes comments from the HTML that a
//! page copies, and Office finds the equations in them (`src/copyFormula.ts`).

use std::sync::{Arc, Mutex, PoisonError};

use arboard::{Clipboard, Error};

use crate::files::Problem;

/// Without it some programs on Linux read the text in another encoding. The other systems say it in their own way.
const ENCODING: &str = if cfg!(target_os = "linux") {
    r#"<meta charset="utf-8">"#
} else {
    ""
};

/// The clipboard once something was copied. With X11 it is only there as long as the app keeps it.
#[derive(Clone, Default)]
pub struct Copying(Arc<Mutex<Option<Clipboard>>>);

impl Copying {
    /// Copies one content in two forms: for programs with formatted text, and for plain text fields.
    pub async fn copy(&self, html: String, text: String) -> Result<(), Problem> {
        let copying = self.clone();
        let copied = tauri::async_runtime::spawn_blocking(move || copying.put(&html, &text)).await;
        let reason = match copied {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(error)) => error.to_string(),
            Err(error) => error.to_string(),
        };
        eprintln!("an answer could not be copied: {reason}");
        Err(Problem::Failed)
    }

    fn put(&self, html: &str, text: &str) -> Result<(), Error> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // After a failure the next attempt begins with a new one.
        let mut clipboard = match kept.take() {
            Some(clipboard) => clipboard,
            None => Clipboard::new()?,
        };
        clipboard
            .set()
            .html(format!("{ENCODING}{html}"), Some(text.to_owned()))?;
        *kept = Some(clipboard);
        Ok(())
    }
}
