//! A picture of what stands in the window, drawn by the web view itself: with the pages of documents, formulas and the places
//! to which lists are scrolled. A page that draws itself with JavaScript loses all of these in WebKit.

use std::time::Duration;

use tauri::WebviewWindow;
use tauri::webview::PlatformWebview;
use tokio::sync::oneshot;

/// A web view that does not answer, for example because its window is minimised, is not waited for any longer.
const PATIENCE: Duration = Duration::from_secs(10);

type Drawn = Result<Vec<u8>, String>;

/// A PNG of the visible part of the window.
pub async fn take(window: &WebviewWindow) -> Drawn {
    let (sender, receiver) = oneshot::channel();
    let done = Box::new(move |drawn| {
        // Nobody waits any more if it took too long.
        let _ = sender.send(drawn);
    });
    let asked = window.with_webview(move |view| draw(&view, done));
    asked.map_err(|error| error.to_string())?;
    let drawn = tokio::time::timeout(PATIENCE, receiver).await;
    let drawn = drawn.map_err(|_| "the web view does not answer")?;
    drawn.map_err(|_| "the web view has dropped the question")?
}

/// Runs in the thread of the window, and so does `done`.
#[cfg(target_os = "linux")]
fn draw(view: &PlatformWebview, done: Box<dyn FnOnce(Drawn) + Send>) {
    use gtk::gio::Cancellable;
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};

    let (region, options) = (SnapshotRegion::Visible, SnapshotOptions::NONE);
    view.inner()
        .snapshot(region, options, None::<&Cancellable>, |drawn| {
            done(drawn.map_err(|error| error.to_string()).and_then(|drawn| {
                let picture = cairo::ImageSurface::try_from(drawn);
                let picture = picture.map_err(|_| "the web view has drawn no picture")?;
                let mut png = Vec::new();
                let written = picture.write_to_png(&mut png);
                written.map_err(|error| error.to_string())?;
                Ok(png)
            }));
        });
}

/// Runs in the thread of the window, and so does `done`.
#[cfg(windows)]
fn draw(view: &PlatformWebview, done: Box<dyn FnOnce(Drawn) + Send>) {
    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG as PNG;
    use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
    use windows::Win32::UI::Shell::SHCreateMemStream;
    use windows::core::Result;

    fn read(stream: &IStream) -> Result<Vec<u8>> {
        let mut png = Vec::new();
        let mut part = vec![0u8; 64 * 1024];
        // SAFETY: the stream writes at most as many bytes as `part` has, and says how many.
        unsafe {
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            loop {
                let mut count = 0;
                let read = stream.Read(
                    part.as_mut_ptr().cast(),
                    part.len() as u32,
                    Some(&mut count),
                );
                read.ok()?;
                if count == 0 {
                    return Ok(png);
                }
                png.extend_from_slice(&part[..count as usize]);
            }
        }
    }

    // The question itself can fail, and then nobody answers it.
    let done = std::rc::Rc::new(std::cell::Cell::new(Some(done)));
    let answer = {
        let done = done.clone();
        move |drawn: Result<Vec<u8>>| {
            if let Some(done) = done.take() {
                done(drawn.map_err(|error| error.to_string()));
            }
        }
    };
    let ask = || {
        // SAFETY: called in the thread of the web view, as it wants.
        unsafe {
            let page = view.controller().CoreWebView2()?;
            let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::from_thread)?;
            let drawn = stream.clone();
            let answer = answer.clone();
            let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
                answer(result.and_then(|()| read(&drawn)));
                Ok(())
            }));
            page.CapturePreview(PNG, &stream, &handler)
        }
    };
    if let Err(error) = ask() {
        answer(Err(error));
    }
}

/// Runs in the thread of the window, and so does `done`.
#[cfg(target_os = "macos")]
fn draw(view: &PlatformWebview, done: Box<dyn FnOnce(Drawn) + Send>) {
    use block2::RcBlock;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError};
    use objc2_web_kit::WKWebView;

    fn png(picture: *mut NSImage, error: *mut NSError) -> Drawn {
        // SAFETY: the web view gives one of the two, and it stays until this call is over.
        let (picture, error) = unsafe { (picture.as_ref(), error.as_ref()) };
        let picture = picture.ok_or_else(|| match error {
            Some(error) => error.localizedDescription().to_string(),
            None => "the web view has drawn no picture".into(),
        })?;
        let pixels = picture.TIFFRepresentation();
        let pixels = pixels.and_then(|tiff| NSBitmapImageRep::imageRepWithData(&tiff));
        let png = pixels.and_then(|pixels| {
            // SAFETY: there are no properties that could have a wrong type.
            unsafe {
                pixels.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
            }
        });
        Ok(png.ok_or("the picture cannot be written")?.to_vec())
    }

    let done = std::cell::Cell::new(Some(done));
    let answer = RcBlock::new(move |picture: *mut NSImage, error: *mut NSError| {
        if let Some(done) = done.take() {
            done(png(picture, error));
        }
    });
    // SAFETY: tauri gives its web view, which lives as long as this call, in the thread of the window.
    unsafe {
        let view: &WKWebView = &*view.inner().cast();
        view.takeSnapshotWithConfiguration_completionHandler(None, &answer);
    }
}
