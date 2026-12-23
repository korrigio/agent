//! Pictures with a free licence from Wikimedia Commons. The app builds every address itself and reads the licence from
//! Commons: an address or a licence that the model names could be wrong, or could carry the teacher's files to a
//! stranger.

use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;

use crate::ai::{Picture, PictureFormat};

const API: &str = "https://commons.wikimedia.org/w/api.php";
const FILES: &str = "https://upload.wikimedia.org/";
const PATIENCE: Duration = Duration::from_secs(30);
const MAX_ANSWER: usize = 2 * 1024 * 1024;
const MAX_PICTURE: usize = 20 * 1024 * 1024;
const RESULTS: usize = 6;
/// Characters of what somebody wrote about a picture.
const MAX_DESCRIPTION: usize = 300;
/// Widths that Commons keeps ready.
const PREVIEW_WIDTH: u32 = 330;
const WIDTH: u32 = 1920;

pub struct Commons {
    client: Option<Client>,
    api: String,
    /// How the address of every picture begins.
    files: String,
}

/// Why there is no picture, as the model reads it.
pub type Refusal = String;

pub struct Found {
    /// What the model reads about it.
    pub text: String,
    pub preview: Picture,
}

pub struct Fetched {
    pub format: PictureFormat,
    pub bytes: Vec<u8>,
    /// The line that names author and licence in the document.
    pub source: String,
}

#[derive(Deserialize)]
struct Page {
    title: String,
    #[serde(default)]
    index: i64,
    #[serde(default)]
    imageinfo: Vec<Info>,
}

#[derive(Deserialize)]
struct Info {
    thumburl: Option<String>,
    descriptionurl: Option<String>,
    #[serde(default)]
    extmetadata: Value,
}

impl Info {
    fn about(&self, name: &str) -> String {
        without_tags(self.extmetadata[name]["value"].as_str().unwrap_or_default())
    }

    fn is_free(&self) -> bool {
        let licence = self.about("License").to_lowercase();
        let free = licence.starts_with("cc-by-") || licence.starts_with("cc0");
        let limited = licence.contains("-nc") || licence.contains("-nd");
        (free && !limited) || licence == "pd" || licence.starts_with("pd-")
    }

    /// The line for the document.
    fn source(&self, title: &str) -> String {
        let author = match self.about("Artist") {
            author if author.is_empty() => "unbekannt".into(),
            author => author,
        };
        let licence = match self.about("LicenseUrl") {
            url if url.is_empty() => self.about("LicenseShortName"),
            url => format!("{} ({url})", self.about("LicenseShortName")),
        };
        let page = self
            .descriptionurl
            .as_deref()
            .unwrap_or("Wikimedia Commons");
        format!(
            "Bild: „{}“ von {author}, {licence}, {page}",
            plain_title(title)
        )
    }
}

impl Default for Commons {
    fn default() -> Self {
        Self::at(API, FILES)
    }
}

impl Commons {
    /// `files` is how the address of every picture has to begin.
    pub fn at(api: &str, files: &str) -> Self {
        // Commons asks programs to say who they are.
        const NAME: &str = concat!(
            "KorrigioAgent/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/korrigio/agent)"
        );
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(NAME)
            .timeout(PATIENCE)
            .build()
            .inspect_err(|error| eprintln!("no connection to Commons is possible: {error:?}"))
            .ok();
        Self {
            client,
            api: api.into(),
            files: files.into(),
        }
    }

    pub async fn find(&self, words: &str) -> Result<Vec<Found>, Refusal> {
        let search = format!("{words} filetype:bitmap|drawing");
        let mut pages = self
            .pages(
                &[
                    ("generator", "search"),
                    ("gsrnamespace", "6"),
                    ("gsrlimit", &RESULTS.to_string()),
                    ("gsrsearch", &search),
                ],
                PREVIEW_WIDTH,
            )
            .await?;
        pages.sort_by_key(|page| page.index);
        let mut found = Vec::new();
        let mut last_refusal = None;
        for page in pages {
            let Some(info) = page.imageinfo.first().filter(|info| info.is_free()) else {
                continue;
            };
            // One picture that cannot be shown does not spoil the others.
            let (format, bytes) = match self.picture(info).await {
                Ok(picture) => picture,
                Err(refusal) => {
                    last_refusal = Some(refusal);
                    continue;
                }
            };
            let about: String = info
                .about("ImageDescription")
                .chars()
                .take(MAX_DESCRIPTION)
                .collect();
            found.push(Found {
                text: format!("{}\n{about}\n{}", page.title, info.source(&page.title)),
                preview: Picture::new(format, &bytes),
            });
        }
        match last_refusal {
            Some(refusal) if found.is_empty() => Err(refusal),
            _ => Ok(found),
        }
    }

