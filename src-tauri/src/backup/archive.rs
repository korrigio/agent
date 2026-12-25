//! The file of a backup: a ZIP with a list of everything in it. What comes from such a file is not trusted. Only names that
//! the app itself gives are understood, and every content has to have exactly the size and the SHA-256 of the list.

use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::result::ZipError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::{BackupProblem, CALENDAR, CHATS, HISTORY, SETTINGS, VERSIONS, WORK};
use crate::files::{disk, is_version};

/// It grows with everything that an older version of the app would not understand or would leave out without a word.
pub(super) const FORMAT: u32 = 1;

/// The first entry. A backup begins with this name, so one that is cut off is not taken for any other file.
const FIRST: &str = "korrigio-agent-sicherung";
const LIST: &str = "manifest.json";

/// Where the name of the first entry begins in a ZIP.
const BEFORE_NAME: usize = 30;

/// Far more than the list of a hundred thousand contents.
const MAX_LIST: u64 = 64 * 1024 * 1024;

/// So much of a file is in the memory at once.
const PIECE: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Manifest {
    format: u32,
    /// The version of the app, for whoever looks for a mistake.
    app: String,
    /// Seconds since 1970.
    pub made: u32,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Entry {
    pub name: String,
    pub size: u64,
    sha256: String,
}

/// What can be in a backup.
#[derive(Debug, PartialEq)]
pub(super) enum Kind {
    /// The databases and the settings.
    Store,
    /// It has its SHA-256 as its name.
    Content,
}

pub(super) fn kind(name: &str) -> Option<Kind> {
    if [HISTORY, CHATS, CALENDAR, SETTINGS].contains(&name) {
        return Some(Kind::Store);
    }
    // The key of a chat, as `Uuid::simple` writes it.
    let is_chat = |chat: &str| {
        chat.len() == 32
            && chat
                .bytes()
                .all(|it| matches!(it, b'0'..=b'9' | b'a'..=b'f'))
    };
    let is_content = match *name.split('/').collect::<Vec<_>>() {
        [VERSIONS, version] => is_version(version),
        [WORK, chat, version] => is_chat(chat) && is_version(version),
        _ => false,
    };
    is_content.then_some(Kind::Content)
}

/// Writes all parts, each with its name in the backup and its place on the disk. Contents that are gone or damaged are left
/// out: the app cannot use them either. Returns their number.
pub(super) fn write(
    file: &Path,
    parts: &[(String, PathBuf)],
    made: u32,
    tell: &mut dyn FnMut(u64),
) -> Result<u32, BackupProblem> {
    let mut zip = ZipWriter::new(BufWriter::new(File::create(file)?));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let compressed = stored.compression_method(CompressionMethod::Deflated);
    zip.start_file(FIRST, stored).map_err(unwritten)?;
    let mut entries = Vec::new();
    let mut left_out = 0;
    for (name, place) in parts {
        disk::point();
        let is_store = kind(name) == Some(Kind::Store);
        if !is_store && !is_whole(name, place)? {
            eprintln!("{name} is missing or damaged and not in the backup");
            left_out += 1;
            continue;
        }
        let mut from = File::open(place)?;
        let size = from.metadata()?.len();
        let options = if is_store { compressed } else { stored };
        // Files from here on need longer numbers.
        let options = options.large_file(size >= u64::from(u32::MAX));
        zip.start_file(name.as_str(), options).map_err(unwritten)?;
        let (size, sha256) = copy(&mut from, &mut zip, u64::MAX, tell)?;
        entries.push(Entry {
            name: name.clone(),
            size,
            sha256,
        });
    }
    let app = env!("CARGO_PKG_VERSION").into();
    let list = Manifest {
        format: FORMAT,
        app,
        made,
        entries,
    };
    zip.start_file(LIST, compressed).map_err(unwritten)?;
    zip.write_all(&serde_json::to_vec(&list).map_err(io::Error::from)?)?;
    let written = zip.finish().map_err(unwritten)?.into_inner();
    disk::sync(&written.map_err(|error| error.into_error())?)?;
    Ok(left_out)
}

fn is_whole(name: &str, place: &Path) -> Result<bool, BackupProblem> {
    match crate::files::version_of_file(place) {
        Ok(version) => Ok(name.ends_with(&version)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn unwritten(error: ZipError) -> BackupProblem {
    io::Error::from(error).into()
}

pub(super) struct Archive {
    zip: ZipArchive<BufReader<File>>,
    pub list: Manifest,
}

impl Archive {
    /// Reads the list of a backup and refuses everything that this version of the app did not write in the same way.
    pub fn open(file: &Path) -> Result<Self, BackupProblem> {
        let mut file = File::open(file)?;
        let mut begins = Vec::new();
        (&mut file)
            .take((BEFORE_NAME + FIRST.len()) as u64)
            .read_to_end(&mut begins)?;
        if !begins.starts_with(b"PK\x03\x04") || begins.get(BEFORE_NAME..) != Some(FIRST.as_bytes())
        {
            return Err(BackupProblem::Foreign);
        }
        let mut zip = ZipArchive::new(BufReader::new(file)).map_err(unread)?;
        let mut list = Vec::new();
        let found = zip.by_name(LIST).map_err(unread)?;
        found
            .take(MAX_LIST)
            .read_to_end(&mut list)
            .map_err(unreadable)?;
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        // The rest of a newer list can look different.
        match serde_json::from_slice(&list) {
            Ok(Format { format: 1..=FORMAT }) => {}
            Ok(Format { format }) if format > FORMAT => return Err(BackupProblem::Newer),
            _ => return Err(BackupProblem::Damaged),
        }
        let list: Manifest = serde_json::from_slice(&list).map_err(|_| BackupProblem::Damaged)?;
        let mut names = HashSet::new();
        let is_right = |entry: &Entry| {
            let is_own = match kind(&entry.name) {
                Some(Kind::Content) => entry.name.ends_with(&entry.sha256),
                Some(Kind::Store) => true,
                None => false,
            };
            is_own && is_version(&entry.sha256)
        };
        let are_right = list
            .entries
            .iter()
            .all(|it| is_right(it) && names.insert(&it.name));
        let has_all = [HISTORY, CHATS, CALENDAR, SETTINGS]
            .map(|store| list.entries.iter().any(|entry| entry.name == store));
        match are_right && has_all == [true; 4] {
            true => Ok(Self { zip, list }),
            false => Err(BackupProblem::Damaged),
        }
    }

    /// Reads one entry completely and refuses it if it is not what the list says.
    pub fn read(
        &mut self,
        entry: &Entry,
        to: &mut dyn Write,
        tell: &mut dyn FnMut(u64),
    ) -> Result<(), BackupProblem> {
        let mut found = self.zip.by_name(&entry.name).map_err(unread)?;
        let (size, sha256) = copy(&mut found, to, entry.size, tell)?;
        match size == entry.size && sha256 == entry.sha256 {
            true => Ok(()),
            false => Err(BackupProblem::Damaged),
        }
    }

    /// Compares everything with the list.
    pub fn check(mut self, tell: &mut dyn FnMut(u64)) -> Result<(), BackupProblem> {
        for entry in std::mem::take(&mut self.list.entries) {
            self.read(&entry, &mut io::sink(), tell)?;
        }
        Ok(())
    }
}

/// Copies at most one piece more than `limit` and returns the size and the SHA-256. Every piece is told.
fn copy(
    from: &mut dyn Read,
    to: &mut dyn Write,
    limit: u64,
    tell: &mut dyn FnMut(u64),
) -> Result<(u64, String), BackupProblem> {
    let mut content = Sha256::new();
    let mut size = 0;
    let mut piece = vec![0; PIECE];
    loop {
        let length = from.read(&mut piece).map_err(unreadable)?;
        if length == 0 || size > limit {
            let digest = content.finalize();
            let sha256 = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            return Ok((size, sha256));
        }
        disk::room()?;
        to.write_all(&piece[..length])?;
        content.update(&piece[..length]);
        size += length as u64;
        tell(length as u64);
    }
}

fn unread(error: ZipError) -> BackupProblem {
    match error {
        ZipError::Io(error) => unreadable(error),
        error => {
            eprintln!("the backup cannot be read: {error}");
            BackupProblem::Damaged
        }
    }
}

/// What the system refuses is a problem of the drive. Everything else is one of the content.
fn unreadable(error: io::Error) -> BackupProblem {
    match error.raw_os_error() {
        Some(_) => error.into(),
        None => {
            eprintln!("the backup is damaged: {error}");
            BackupProblem::Damaged
        }
    }
}
