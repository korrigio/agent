//! Messages through the service that every desktop has for them.

use std::collections::HashMap;

use futures_util::StreamExt;
use gtk::prelude::*;
use serde::de::DeserializeOwned;
use tauri::WebviewWindow;
use zbus::zvariant::{Type, Value};
use zbus::{Connection, Message, Proxy};

use super::Text;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// The package has the app's entry in the menu and its icon under these names.
const APP: &str = "Korrigio Agent";
const ICON: &str = "korrigio-agent";

/// The message takes the place of no other one.
const REPLACES: u32 = 0;
/// The desktop decides how long it is there.
const TIME: i32 = -1;

/// Shows a message.
pub fn show(window: &WebviewWindow, text: Text, clicked: impl FnOnce() + Send + 'static) {
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        let shown = async { wait_for_click(&Connection::session().await?, text).await };
        match shown.await {
            Ok(Some(Click { permission })) => {
                come_to_front(&window, permission);
                clicked();
            }
            Ok(None) => {}
            Err(error) => eprintln!("the desktop shows no message: {error}"),
        }
    });
}

#[derive(Debug, PartialEq)]
struct Click {
    /// What lets the window come to the front, if the desktop gives it.
    permission: Option<String>,
}

/// Shows the message and waits until it is gone. Nothing if nobody has clicked it.
async fn wait_for_click(connection: &Connection, text: Text) -> zbus::Result<Option<Click>> {
    let service = Proxy::new(connection, SERVICE, PATH, SERVICE).await?;
    let abilities: Vec<String> = service.call("GetCapabilities", &()).await?;
    let body = match abilities.iter().any(|ability| ability == "body-markup") {
        true => without_markup(&text.body),
        false => text.body,
    };
    // Before the message is there, so that no click gets lost.
    let mut signals = service.receive_all_signals().await?;
    let hints = HashMap::from([("desktop-entry", Value::from(APP))]);
    // The action "default" is a click on the message itself.
    let actions = ["default", "Öffnen"];
    let message = (
        APP,
        REPLACES,
        ICON,
        text.title,
        body,
        &actions[..],
        hints,
        TIME,
    );
    let id: u32 = service.call("Notify", &message).await?;
    let mut permission = None;
    while let Some(signal) = signals.next().await {
        let header = signal.header();
        match header.member().map(|name| name.as_str()) {
            Some("ActivationToken") => permission = about::<String>(&signal, id).or(permission),
            Some("ActionInvoked") if about::<String>(&signal, id).is_some() => {
                return Ok(Some(Click { permission }));
            }
            Some("NotificationClosed") if about::<u32>(&signal, id).is_some() => return Ok(None),
            _ => {}
        }
    }
    Ok(None)
}

/// What a signal says about this message. The service tells everybody about the messages of all programs.
fn about<T: DeserializeOwned + Type>(signal: &Message, id: u32) -> Option<T> {
    let body = signal.body();
    let (of, says): (u32, T) = body.deserialize().ok()?;
    (of == id).then_some(says)
}

/// The desktop would take the name of a chat for its own signs.
fn without_markup(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;")
}

