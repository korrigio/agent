//! The files of the model that writes speech down, and those of the voice that reads answers aloud. They are too large to come
//! with the app, so the teacher loads them once, each only if they want it.
//! `speech/lock.json` has their address, sizes and hashes, and nothing is used that differs from it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use reqwest::header::RANGE;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;

use super::Download;

const LOCK: &str = include_str!("../../../speech/lock.json");

const CONNECTING: Duration = Duration::from_secs(10);
/// A connection that brings nothing for so long is lost.
const SILENCE: Duration = Duration::from_secs(30);
/// So many times in a row a lost connection is tried again without anything new. The pause doubles each time.
const TRIES: u32 = 5;
const FIRST_PAUSE: Duration = Duration::from_secs(1);
/// The window learns about each of these steps, in bytes.
const STEP: u64 = 1_000_000;

#[derive(Deserialize)]
struct Lock {
    model: Pinned,
    voice: Pinned,
}

/// What is to be loaded.
#[derive(Clone, Deserialize)]
struct Pinned {
    name: String,
    address: String,
    files: Vec<PinnedFile>,
}

#[derive(Clone, Deserialize)]
struct PinnedFile {
    /// Can be in a folder.
    name: String,
    size: u64,
    sha256: String,
}

/// Why the model was not loaded.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LoadProblem {
    /// The connection was lost, also after several tries. What is there already stays for the next time.
    Unreachable,
    /// Something else came than what is pinned.
    Changed,
    DiskFull,
    /// The teacher stopped it, or another start has taken its place.
    Stopped,
    Failed,
}

impl From<io::Error> for LoadProblem {
    fn from(cause: io::Error) -> Self {
        eprintln!("the model for speech could not be stored: {cause}");
        match cause.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::DiskFull,
            _ => Self::Failed,
        }
    }
}

/// Why one connection did not bring the rest of a file.
enum Break {
    /// It can work the next time.
    Lost(String),
    Final(LoadProblem),
}

impl From<io::Error> for Break {
    fn from(cause: io::Error) -> Self {
        Self::Final(cause.into())
    }
}

impl From<reqwest::Error> for Break {
    fn from(cause: reqwest::Error) -> Self {
        Self::Lost(format!("{cause:?}"))
    }
}

pub struct Model {
    /// The app's own folder for everything about speech.
    folder: PathBuf,
    pinned: Pinned,
    first_pause: Duration,
    /// Ends the loading that runs, if there is one.
    loading: Mutex<CancellationToken>,
    /// Whoever changes or uses the files.
    pub(super) files: tokio::sync::Mutex<()>,
}

impl Model {
    /// `data` is the app's own folder.
    pub fn new(data: &Path, download: Download) -> Self {
        let lock: Lock = serde_json::from_str(LOCK).expect("the file is part of the app");
        let pinned = match download {
            Download::Recogniser => lock.model,
            Download::Voice => lock.voice,
        };
        Self::with(data, pinned, FIRST_PAUSE)
    }

    fn with(data: &Path, pinned: Pinned, first_pause: Duration) -> Self {
        Self {
            folder: data.join("speech"),
            pinned,
            first_pause,
            loading: Mutex::default(),
            files: tokio::sync::Mutex::default(),
        }
    }

    /// Another model gets another folder.
    pub(super) fn place(&self) -> PathBuf {
        self.folder.join(&self.pinned.name)
    }

    /// In bytes, of all files together.
    pub fn size(&self) -> u64 {
        self.pinned.files.iter().map(|file| file.size).sum()
    }

    /// A file only gets its name when its content was checked.
    pub fn is_ready(&self) -> bool {
        let place = self.place();
        let mut files = self.pinned.files.iter();
        files.all(|file| length(&place.join(&file.name)) == file.size)
    }

    /// Loads what is not there yet and tells how many bytes there are. It takes the place of a loading that runs already.
    pub async fn load(&self, tell: impl Fn(u64)) -> Result<(), LoadProblem> {
        let stop = CancellationToken::new();
        self.replace_loading(stop.clone()).cancel();
        let _files = self.files.lock().await;
        tokio::select! {
            biased;
            () = stop.cancelled() => Err(LoadProblem::Stopped),
            loaded = self.load_all(tell) => loaded,
        }
    }

