//! Turns an Office file into a PDF, with the supplied converter of ONLYOFFICE or with an installed LibreOffice.

use std::path::{Path, PathBuf};

use tokio::fs;
use tokio::process::Command;
use url::Url;

use crate::child::supplied;

use super::limited::{Ended, Limits, run};
use super::{Pages, PagesError};

/// The converter's number for "PDF".
const PDF: u32 = 513;

/// The converter writes this name into the PDF as its title when the document has none, and PDF programs show it.
const PDF_NAME: &str = "onlyoffice.pdf";

/// How the converter ends when it would need a password.
const PASSWORD_NEEDED: i32 = 90;

/// LibreOffice opens nothing that a document links to, runs no macros and replaces a missing Calibri Light, for which
/// it has no replacement of its own.
const LIBRE_OFFICE_SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="BlockUntrustedRefererLinks" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="DisableMacrosExecution" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Font/Substitution"><prop oor:name="Replacement" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Font/Substitution/FontPairs"><node oor:name="_0" oor:op="replace"><prop oor:name="ReplaceFont" oor:op="fuse"><value>Calibri Light</value></prop><prop oor:name="SubstituteFont" oor:op="fuse"><value>Carlito</value></prop><prop oor:name="Always" oor:op="fuse"><value>false</value></prop><prop oor:name="OnScreenOnly" oor:op="fuse"><value>false</value></prop></node></item>
</oor:items>
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Converter {
    /// The one supplied with the app.
    OnlyOffice,
    LibreOffice,
}

/// LibreOffice, if the teacher has installed it.
pub fn find_libre_office() -> Option<PathBuf> {
    let places: Vec<PathBuf> = if cfg!(windows) {
        let programs = std::env::var_os("ProgramFiles").map(PathBuf::from);
        programs
            .map(|folder| folder.join(r"LibreOffice\program\soffice.exe"))
            .into_iter()
            .collect()
    } else if cfg!(target_os = "macos") {
        vec!["/Applications/LibreOffice.app/Contents/MacOS/soffice".into()]
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path)
            .map(|folder| folder.join("soffice"))
            .collect()
    };
    places.into_iter().find(|place| place.is_file())
}

impl Pages {
    /// Converts the file into a PDF in the same folder.
    pub(super) async fn convert(
        &self,
        source: &Path,
        folder: &Path,
        limits: Limits,
    ) -> Result<(PathBuf, Converter), PagesError> {
        if let Some(pdf) = self.with_only_office(source, folder, limits).await? {
            return Ok((pdf, Converter::OnlyOffice));
        }
        if let Some(program) = &self.libre_office
            && let Some(pdf) = self
                .with_libre_office(program, source, folder, limits)
                .await?
        {
            return Ok((pdf, Converter::LibreOffice));
        }
        Err(PagesError::Damaged)
    }

