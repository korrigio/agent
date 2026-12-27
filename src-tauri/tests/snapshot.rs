//! Takes a picture of a real window and looks at its colours. It opens a window for a moment and needs a desktop, so it only does
//! something with `cargo test --test snapshot -- --ignored`. It has no test harness, because macOS allows windows only in the
//! first thread.

use std::time::Duration;

use image::{ImageFormat, RgbImage};
use korrigio_agent::snapshot;
use tauri::http::Response;
use tauri::{WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// On the left a list that is scrolled to its green end, on the right a blue picture as a data address, like the pages of a
/// document.
const PAGE: &str = r#"<!doctype html>
<style>
  body { margin: 0; display: grid; grid-template-columns: 1fr 1fr; height: 100vh; }
  #list { overflow: auto; height: 100vh; }
  #list > div { height: 100vh; background: rgb(220 0 0); }
  #list > div + div { background: rgb(0 200 0); }
  img { width: 100%; height: 100vh; }
</style>
<div id="list"><div></div><div></div></div>
<img src="PICTURE">
<script>
  onload = () => {
    const list = document.getElementById("list");
    list.scrollTop = list.scrollHeight;
  };
</script>"#;

fn page() -> String {
    let mut png = std::io::Cursor::new(Vec::new());
    let blue = RgbImage::from_pixel(8, 8, image::Rgb([0, 0, 220]));
    blue.write_to(&mut png, ImageFormat::Png).unwrap();
    use base64::Engine;
    let content = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
    PAGE.replace("PICTURE", &format!("data:image/png;base64,{content}"))
}

async fn check(window: &WebviewWindow) -> Result<(), String> {
    // Until the page is there and drawn. A slow computer gets more tries.
    let mut seen = String::new();
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let png = snapshot::take(window).await?;
        let picture = image::load_from_memory(&png).map_err(|error| error.to_string())?;
        let picture = picture.to_rgb8();
        let (width, height) = picture.dimensions();
        let [left, right] = [width / 4, width * 3 / 4].map(|x| picture[(x, height / 2)].0);
        // The colours of a screen can differ a little.
        let is_green = left[1] > 150 && left[0] < 120 && left[2] < 120;
        let is_blue = right[2] > 150 && right[0] < 120 && right[1] < 120;
        if is_green && is_blue && width >= 400 {
            println!("the picture is right: {width}x{height}, {left:?}, {right:?}");
            return Ok(());
        }
        seen = format!("{width}x{height}, left {left:?}, right {right:?}");
    }
    Err(format!("the picture is wrong: {seen}"))
}

fn main() {
    if !std::env::args().any(|argument| argument == "--ignored") {
        println!("nothing done, because this opens a window: use -- --ignored");
        return;
    }
    let app = tauri::Builder::default()
        .register_uri_scheme_protocol("snapshot", |_, _| {
            let answer = Response::builder().header("Content-Type", "text/html");
            answer.body(page().into_bytes()).unwrap()
        })
        .setup(|app| {
            let address = WebviewUrl::CustomProtocol("snapshot://localhost/".parse()?);
            let window = WebviewWindowBuilder::new(app, "main", address)
                .inner_size(600.0, 400.0)
                .build()?;
            tauri::async_runtime::spawn(async move {
                // Not through the app, whose way out differs between the systems.
                if let Err(reason) = check(&window).await {
                    eprintln!("{reason}");
                    // Here, because the thread of the window can be what does not answer.
                    std::process::exit(1);
                }
                // In the thread of the window: if that still draws while the libraries clean up, it sometimes crashes on Linux.
                let end = window.run_on_main_thread(|| std::process::exit(0));
                end.expect("the thread of the window is still there");
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap();
    app.run(|_, _| {});
}