    pub async fn fetch(&self, title: &str) -> Result<Fetched, Refusal> {
        let title = format!("File:{}", title.strip_prefix("File:").unwrap_or(title));
        if title.contains('|') {
            return Err("this is not the title of one picture".into());
        }
        let pages = self.pages(&[("titles", &title)], WIDTH).await?;
        let page = pages.into_iter().next();
        let page = page.filter(|page| !page.imageinfo.is_empty());
        let page = page.ok_or("Wikimedia Commons has no picture with this title")?;
        let info = &page.imageinfo[0];
        if !info.is_free() {
            return Err(format!(
                "the licence \"{}\" is not one that can be used here",
                info.about("LicenseShortName")
            ));
        }
        let (format, bytes) = self.picture(info).await?;
        Ok(Fetched {
            format,
            bytes,
            source: info.source(&page.title),
        })
    }

    async fn pages(&self, which: &[(&str, &str)], width: u32) -> Result<Vec<Page>, Refusal> {
        let width = width.to_string();
        let query = [
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("prop", "imageinfo"),
            ("iiprop", "url|extmetadata"),
            ("iiurlwidth", &width),
            ("iiextmetadatalanguage", "de"),
            (
                "iiextmetadatafilter",
                "License|LicenseShortName|LicenseUrl|Artist|ImageDescription",
            ),
        ];
        let address = url::Url::parse_with_params(&self.api, query.iter().chain(which));
        let address = address.map_err(|error| error.to_string())?;
        let answer = self.get(address.as_str(), MAX_ANSWER).await?;
        let answer: Value = serde_json::from_slice(&answer)
            .map_err(|_| "Wikimedia Commons gave an answer that cannot be read")?;
        if let Some(error) = answer["error"]["info"].as_str() {
            return Err(format!("Wikimedia Commons refused: {error}"));
        }
        match &answer["query"]["pages"] {
            Value::Null => Ok(Vec::new()),
            pages => serde_json::from_value(pages.clone())
                .map_err(|_| "Wikimedia Commons gave an answer that cannot be read".into()),
        }
    }

    async fn picture(&self, info: &Info) -> Result<(PictureFormat, Vec<u8>), Refusal> {
        let address = info.thumburl.as_deref().unwrap_or_default();
        if !address.starts_with(&self.files) {
            return Err("the picture does not lie on the server of Wikimedia".into());
        }
        let bytes = self.get(address, MAX_PICTURE).await?;
        let format = PictureFormat::of(&bytes).ok_or("this kind of picture cannot be used")?;
        Ok((format, bytes))
    }

    async fn get(&self, address: &str, limit: usize) -> Result<Vec<u8>, Refusal> {
        let client = self.client.as_ref().ok_or("no connection is possible")?;
        let lost = |error: reqwest::Error| {
            eprintln!("Commons cannot be reached: {error:?}");
            String::from("Wikimedia Commons cannot be reached")
        };
        let mut response = client.get(address).send().await.map_err(lost)?;
        if !response.status().is_success() {
            return Err(format!("Wikimedia Commons answered {}", response.status()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(lost)? {
            if bytes.len() + chunk.len() > limit {
                return Err("the answer of Wikimedia Commons is too large".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

/// `File:Globe with lines.png` is "Globe with lines".
fn plain_title(title: &str) -> &str {
    let title = title.strip_prefix("File:").unwrap_or(title);
    title.rsplit_once('.').map_or(title, |(name, _)| name)
}

/// The text of a piece of HTML on one line.
fn without_tags(html: &str) -> String {
    let mut text = String::new();
    let mut in_tag = false;
    for char in html.chars() {
        match char {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            char => text.push(char),
        }
    }
    for (code, char) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&nbsp;", " "),
        ("&amp;", "&"),
    ] {
        text = text.replace(code, char);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn info(licence: &str) -> Info {
        Info {
            thumburl: None,
            descriptionurl: Some("https://commons.wikimedia.org/wiki/File:A.png".into()),
            extmetadata: json!({
                "License": { "value": licence },
                "LicenseShortName": { "value": "CC BY 4.0" },
                "LicenseUrl": { "value": "https://creativecommons.org/licenses/by/4.0" },
                "Artist": { "value": "<a href=\"//x\">A &amp;\n B</a>" },
            }),
        }
    }

    #[test]
    fn takes_only_free_licences() {
        for licence in ["pd", "pd-old-100", "cc0", "cc-by-4.0", "CC-BY-SA-3.0-de"] {
            assert!(info(licence).is_free(), "{licence}");
        }
        for licence in [
            "",
            "cc-by-nc-4.0",
            "cc-by-nd-4.0",
            "fair use",
            "gfdl",
            "pdx",
            "attribution",
        ] {
            assert!(!info(licence).is_free(), "{licence}");
        }
    }

    #[test]
    fn names_author_and_licence() {
        let expected = "Bild: „A. B“ von A & B, CC BY 4.0 (https://creativecommons.org/licenses/by/4.0), \
                        https://commons.wikimedia.org/wiki/File:A.png";
        assert_eq!(info("cc-by-4.0").source("File:A. B.png"), expected);
    }
}