    /// Nothing if the converter failed because of the document.
    async fn with_only_office(
        &self,
        source: &Path,
        folder: &Path,
        limits: Limits,
    ) -> Result<Option<PathBuf>, PagesError> {
        let fonts = self.fonts().await?;
        let pdf = folder.join(PDF_NAME);
        // Without the last option the converter fetches linked pictures from the web, and a document made in the
        // closed workspace could send data out.
        let task = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<TaskQueueDataConvert>
<m_sFileFrom>{}</m_sFileFrom>
<m_sFileTo>{}</m_sFileTo>
<m_nFormatTo>{PDF}</m_nFormatTo>
<m_sAllFontsPath>{}</m_sAllFontsPath>
<m_sFontDir>{}</m_sFontDir>
<m_sTempDir>{}</m_sTempDir>
<options><allowNetworkRequest>0</allowNetworkRequest></options>
</TaskQueueDataConvert>
"#,
            xml_text(source)?,
            xml_text(&pdf)?,
            xml_text(&fonts.join("AllFonts.js"))?,
            xml_text(fonts)?,
            xml_text(folder)?,
        );
        let task_file = folder.join("task.xml");
        fs::write(&task_file, task).await?;
        let mut command = self.x2t(folder);
        command.arg(&task_file);
        let ended = run(command, limits).await?;
        if ended.status.code() == Some(PASSWORD_NEEDED) {
            return Err(PagesError::Locked);
        }
        Ok(made(pdf, Converter::OnlyOffice, &ended).await)
    }

    /// The folder with the list of the fonts of the system and the supplied ones, which replace missing fonts of Microsoft.
    pub async fn fonts(&self) -> Result<&Path, PagesError> {
        let list = self.font_list.get_or_try_init(|| self.list_fonts());
        Ok(list.await?)
    }

    async fn list_fonts(&self) -> Result<PathBuf, PagesError> {
        let folder = self.kept.folder().await?.join("fonts");
        fs::create_dir_all(&folder).await?;
        let mut command = self.x2t(&folder);
        command
            .arg("-create-allfonts")
            .arg(&folder)
            .arg(self.converter.join("fonts"));
        let ended = run(command, self.limits).await.map_err(|stopped| {
            PagesError::App(format!("the fonts could not be listed: {stopped:?}"))
        })?;
        if ended.status.success() && has_content(&folder.join("AllFonts.js")).await {
            Ok(folder)
        } else {
            Err(PagesError::App(format!(
                "the fonts could not be listed: {ended:?}"
            )))
        }
    }

    fn x2t(&self, folder: &Path) -> Command {
        let program = format!("x2t{}", std::env::consts::EXE_SUFFIX);
        let mut command = supplied(&self.converter.join(program));
        command.current_dir(folder);
        for name in ["TMPDIR", "TEMP", "TMP"] {
            command.env(name, folder);
        }
        command
    }

    /// Nothing if LibreOffice failed because of the document. Its own profile lets it work while the teacher has
    /// LibreOffice open.
    async fn with_libre_office(
        &self,
        program: &Path,
        source: &Path,
        folder: &Path,
        limits: Limits,
    ) -> Result<Option<PathBuf>, PagesError> {
        let profile = folder.join("profile");
        let fonts = profile.join("user").join("fonts");
        fs::create_dir_all(&fonts).await?;
        fs::write(
            profile.join("user").join("registrymodifications.xcu"),
            LIBRE_OFFICE_SETTINGS,
        )
        .await?;
        for family in ["crosextra", "caladea", "liberation"] {
            let mut files = fs::read_dir(self.converter.join("fonts").join(family)).await?;
            while let Some(file) = files.next_entry().await? {
                fs::copy(file.path(), fonts.join(file.file_name())).await?;
            }
        }
        let profile = Url::from_directory_path(&profile)
            .map_err(|()| PagesError::App("the temporary folder has no full path".into()))?;
        // LibreOffice names the PDF like the document.
        let target = folder.join("libreoffice");
        let pdf = target
            .join(source.file_name().unwrap_or_default())
            .with_extension("pdf");
        let mut command = Command::new(program);
        command
            .current_dir(folder)
            .arg(format!("-env:UserInstallation={profile}"))
            .args(["--headless", "--convert-to", "pdf", "--outdir"])
            .arg(&target)
            .arg(source);
        let ended = run(command, limits).await?;
        Ok(made(pdf, Converter::LibreOffice, &ended).await)
    }
}

/// Takes the name of the converter's own file out of a PDF, so that programs show the name that the PDF gets. A title of the
/// document stays. Spaces of the same length keep every position in the file right.
pub(super) fn without_own_name(mut pdf: Vec<u8>) -> Vec<u8> {
    let title = format!(
        r#"<dc:title><rdf:Alt><rdf:li xml:lang="x-default">{PDF_NAME}</rdf:li></rdf:Alt></dc:title>"#
    );
    let title = title.as_bytes();
    if let Some(at) = pdf.windows(title.len()).position(|part| part == title) {
        pdf[at..at + title.len()].fill(b' ');
    }
    pdf
}

/// The PDF, if the program made one.
async fn made(pdf: PathBuf, converter: Converter, ended: &Ended) -> Option<PathBuf> {
    if ended.status.success() && has_content(&pdf).await {
        return Some(pdf);
    }
    eprintln!("{converter:?} made no PDF: {ended:?}");
    None
}

async fn has_content(file: &Path) -> bool {
    fs::metadata(file).await.is_ok_and(|data| data.len() > 0)
}

fn xml_text(path: &Path) -> Result<String, PagesError> {
    let text = path
        .to_str()
        .ok_or_else(|| PagesError::App(format!("{} cannot be written as text", path.display())))?;
    Ok(text.replace('&', "&amp;").replace('<', "&lt;"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_cannot_change_the_task() {
        let path = Path::new("/tmp/a<b>&c");
        assert_eq!(xml_text(path).unwrap(), "/tmp/a&lt;b>&amp;c");
    }
}
