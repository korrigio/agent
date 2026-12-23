//! Draws the pages of a PDF. A PDF can make the drawing endless or fill the memory, so the app starts itself a second
//! time for it: `Pages::draw` is the app's side, `draw_pages_if_requested` the other one.

use std::ffi::{OsStr, OsString};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use jpeg_encoder::{ColorType, Encoder};
use serde::{Deserialize, Serialize};

use crate::child::supplied;

use super::limited::run;
use super::{PAGES_AT_ONCE, PagePicture, Pages, PagesError};

/// The hidden argument of the app, followed by the PDF, the folder for the pictures, the first and the last page.
const ARGUMENT: &str = "--draw-pages";

/// The longer side of a picture in pixels. Small print on a full A4 page is still readable.
const LONG_SIDE: f32 = 1600.0;

const JPEG_QUALITY: u8 = 85;

/// How the second process ends when it could not read or write its files. A crash ends with another code.
const APP_FAULT: i32 = 1;

/// What the second process prints.
#[derive(Serialize, Deserialize)]
enum Answer {
    Drawn {
        total: usize,
        /// For each picture, whether something could not be drawn.
        incomplete: Vec<bool>,
    },
    Locked,
    Damaged,
}

impl Pages {
    pub(super) async fn draw(
        &self,
        pdf: &Path,
        folder: &Path,
        wanted: RangeInclusive<usize>,
    ) -> Result<(usize, Vec<PagePicture>), PagesError> {
        let first = (*wanted.start()).max(1);
        let last = (*wanted.end()).min(first.saturating_add(PAGES_AT_ONCE - 1));
        let mut command = supplied(&self.app);
        command
            .arg(ARGUMENT)
            .arg(pdf)
            .arg(folder)
            .args([first.to_string(), last.to_string()]);
        let ended = run(command, self.limits).await?;
        match ended.status.code() {
            Some(0) => {}
            Some(APP_FAULT) => return Err(PagesError::App(ended.message)),
            // It broke off because of something in the PDF.
            _ => {
                eprintln!("a PDF could not be drawn: {ended:?}");
                return Err(PagesError::Damaged);
            }
        }
        let answer = serde_json::from_str(&ended.output)
            .map_err(|error| PagesError::App(format!("{error}: {ended:?}")))?;
        let (total, incomplete) = match answer {
            Answer::Drawn { total, .. } if first > total => {
                return Err(PagesError::NoSuchPage { total });
            }
            Answer::Drawn { total, incomplete } => (total, incomplete),
            Answer::Locked => return Err(PagesError::Locked),
            Answer::Damaged => return Err(PagesError::Damaged),
        };
        let mut pictures = Vec::new();
        for (page, incomplete) in (first..).zip(incomplete) {
            pictures.push(PagePicture {
                page,
                jpeg: tokio::fs::read(picture_file(folder, page)).await?,
                incomplete,
            });
        }
        Ok((total, pictures))
    }
}

fn picture_file(folder: &Path, page: usize) -> PathBuf {
    folder.join(format!("{page}.jpg"))
}

/// Does the work of the second process if the app was started for it.
pub(crate) fn draw_pages_if_requested(
    mut arguments: impl Iterator<Item = OsString>,
) -> Option<ExitCode> {
    if arguments.next().as_deref() != Some(OsStr::new(ARGUMENT)) {
        return None;
    }
    let mut next = || arguments.next().ok_or("an argument is missing");
    let mut answer = || -> Result<String, Box<dyn std::error::Error>> {
        let (pdf, folder) = (next()?, next()?);
        let mut page = || -> Result<usize, Box<dyn std::error::Error>> {
            Ok(next()?.to_string_lossy().parse()?)
        };
        let (first, last) = (page()?, page()?);
        let answer = draw_pages(std::fs::read(pdf)?, Path::new(&folder), first, last)?;
        Ok(serde_json::to_string(&answer)?)
    };
    Some(match answer() {
        Ok(answer) => {
            println!("{answer}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(APP_FAULT as u8)
        }
    })
}

fn draw_pages(
    pdf: Vec<u8>,
    folder: &Path,
    first: usize,
    last: usize,
) -> Result<Answer, Box<dyn std::error::Error>> {
    let pdf = match Pdf::new(Arc::new(pdf)) {
        Ok(pdf) => pdf,
        Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected)) => {
            return Ok(Answer::Locked);
        }
        Err(_) => return Ok(Answer::Damaged),
    };
    let pages = pdf.pages();
    if pages.is_empty() {
        return Ok(Answer::Damaged);
    }
    let cache = RenderCache::new();
    let mut incomplete = Vec::new();
    for number in first..=last.min(pages.len()) {
        let Some((jpeg, page_incomplete)) = draw_page(&pages[number - 1], &cache) else {
            return Ok(Answer::Damaged);
        };
        std::fs::write(picture_file(folder, number), jpeg)?;
        incomplete.push(page_incomplete);
    }
    Ok(Answer::Drawn {
        total: pages.len(),
        incomplete,
    })
}

/// The picture and whether something is missing on it. Nothing if the page has no usable size.
fn draw_page<'a>(page: &'a Page<'a>, cache: &RenderCache<'a>) -> Option<(Vec<u8>, bool)> {
    let warned = Arc::new(AtomicBool::new(false));
    let settings = InterpreterSettings {
        warning_sink: Arc::new({
            let warned = warned.clone();
            move |_| warned.store(true, Ordering::Relaxed)
        }),
        ..InterpreterSettings::default()
    };
    let (width, height) = page.render_dimensions();
    let scale = LONG_SIDE / width.max(height);
    let picture = hayro::render(
        page,
        cache,
        &settings,
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let mut jpeg = Vec::new();
    Encoder::new(&mut jpeg, JPEG_QUALITY)
        .encode(
            picture.data_as_u8_slice(),
            picture.width(),
            picture.height(),
            ColorType::Rgba,
        )
        .ok()?;
    // hayro leaves out contents that it cannot read, and the page would look empty.
    let unreadable = page.raw().contains_key(b"Contents") && page.page_stream().is_none();
    Some((jpeg, unreadable || warned.load(Ordering::Relaxed)))
}