    fn replace_loading(&self, next: CancellationToken) -> CancellationToken {
        let mut loading = self.loading.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut loading, next)
    }

    /// Ends the loading and deletes what is there of a model that is not complete.
    pub async fn stop_loading(&self) -> io::Result<()> {
        self.replace_loading(CancellationToken::new()).cancel();
        let _files = self.files.lock().await;
        if self.is_ready() {
            return Ok(());
        }
        self.delete()
    }

    /// Deletes everything that was loaded.
    pub async fn remove(&self) -> io::Result<()> {
        self.replace_loading(CancellationToken::new()).cancel();
        let _files = self.files.lock().await;
        self.delete()
    }

    fn delete(&self) -> io::Result<()> {
        gone(fs::remove_dir_all(self.place()))?;
        // Only if nothing else is in it.
        let _ = fs::remove_dir(&self.folder);
        Ok(())
    }

    fn part(&self, file: &PinnedFile) -> PathBuf {
        self.place().join(format!("{}.part", file.name))
    }

    async fn load_all(&self, tell: impl Fn(u64)) -> Result<(), LoadProblem> {
        // Whom the app contacts is named in `src/AboutApp.tsx`.
        let client = Client::builder()
            .user_agent(concat!("KorrigioAgent/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(CONNECTING)
            .read_timeout(SILENCE)
            .build();
        let client = client.map_err(|error| {
            eprintln!("no connection is possible: {error:?}");
            LoadProblem::Failed
        })?;
        let mut before = 0;
        for file in &self.pinned.files {
            let whole = self.place().join(&file.name);
            if length(&whole) != file.size {
                fs::create_dir_all(whole.parent().unwrap_or(&self.folder))?;
                self.load_file(&client, file, &|bytes| tell(before + bytes))
                    .await?;
                fs::rename(self.part(file), whole)?;
            }
            before += file.size;
            tell(before);
        }
        Ok(())
    }

    /// Loads one file to its end and checks it.
    async fn load_file(
        &self,
        client: &Client,
        file: &PinnedFile,
        tell: &impl Fn(u64),
    ) -> Result<(), LoadProblem> {
        let part = self.part(file);
        let address = format!("{}/{}", self.pinned.address, file.name);
        // A server that begins anew each time must not go on for ever, so only what was never there counts as progress.
        let mut most = length(&part);
        let mut tries = 0;
        loop {
            match go_on(client, &address, &part, file.size, tell).await {
                Ok(()) => break,
                Err(Break::Final(problem)) => {
                    if matches!(problem, LoadProblem::Changed | LoadProblem::DiskFull) {
                        gone(fs::remove_file(&part))?;
                    }
                    return Err(problem);
                }
                Err(Break::Lost(cause)) => {
                    eprintln!("the connection to {address} was lost: {cause}");
                    if length(&part) >= most + STEP {
                        most = length(&part);
                        tries = 0;
                    }
                    if tries == TRIES {
                        return Err(LoadProblem::Unreachable);
                    }
                    sleep(self.first_pause * 2_u32.pow(tries)).await;
                    tries += 1;
                }
            }
        }
        if hash_of(&part).await? != file.sha256 {
            eprintln!("{address} has another content than the pinned one");
            fs::remove_file(&part)?;
            return Err(LoadProblem::Changed);
        }
        Ok(())
    }
}

/// Loads the rest of a file with one connection, or the whole file if the server cannot go on in the middle.
async fn go_on(
    client: &Client,
    address: &str,
    part: &Path,
    size: u64,
    tell: &impl Fn(u64),
) -> Result<(), Break> {
    let mut there = length(part);
    if there >= size {
        // The hash decides, also about a file that is too long.
        return Ok(());
    }
    let mut request = client.get(address);
    if there > 0 {
        request = request.header(RANGE, format!("bytes={there}-"));
    }
    let mut response = request.send().await?;
    let mut options = OpenOptions::new();
    let mut to = match response.status() {
        StatusCode::PARTIAL_CONTENT => options.create(true).append(true).open(part)?,
        StatusCode::OK => {
            there = 0;
            File::create(part)?
        }
        status if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS => {
            return Err(Break::Lost(status.to_string()));
        }
        status => {
            eprintln!("{address} was refused: {status}");
            return Err(Break::Final(LoadProblem::Failed));
        }
    };
    while let Some(bytes) = response.chunk().await? {
        let next = there + bytes.len() as u64;
        if next > size {
            eprintln!("{address} has more than the {size} bytes of the pinned file");
            return Err(Break::Final(LoadProblem::Changed));
        }
        to.write_all(&bytes)?;
        if next / STEP > there / STEP {
            tell(next);
        }
        there = next;
    }
    if there < size {
        return Err(Break::Lost(format!("{there} of {size} bytes")));
    }
    to.sync_all()?;
    Ok(())
}

/// Nothing is there if it cannot be seen.
fn length(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |file| file.len())
}

