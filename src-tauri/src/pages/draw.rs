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
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf as PdfFile};
use hayro::vello_cpu::Pixmap;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use jpeg_encoder::{ColorType, Encoder};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::child::supplied;

use super::compare::{Area, Look, WHOLE};
use super::limited::{Limits, run};
use super::{PAGES_AT_ONCE, PagePicture, Pages, PagesError, Pdf};

/// The hidden argument of the app, followed by the PDF, the folder for the pictures and the task.
const ARGUMENT: &str = "--draw-pages";

/// The longer side of a picture in pixels. Small print on a full A4 page is still readable.
const LONG_SIDE: f32 = 1600.0;

/// The same for a page that is only compared. Every change that can be seen is still in it.
const COMPARED_SIDE: f32 = 800.0;

const JPEG_QUALITY: u8 = 85;

/// The frame around a place that the teacher has marked: red, with a white line on both sides, so that it stands out on
/// every page. In pixels, from the inside to the outside.
const FRAME: &[(usize, [u8; 4])] = &[
    (2, [255, 255, 255, 255]),
    (6, [226, 0, 26, 255]),
    (2, [255, 255, 255, 255]),
];

/// How the second process ends when it could not read or write its files. A crash ends with another code.
const APP_FAULT: i32 = 1;

/// Beside the pictures: width and height of all pages. A document can have more of them than fit into what is printed.
const SIZES: &str = "sizes.json";

/// Beside the pictures: what the pages look like, if they are only compared.
const LOOKS: &str = "looks.json";

/// Width and height of a page in points.
pub type PageSize = (u32, u32);

#[derive(Debug)]
pub struct Drawn {
    /// Of all pages of the document, not only the ones in `pictures`.
    pub sizes: Vec<PageSize>,
    pub pictures: Vec<PagePicture>,
    /// Instead of the pictures, if the pages are only compared.
    pub(super) looks: Vec<Look>,
}

/// What the second process does with the PDF.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Task {
    /// The pages, counted from 1. None if `last` comes before `first`.
    first: usize,
    last: usize,
    how: How,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum How {
    Pictures,
    /// Pictures with a frame around this area.
    Framed(Area),
    /// No pictures, only what is needed to compare the pages.
    Looks,
}

/// What the second process prints.
#[derive(Serialize, Deserialize)]
enum Answer {
    Drawn {
        /// For each picture, whether something could not be drawn.
        incomplete: Vec<bool>,
    },
    Locked,
    Damaged,
}

impl Pages {
    /// The sizes of all pages.
    pub async fn sizes(&self, pdf: &Pdf, limits: Limits) -> Result<Vec<PageSize>, PagesError> {
        let none = Task {
            first: 1,
            last: 0,
            how: How::Pictures,
        };
        Ok(self.do_task(pdf, none, limits).await?.sizes)
    }

    /// The sizes of all pages, and pictures of the wanted ones as `look` returns them. `limits` are those of the program that
    /// draws them.
    pub async fn draw(
        &self,
        pdf: &Pdf,
        wanted: RangeInclusive<usize>,
        limits: Limits,
    ) -> Result<Drawn, PagesError> {
        let task = pages(wanted, How::Pictures);
        self.do_task(pdf, task, limits).await
    }

    /// The picture of one page with a frame around this area.
    pub async fn draw_framed(
        &self,
        pdf: &Pdf,
        page: usize,
        area: Area,
        limits: Limits,
    ) -> Result<PagePicture, PagesError> {
        let task = pages(page..=page, How::Framed(area.on_page()));
        let mut drawn = self.do_task(pdf, task, limits).await?;
        // There is one for each page that the document has.
        (drawn.pictures.pop()).ok_or_else(|| PagesError::App("a picture is missing".into()))
    }

    /// What the wanted pages look like, at most `PAGES_AT_ONCE`, and how many there are in the document.
    pub(crate) async fn looks(
        &self,
        pdf: &Pdf,
        first: usize,
        limits: Limits,
    ) -> Result<(Vec<Look>, usize), PagesError> {
        let task = pages(first..=usize::MAX, How::Looks);
        let drawn = self.do_task(pdf, task, limits).await?;
        Ok((drawn.looks, drawn.sizes.len()))
    }

