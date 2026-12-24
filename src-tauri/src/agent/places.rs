//! The places that the teacher has marked in documents. The model gets a picture of the page with a frame around each of
//! them. That is made at the beginning of the work, so sending never waits for it, and after a crash it is made then.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio_util::sync::CancellationToken;

use super::shared::PAGES;
use super::store::Chat;
use super::{Agent, Found, Pause, unless_stopped};
use crate::ai::{Message, Picture, PictureFormat};
use crate::files::Version;
use crate::pages::{Area, PagePicture, PagesError};

/// Places in one message. The window knows it too, see `MAX_PLACES` in `src/places.ts`.
const MAX_PLACES: usize = 10;

/// Why there is no picture of a page.
const NO_VERSION: &str = "the app does not have this version of the file any more";
const UNREADABLE: &str = "the file could not be read just now";

/// A part of a page that the teacher has marked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct MarkedPlace {
    pub path: String,
    /// The version that the teacher saw.
    pub version: Version,
    /// Counted from 1.
    pub page: u32,
    pub area: Area,
}

/// What has become of a file since the teacher marked something in it.
#[derive(Clone, PartialEq)]
enum Now {
    Is(Version),
    Gone,
    /// Something with this one file or its folder.
    Unreadable,
}

/// Places as they are stored: not too many, and nothing beside the page.
pub(super) fn checked(places: Vec<MarkedPlace>) -> Vec<MarkedPlace> {
    let on_page = |place: MarkedPlace| MarkedPlace {
        page: place.page.max(1),
        area: place.area.on_page(),
        ..place
    };
    places.into_iter().take(MAX_PLACES).map(on_page).collect()
}

impl Agent {
    /// Tells the model which places the teacher has marked in the messages that it has not seen yet.
    pub(super) async fn show_places(
        &self,
        chat: &mut Chat,
        stop: &CancellationToken,
    ) -> Result<(), Pause> {
        for (position, places) in self.store(|store| store.marked(chat))? {
            let (note, pictures) = self.describe_places(chat, &places, stop).await?;
            if let Message::Teacher(said) = &mut chat.messages[position] {
                (said.note, said.pictures) = (note, pictures);
            }
            self.store(|store| store.rewrite(chat, &[position]))?;
        }
        Ok(())
    }

    async fn describe_places(
        &self,
        chat: &Chat,
        places: &[MarkedPlace],
        stop: &CancellationToken,
    ) -> Result<(String, Vec<Picture>), Pause> {
        let mut files: BTreeMap<&str, Now> = BTreeMap::new();
        let mut pictures = Vec::new();
        let mut note = String::from(
            "The teacher has marked these places in documents. They mean what lies inside the frame:\n",
        );
        for (number, place) in places.iter().enumerate() {
            let now = match files.get(place.path.as_str()) {
                Some(known) => known.clone(),
                None => {
                    let now = self.now(chat, &place.path).await?;
                    files.insert(&place.path, now.clone());
                    now
                }
            };
            let Area {
                left,
                top,
                width,
                height,
            } = place.area;
            let _ = write!(
                note,
                "{}. Page {} of {}: from {} % to {} % of the width and from {} % to {} % of the height.",
                number + 1,
                place.page,
                place.path,
                left / 10,
                (left + width).div_ceil(10),
                top / 10,
                (top + height).div_ceil(10),
            );
            note += match &now {
                Now::Is(version) if *version == place.version => "",
                Now::Is(_) => " The file has been changed since then.",
                Now::Gone => {
                    " The file is not there any more. It may have got another name or folder."
                }
                Now::Unreadable => " The file could not be read just now.",
            };
            match self.marked_page(chat, place, &now, stop).await? {
                Ok(picture) => {
                    pictures.push(Picture::new(PictureFormat::Jpeg, &picture.jpeg));
                    let _ = write!(note, " Picture {} shows it.", pictures.len());
                    if picture.incomplete {
                        note += " Something on this page could not be drawn.";
                    }
                }
                Err(reason) => {
                    let _ = write!(note, " There is no picture of it: {reason}.");
                }
            }
            note.push('\n');
        }
        if !pictures.is_empty() {
            note += "The pictures show whole pages as they were when the teacher marked them. The app has drawn the red \
                     frames; they are not in the document.\n";
        }
        note += "Before you change something there, open the file and look at the page as it is now, also when it was not \
                 changed until now. If pages were added, removed or changed, find the marked content again by what it \
                 shows and not by its number. Ask the teacher if you are not sure what they mean.";
        Ok((note, pictures))
    }

    async fn now(&self, chat: &Chat, path: &str) -> Result<Now, Pause> {
        if chat.class.is_none() {
            return Ok(Now::Gone);
        }
        Ok(match self.find(chat, path).await? {
            Found::File(opened) => Now::Is(opened.version),
            Found::Gone => Now::Gone,
            Found::Unreadable => Now::Unreadable,
        })
    }

    /// The page as the teacher saw it with a frame around the place, or why there is none.
    async fn marked_page(
        &self,
        chat: &Chat,
        place: &MarkedPlace,
        now: &Now,
        stop: &CancellationToken,
    ) -> Result<Result<PagePicture, String>, Pause> {
        let MarkedPlace {
            path,
            version,
            page,
            area,
        } = place;
        let limits = self.pages.limits;
        let kept = self.pages.kept_version(version, path);
        // Before the file is read again, so that a chat that waits holds none.
        let _memory = self.memory(chat.id, PAGES, stop).await?;
        let drawing = async {
            let pdf = match kept {
                Some(kept) => kept,
                None if *now != Now::Is(version.clone()) => return Ok(Err(NO_VERSION.into())),
                None => match self.find(chat, path).await? {
                    Found::File(opened) if opened.version == *version => {
                        match self.pages.pdf(&opened.file, limits).await {
                            Ok(pdf) => pdf,
                            Err(error) => return Ok(Err(explain(chat, place, &error))),
                        }
                    }
                    Found::File(_) | Found::Gone => return Ok(Err(NO_VERSION.into())),
                    Found::Unreadable => return Ok(Err(UNREADABLE.into())),
                },
            };
            let drawn = self.pages.draw_framed(&pdf, *page as usize, *area, limits);
            let drawn = drawn.await;
            Ok(drawn.map_err(|error| explain(chat, place, &error)))
        };
        unless_stopped(stop, drawing).await?
    }
}

fn explain(chat: &Chat, place: &MarkedPlace, error: &PagesError) -> String {
    if let PagesError::App(reason) = error {
        eprintln!(
            "page {} that was marked in chat {} could not be drawn: {reason}",
            place.page, chat.id
        );
    }
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_ten_places_that_are_on_a_page() {
        let area = Area {
            left: 900,
            top: 0,
            width: 900,
            height: 100,
        };
        let place = MarkedPlace {
            path: "8b/a.docx".into(),
            version: "a".into(),
            page: 0,
            area,
        };
        let checked = checked(vec![place.clone(); 12]);
        let area = Area { width: 100, ..area };
        assert_eq!(
            checked,
            vec![
                MarkedPlace {
                    page: 1,
                    area,
                    ..place
                };
                10
            ]
        );
    }
}