/// Not on another thread: whoever stops it must be able to delete the file at once, and Windows refuses that while it is open.
async fn hash_of(file: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut from = File::open(file)?;
    let mut bytes = vec![0; 1024 * 1024];
    loop {
        match from.read(&mut bytes)? {
            0 => break,
            count => hash.update(&bytes[..count]),
        }
        tokio::task::yield_now().await;
    }
    let bytes = hash.finalize();
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// What was not there needs no deleting.
fn gone(deleted: io::Result<()>) -> io::Result<()> {
    match deleted {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        deleted => deleted,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;

    use super::*;

    /// How a server answers a request.
    struct Answer {
        status: &'static str,
        /// The length that it names.
        length: usize,
        /// What it sends before it closes the connection.
        body: Vec<u8>,
        /// Then it keeps the connection open instead.
        hangs: bool,
    }

    fn whole(content: &[u8]) -> Answer {
        Answer {
            status: "200 OK",
            length: content.len(),
            body: content.to_vec(),
            hangs: false,
        }
    }

    fn refusal(status: &'static str) -> Answer {
        Answer {
            status,
            ..whole(b"")
        }
    }

    /// The first bytes of an answer, and then the connection breaks.
    fn broken(answer: Answer, bytes: usize) -> Answer {
        let body = answer.body[..bytes.min(answer.body.len())].to_vec();
        Answer { body, ..answer }
    }

    /// From this byte on, as the server of the model answers.
    fn from(content: &[u8], start: usize) -> Answer {
        let status = if start == 0 {
            "200 OK"
        } else {
            "206 Partial Content"
        };
        Answer {
            status,
            ..whole(&content[start..])
        }
    }

    /// The path and the first byte that was asked for.
    type Asked = Arc<Mutex<Vec<(String, usize)>>>;

    /// A server that answers with the number of the request, counted from 0, its path and the first byte.
    fn server(answer: impl Fn(usize, &str, usize) -> Answer + Send + 'static) -> (String, Asked) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Asked::default();
        let log = asked.clone();
        std::thread::spawn(move || {
            let mut open = Vec::new();
            for connection in listener.incoming() {
                let mut connection = connection.unwrap();
                let (path, start) = read_request(&connection);
                let number = log.lock().unwrap().len();
                log.lock().unwrap().push((path.clone(), start));
                let answer = answer(number, &path, start);
                let head = format!(
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    answer.status, answer.length
                );
                let _ = connection.write_all(head.as_bytes());
                let _ = connection.write_all(&answer.body);
                if answer.hangs {
                    open.push(connection);
                }
            }
        });
        (address, asked)
    }

    fn read_request(connection: &TcpStream) -> (String, usize) {
        let mut lines = BufReader::new(connection).lines().map(Result::unwrap);
        let first = lines.next().unwrap();
        let path = first.split(' ').nth(1).unwrap().to_owned();
        let range = lines.take_while(|line| !line.is_empty()).find_map(|line| {
            line.to_lowercase()
                .strip_prefix("range: bytes=")
                .map(str::to_owned)
        });
        let start = range.map_or(0, |range| range.trim_end_matches('-').parse().unwrap());
        (path, start)
    }

    const SMALL: &[u8] = b"small";

    fn large() -> Vec<u8> {
        (0..9_000_000_u32).map(|byte| (byte % 251) as u8).collect()
    }

    fn pinned(address: &str, files: &[(&str, &[u8])]) -> Pinned {
        let files = files.iter().map(|(name, content)| PinnedFile {
            name: (*name).into(),
            size: content.len() as u64,
            sha256: (Sha256::digest(content).iter())
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        });
        Pinned {
            name: "model".into(),
            address: address.into(),
            files: files.collect(),
        }
    }

    struct Test {
        model: Arc<Model>,
        data: tempfile::TempDir,
        asked: Asked,
    }

    /// Loads the large file and then the small one from a server that answers like this.
    fn test(answer: impl Fn(usize, &str, usize) -> Answer + Send + 'static) -> Test {
        let (address, asked) = server(answer);
        let data = tempfile::tempdir().unwrap();
        let files = [("large", &large()[..]), ("small", SMALL)];
        let model = Model::with(
            data.path(),
            pinned(&address, &files),
            Duration::from_millis(1),
        );
        Test {
            model: Arc::new(model),
            data,
            asked,
        }
    }

    impl Test {
        async fn load(&self) -> Result<(), LoadProblem> {
            self.model.load(|_| {}).await
        }

        /// The first bytes that were asked for.
        fn starts(&self) -> Vec<usize> {
            let asked = self.asked.lock().unwrap();
            asked.iter().map(|(_, start)| *start).collect()
        }

        fn is_empty(&self) -> bool {
            !self.data.path().join("speech").exists()
        }

        fn has_nothing_of(&self, name: &str) -> bool {
            let place = self.model.place();
            !place.join(name).exists() && !place.join(format!("{name}.part")).exists()
        }
    }

    /// Answers rightly.
    fn right(path: &str, start: usize) -> Answer {
        match path {
            "/large" => from(&large(), start),
            "/small" => from(SMALL, start),
            path => panic!("{path}"),
        }
    }

    #[test]
    fn the_pinned_files_are_complete() {
        for (download, count, megabytes) in [
            (Download::Recogniser, 4, 600..700),
            (Download::Voice, 10, 110..120),
        ] {
            let model = Model::new(Path::new("data"), download);
            assert_eq!(model.pinned.files.len(), count);
            assert!(megabytes.contains(&(model.size() / 1_000_000)));
            assert!(model.pinned.address.starts_with("https://"));
            for file in &model.pinned.files {
                assert_eq!(file.sha256.len(), 64, "{}", file.name);
            }
        }
    }

    #[tokio::test]
    async fn loads_everything_once_and_tells_how_far_it_is() {
        let test = test(|_, path, start| right(path, start));
        assert!(!test.model.is_ready());
        let told = Mutex::new(Vec::new());
        let loaded = test.model.load(|there| told.lock().unwrap().push(there));
        assert_eq!(loaded.await, Ok(()));
        assert!(test.model.is_ready());
        assert_eq!(fs::read(test.model.place().join("small")).unwrap(), SMALL);
        assert_eq!(fs::read(test.model.place().join("large")).unwrap(), large());
        let told = told.into_inner().unwrap();
        assert!(told.is_sorted() && told.len() > 5, "{told:?}");
        assert_eq!(told.last(), Some(&test.model.size()));

        assert_eq!(test.load().await, Ok(()));
        assert_eq!(test.starts(), [0, 0]);

        test.model.remove().await.unwrap();
        assert!(!test.model.is_ready() && test.is_empty());
        // There is nothing more to delete.
        test.model.remove().await.unwrap();
    }

    #[tokio::test]
    async fn one_download_leaves_the_other_alone_and_can_have_folders() {
        let (address, _) = server(|_, _, _| whole(SMALL));
        let data = tempfile::tempdir().unwrap();
        let of = |name: &str, file| {
            let pinned = Pinned {
                name: name.into(),
                ..pinned(&address, &[(file, SMALL)])
            };
            Model::with(data.path(), pinned, Duration::from_millis(1))
        };
        let (first, second) = (of("first", "file"), of("second", "a/b/file"));
        first.load(|_| {}).await.unwrap();
        second.load(|_| {}).await.unwrap();
        assert!(first.is_ready() && second.is_ready());
        assert!(second.place().join("a/b/file").exists());
        first.remove().await.unwrap();
        assert!(!first.is_ready() && second.is_ready());
        first.stop_loading().await.unwrap();
        assert!(second.is_ready());
        second.remove().await.unwrap();
        assert!(!data.path().join("speech").exists());
    }

    #[tokio::test]
    async fn goes_on_where_the_connection_was_lost() {
        // More often than it would try without progress.
        let test = test(|_, path, start| broken(right(path, start), 1_200_000));
        assert_eq!(test.load().await, Ok(()));
        let starts = test.starts();
        assert!(starts.len() > TRIES as usize + 2, "{starts:?}");
        assert!(starts[..starts.len() - 1].is_sorted_by(|a, b| a < b));
        assert_eq!(fs::read(test.model.place().join("large")).unwrap(), large());
    }

    #[tokio::test]
    async fn a_server_that_begins_anew_each_time_does_not_keep_it_busy_for_ever() {
        let lasting = test(|_, _, _| broken(whole(&large()), 5_000_000));
        assert_eq!(lasting.load().await, Err(LoadProblem::Unreachable));
        assert_eq!(lasting.starts().len(), TRIES as usize + 1);

        let once = test(|number, path, _| match number {
            0 => broken(whole(&large()), 5_000_000),
            _ => right(path, 0),
        });
        assert_eq!(once.load().await, Ok(()));
        assert_eq!(fs::read(once.model.place().join("large")).unwrap(), large());
    }

    #[tokio::test]
    async fn what_is_there_stays_for_the_next_time_when_nobody_answers() {
        let test = test(|number, path, start| match number {
            0 => broken(right(path, start), 5_000_000),
            1..=6 => refusal("503 Service Unavailable"),
            _ => right(path, start),
        });
        assert_eq!(test.load().await, Err(LoadProblem::Unreachable));
        assert!(!test.model.is_ready());
        assert_eq!(test.load().await, Ok(()));
        let there = test.starts()[7];
        assert!((1..=5_000_000).contains(&there), "{there}");

        let nobody = Model::with(
            test.data.path(),
            pinned("http://127.0.0.1:1", &[("other", b"other")]),
            Duration::from_millis(1),
        );
        assert_eq!(nobody.load(|_| {}).await, Err(LoadProblem::Unreachable));
    }

    #[tokio::test]
    async fn another_content_is_never_used() {
        let changed = test(|_, path, start| {
            let mut answer = right(path, start);
            answer.body[0] ^= 1;
            answer
        });
        assert_eq!(changed.load().await, Err(LoadProblem::Changed));
        assert!(changed.has_nothing_of("large"));
        assert!(!changed.model.is_ready());

        let longer = test(|_, _, _| whole(&[large(), large()].concat()));
        assert_eq!(longer.load().await, Err(LoadProblem::Changed));
        assert!(longer.has_nothing_of("large"));
        assert_eq!(longer.starts().len(), 1);

        // A part that something else has written is noticed as well.
        let test = test(|_, path, start| right(path, start));
        fs::create_dir_all(test.model.place()).unwrap();
        fs::write(test.model.place().join("large.part"), b"something else").unwrap();
        assert_eq!(test.load().await, Err(LoadProblem::Changed));
        assert_eq!(test.load().await, Ok(()));
    }

    #[tokio::test]
    async fn a_refusal_is_not_tried_again() {
        let test = test(|_, _, _| refusal("404 Not Found"));
        assert_eq!(test.load().await, Err(LoadProblem::Failed));
        assert_eq!(test.starts().len(), 1);
    }

    #[test]
    fn a_full_disk_has_its_own_message() {
        let full = io::Error::from(ErrorKind::StorageFull);
        assert_eq!(LoadProblem::from(full), LoadProblem::DiskFull);
        let other = io::Error::from(ErrorKind::PermissionDenied);
        assert_eq!(LoadProblem::from(other), LoadProblem::Failed);
    }

    /// The small file is there, and the large one stops in the middle.
    fn hanging() -> Test {
        test(|number, path, start| match (number, path) {
            (0, "/large") => Answer {
                hangs: true,
                ..broken(right(path, start), 5_000_000)
            },
            _ => right(path, start),
        })
    }

    async fn begun(test: &Test) -> tokio::task::JoinHandle<Result<(), LoadProblem>> {
        let (told, mut begun) = tokio::sync::mpsc::unbounded_channel();
        let model = test.model.clone();
        let loading =
            tokio::spawn(async move { model.load(|there| told.send(there).unwrap()).await });
        while begun.recv().await.expect("it is loading") < 4_000_000 {}
        loading
    }

    #[tokio::test]
    async fn stopping_and_removing_end_it_and_leave_nothing() {
        for removes in [false, true] {
            let test = hanging();
            let loading = begun(&test).await;
            match removes {
                true => test.model.remove().await.unwrap(),
                false => test.model.stop_loading().await.unwrap(),
            }
            assert_eq!(loading.await.unwrap(), Err(LoadProblem::Stopped));
            assert!(test.is_empty());
        }
        // Whoever stops too late keeps the model.
        let test = test(|_, path, start| right(path, start));
        assert_eq!(test.load().await, Ok(()));
        test.model.stop_loading().await.unwrap();
        assert!(test.model.is_ready());
    }

    #[tokio::test]
    async fn another_start_takes_its_place_and_goes_on() {
        let test = hanging();
        let first = begun(&test).await;
        assert_eq!(test.load().await, Ok(()));
        assert_eq!(first.await.unwrap(), Err(LoadProblem::Stopped));
        assert!(test.starts()[1] >= 4_000_000, "{:?}", test.starts());
    }
}