    async fn do_task(&self, pdf: &Pdf, task: Task, limits: Limits) -> Result<Drawn, PagesError> {
        let folder = tempfile::tempdir_in(self.kept.folder().await?)?;
        let folder = folder.path();
        let mut command = supplied(&self.app);
        command
            .arg(ARGUMENT)
            .arg(&pdf.file)
            .arg(folder)
            .arg(serde_json::to_string(&task).expect("it is always valid JSON"));
        let ended = run(command, limits).await?;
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
        let incomplete = match answer {
            Answer::Drawn { incomplete } => incomplete,
            Answer::Locked => return Err(PagesError::Locked),
            Answer::Damaged => return Err(PagesError::Damaged),
        };
        let Task { first, how, .. } = task;
        let sizes: Vec<PageSize> = read(folder, SIZES).await?;
        let total = sizes.len();
        if first > total {
            return Err(PagesError::NoSuchPage { total });
        }
        if let How::Looks = how {
            return Ok(Drawn {
                sizes,
                pictures: Vec::new(),
                looks: read(folder, LOOKS).await?,
            });
        }
        let mut pictures = Vec::new();
        for (page, incomplete) in (first..).zip(incomplete) {
            pictures.push(PagePicture {
                page,
                jpeg: tokio::fs::read(picture_file(folder, page)).await?,
                incomplete,
            });
        }
        Ok(Drawn {
            sizes,
            pictures,
            looks: Vec::new(),
        })
    }
}

fn pages(wanted: RangeInclusive<usize>, how: How) -> Task {
    let first = (*wanted.start()).max(1);
    Task {
        first,
        last: (*wanted.end()).min(first.saturating_add(PAGES_AT_ONCE - 1)),
        how,
    }
}

/// What the second process has put beside the pictures.
async fn read<T: DeserializeOwned>(folder: &Path, name: &str) -> Result<T, PagesError> {
    let written = tokio::fs::read(folder.join(name)).await?;
    serde_json::from_slice(&written).map_err(|error| PagesError::App(format!("{name}: {error}")))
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
        let task = serde_json::from_str(&next()?.to_string_lossy())?;
        let answer = draw_pages(std::fs::read(pdf)?, Path::new(&folder), task)?;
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
    Task { first, last, how }: Task,
) -> Result<Answer, Box<dyn std::error::Error>> {
    let pdf = match PdfFile::new(Arc::new(pdf)) {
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
    // A size that nobody can use is found when the page is drawn.
    let side = |length: f32| (length.round() as u32).max(1);
    let sizes = pages.iter().map(|page| page.render_dimensions());
    let sizes: Vec<PageSize> = sizes
        .map(|(width, height)| (side(width), side(height)))
        .collect();
    std::fs::write(folder.join(SIZES), serde_json::to_vec(&sizes)?)?;
    let cache = RenderCache::new();
    let mut incomplete = Vec::new();
    let mut looks = Vec::new();
    for number in first..=last.min(pages.len()) {
        let side = match how {
            How::Looks => COMPARED_SIDE,
            How::Pictures | How::Framed(_) => LONG_SIDE,
        };
        let (mut picture, is_incomplete) = draw_page(&pages[number - 1], &cache, side);
        if picture.width() == 0 || picture.height() == 0 {
            return Ok(Answer::Damaged);
        }
        let width = usize::from(picture.width());
        match how {
            How::Looks => {
                let pixels = picture.data_as_u8_slice();
                looks.push(Look::new(sizes[number - 1], pixels, width, is_incomplete));
                continue;
            }
            How::Framed(area) => draw_frame(picture.data_as_u8_slice_mut(), width, area),
            How::Pictures => {}
        }
        let Some(jpeg) = encode(&picture) else {
            return Ok(Answer::Damaged);
        };
        std::fs::write(picture_file(folder, number), jpeg)?;
        incomplete.push(is_incomplete);
    }
    if let How::Looks = how {
        std::fs::write(folder.join(LOOKS), serde_json::to_vec(&looks)?)?;
    }
    Ok(Answer::Drawn { incomplete })
}

/// The page with this longer side, and whether something is missing on it.
fn draw_page<'a>(page: &'a Page<'a>, cache: &RenderCache<'a>, side: f32) -> (Pixmap, bool) {
    let warned = Arc::new(AtomicBool::new(false));
    let settings = InterpreterSettings {
        warning_sink: Arc::new({
            let warned = warned.clone();
            move |_| warned.store(true, Ordering::Relaxed)
        }),
        ..InterpreterSettings::default()
    };
    let (width, height) = page.render_dimensions();
    let scale = side / width.max(height);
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
    // hayro leaves out contents that it cannot read, and the page would look empty.
    let unreadable = page.raw().contains_key(b"Contents") && page.page_stream().is_none();
    (picture, unreadable || warned.load(Ordering::Relaxed))
}