/// With Wayland a window only comes to the front with the permission that belongs to a click.
fn come_to_front(window: &WebviewWindow, permission: Option<String>) {
    let shown = window.clone();
    let done = window.run_on_main_thread(move || match shown.gtk_window() {
        Ok(window) => {
            if let Some(permission) = permission {
                window.set_startup_id(&permission);
            }
            window.present();
        }
        Err(error) => eprintln!("the window is gone: {error}"),
    });
    if let Err(error) = done {
        eprintln!("the window does not come to the front: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use zbus::connection::Builder;
    use zbus::object_server::SignalEmitter;
    use zbus::zvariant::OwnedValue;
    use zbus::{Guid, fdo, interface};

    use super::*;

    const ID: u32 = 7;

    /// The service of a desktop, which shows nothing.
    struct Desktop {
        abilities: Vec<String>,
        /// Title and text of the messages.
        messages: Arc<Mutex<Vec<[String; 2]>>>,
        refuses: bool,
    }

    #[interface(name = "org.freedesktop.Notifications")]
    impl Desktop {
        fn get_capabilities(&self) -> Vec<String> {
            self.abilities.clone()
        }

        #[expect(clippy::too_many_arguments, reason = "the interface wants them")]
        fn notify(
            &self,
            _app: String,
            _replaces: u32,
            _icon: String,
            title: String,
            body: String,
            _actions: Vec<String>,
            _hints: HashMap<String, OwnedValue>,
            _time: i32,
        ) -> fdo::Result<u32> {
            if self.refuses {
                return Err(fdo::Error::AccessDenied("not now".into()));
            }
            self.messages.lock().unwrap().push([title, body]);
            Ok(ID)
        }

        #[zbus(signal)]
        async fn activation_token(to: &SignalEmitter<'_>, id: u32, token: &str)
        -> zbus::Result<()>;
        #[zbus(signal)]
        async fn action_invoked(to: &SignalEmitter<'_>, id: u32, action: &str) -> zbus::Result<()>;
        #[zbus(signal)]
        async fn notification_closed(to: &SignalEmitter<'_>, id: u32, why: u32)
        -> zbus::Result<()>;
    }

    /// Shows a message on this desktop. Then `happens` sends its signals.
    async fn shown(
        [abilities, body]: [&str; 2],
        refuses: bool,
        happens: impl AsyncFnOnce(SignalEmitter<'_>),
    ) -> (zbus::Result<Option<Click>>, Vec<[String; 2]>) {
        let messages = Arc::default();
        let desktop = Desktop {
            abilities: abilities.split(' ').map(Into::into).collect(),
            messages: Arc::clone(&messages),
            refuses,
        };
        let (here, there) = std::os::unix::net::UnixStream::pair().unwrap();
        let service = Builder::async_io_unix_stream(there)
            .p2p()
            .server(Guid::generate());
        let service = service.unwrap().serve_at(PATH, desktop).unwrap().build();
        let app = Builder::async_io_unix_stream(here).p2p().build();
        let (service, app) = futures_util::future::join(service, app).await;
        let (service, app) = (service.unwrap(), app.unwrap());
        let text = Text {
            title: "Globus".into(),
            body: body.into(),
            chat: None,
        };
        let click = tokio::spawn(async move { wait_for_click(&app, text).await });
        while messages.lock().unwrap().is_empty() && !click.is_finished() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        happens(SignalEmitter::new(&service, PATH).unwrap()).await;
        let click = tokio::time::timeout(std::time::Duration::from_secs(10), click);
        let click = click.await.expect("it still waits").unwrap();
        let messages = messages.lock().unwrap().clone();
        (click, messages)
    }

    #[tokio::test]
    async fn only_a_click_on_this_message_counts() {
        let click = async |to: SignalEmitter<'_>| {
            // Messages of other programs.
            Desktop::activation_token(&to, 6, "other").await.unwrap();
            Desktop::action_invoked(&to, 6, "default").await.unwrap();
            Desktop::notification_closed(&to, 6, 2).await.unwrap();
            // Nobody knows what this means.
            to.emit(SERVICE, "ActionInvoked", &ID).await.unwrap();
            Desktop::activation_token(&to, ID, "mine").await.unwrap();
            Desktop::activation_token(&to, 8, "other").await.unwrap();
            Desktop::action_invoked(&to, ID, "default").await.unwrap();
        };
        let (click, messages) = shown(["body actions", "Fertig"], false, click).await;
        let permission = Some("mine".into());
        assert_eq!(click.unwrap(), Some(Click { permission }));
        assert_eq!(messages, [["Globus", "Fertig"]]);
    }

    #[tokio::test]
    async fn a_message_that_goes_away_opens_nothing() {
        let close = async |to: SignalEmitter<'_>| {
            Desktop::notification_closed(&to, ID, 1).await.unwrap();
        };
        assert_eq!(shown(["", ""], false, close).await.0.unwrap(), None);
    }

    #[tokio::test]
    async fn a_refusal_is_no_click() {
        assert!(shown(["", ""], true, async |_| {}).await.0.is_err());
    }

    #[tokio::test]
    async fn a_name_has_no_signs_for_the_desktop() {
        let close = async |to: SignalEmitter<'_>| {
            Desktop::notification_closed(&to, ID, 1).await.unwrap();
        };
        let name = "<b>Brüche</b> & 3 > 2";
        let marked = "&lt;b&gt;Brüche&lt;/b&gt; &amp; 3 &gt; 2";
        for (abilities, body) in [("body", name), ("body body-markup", marked)] {
            let (_, messages) = shown([abilities, name], false, close).await;
            assert_eq!(messages[0][1], body);
        }
    }
}