/// Nothing if the page has no usable size.
fn encode(picture: &Pixmap) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    let encoder = Encoder::new(&mut jpeg, JPEG_QUALITY);
    let (width, height) = (picture.width(), picture.height());
    let encoded = encoder.encode(picture.data_as_u8_slice(), width, height, ColorType::Rgba);
    encoded.ok()?;
    Some(jpeg)
}

/// Draws a frame around the area, outside of it as far as there is room on the page.
fn draw_frame(pixels: &mut [u8], width: usize, area: Area) {
    let height = pixels.len() / 4 / width;
    let at = |share: u32, side: usize| share as usize * side / WHOLE as usize;
    let (left, right) = (at(area.left, width), at(area.left + area.width, width));
    let (top, bottom) = (at(area.top, height), at(area.top + area.height, height));
    let thickness: usize = FRAME.iter().map(|(line, _)| line).sum();
    // At the edge of the page the frame lies inside the area, so that all four sides can be seen.
    let inside = |at: usize, side: usize| at.min(side.saturating_sub(thickness)).max(thickness);
    let (left, right) = (inside(left, width), inside(right, width));
    let (top, bottom) = (inside(top, height), inside(bottom, height));
    let color_at = |distance: usize| {
        let mut outside = 0;
        let line = FRAME.iter().find(|(line, _)| {
            outside += line;
            distance <= outside
        });
        line.map(|(_, color)| color)
    };
    for y in top - thickness..(bottom + thickness).min(height) {
        for x in left - thickness..(right + thickness).min(width) {
            let beside = |at: usize, from: usize, to: usize| {
                from.saturating_sub(at).max((at + 1).saturating_sub(to))
            };
            let distance = beside(x, left, right).max(beside(y, top, bottom));
            if distance > 0
                && let Some(color) = color_at(distance)
            {
                pixels[(y * width + x) * 4..][..4].copy_from_slice(color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the pixel is red, for a white page of 200 x 100 with this area.
    fn framed(area: [u32; 4]) -> impl Fn(usize, usize) -> bool {
        let [left, top, width, height] = area;
        let mut pixels = vec![255; 200 * 100 * 4];
        let area = Area {
            left,
            top,
            width,
            height,
        };
        draw_frame(&mut pixels, 200, area);
        move |x, y| pixels[(y * 200 + x) * 4 + 1] == 0
    }

    #[test]
    fn draws_the_frame_around_the_area() {
        // From 40 to 100 and from 30 to 60.
        let is_red = framed([200, 300, 300, 300]);
        for (x, y) in [(35, 45), (104, 45), (70, 25), (70, 64), (35, 25), (104, 64)] {
            assert!(is_red(x, y), "{x} {y}");
        }
        // Nothing of the area is covered, and there is a white line on both sides.
        for (x, y) in [
            (40, 30),
            (99, 59),
            (70, 45),
            (39, 45),
            (30, 45),
            (100, 45),
            (109, 45),
        ] {
            assert!(!is_red(x, y), "{x} {y}");
        }
    }

    #[test]
    fn the_frame_is_complete_at_the_edge_of_the_page() {
        for area in [[0, 0, 1000, 1000], [1000, 1000, 0, 0], [0, 0, 0, 0]] {
            let is_red = framed(area);
            let reds = (0..200).flat_map(|x| (0..100).map(move |y| (x, y)));
            let reds: Vec<_> = reds.filter(|(x, y)| is_red(*x, *y)).collect();
            let has = |is_it: &dyn Fn(&(usize, usize)) -> bool| reds.iter().any(is_it);
            let (least, most) = (reds.iter().min().unwrap(), reds.iter().max().unwrap());
            assert!(most.0 - least.0 >= 12, "{area:?}: {least:?} {most:?}");
            assert!(
                has(&|(_, y)| *y < 100 - 12) && has(&|(_, y)| *y >= 12),
                "{area:?}"
            );
        }
    }
}
