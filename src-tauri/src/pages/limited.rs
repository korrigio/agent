//! Runs a program that works on an untrusted document, with limits for it and everything it starts.

use std::collections::HashMap;
use std::io;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::process::Command;
use tokio::time::{sleep, timeout};

use crate::child::{read_beginning, without_window};

/// How often the memory is measured.
const INTERVAL: Duration = Duration::from_millis(100);

/// How often in a row a program may be invisible, because it can have ended just now.
const UNSEEN_AT_MOST: u32 = 3;

/// How long the text of a program may still take after everything was ended.
const TEXT_TIME: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    /// Bytes in the memory, of the program and everything it started together.
    pub memory: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(60),
            memory: 2 * 1024 * 1024 * 1024,
        }
    }
}

impl Limits {
    /// With no more than this many bytes.
    pub fn within(self, memory: u64) -> Self {
        Self {
            memory: self.memory.min(memory),
            ..self
        }
    }
}

/// The program ended by itself, also if it failed.
#[derive(Debug)]
pub struct Ended {
    pub status: ExitStatus,
    /// The beginning of what it printed.
    pub output: String,
    pub message: String,
}

#[derive(Debug, PartialEq)]
pub enum Stopped {
    TimeOver,
    TooMuchMemory,
    /// The app could not start or watch the program. This says nothing about the document.
    App(String),
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        Self::App(error.to_string())
    }
}

/// Runs the program to its end. Dropping the future ends it, together with everything it started.
pub async fn run(mut command: Command, limits: Limits) -> Result<Ended, Stopped> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    without_window(&mut command);
    let mut child = command.spawn().map_err(|cause| {
        let program = command.as_std().get_program().display();
        Stopped::App(format!("{program} could not be started: {cause}"))
    })?;
    let output = tokio::spawn(read_beginning(child.stdout.take().expect("it is piped")));
    let message = tokio::spawn(read_beginning(child.stderr.take().expect("it is piped")));
    let id = child.id().expect("it was not waited for yet");
    let mut family = Family::new(Pid::from_u32(id))?;

    let watched = async {
        let mut unseen = 0;
        loop {
            match family.memory() {
                Some(memory) if memory > limits.memory => return Err(Stopped::TooMuchMemory),
                Some(_) => unseen = 0,
                // Without seeing it, there would be no limit.
                None if unseen < UNSEEN_AT_MOST => unseen += 1,
                None => return Err(Stopped::App("the program cannot be watched".into())),
            }
            tokio::select! {
                status = child.wait() => return Ok(status?),
                () = sleep(INTERVAL) => {}
            }
        }
    };
    let ended = timeout(limits.time, watched).await;
    // Also after a normal end, so that nothing stays behind.
    drop(family);
    let status = ended.unwrap_or(Err(Stopped::TimeOver))?;
    let printed = async { tokio::try_join!(output, message) };
    let (output, message) = timeout(TEXT_TIME, printed)
        .await
        .map_err(|_| Stopped::App("the program's output did not end".into()))?
        .map_err(io::Error::from)?;
    Ok(Ended {
        status,
        output: output?,
        message: message?,
    })
}

/// A program and everything it started. Ends all of it when it is dropped.
struct Family {
    system: System,
    first: Pid,
    /// Every member seen so far, with the time it started: the system gives the numbers away again.
    members: HashMap<Pid, u64>,
}

impl Family {
    fn new(first: Pid) -> Result<Self, Stopped> {
        let system = System::new().map_err(|error| Stopped::App(error.to_string()))?;
        let mut family = Self {
            system,
            first,
            members: HashMap::new(),
        };
        family.refresh();
        Ok(family)
    }

    fn refresh(&mut self) {
        let kind = ProcessRefreshKind::nothing().with_memory().without_tasks();
        self.system
            .refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        if self.members.is_empty()
            && let Some(first) = self.system.process(self.first)
        {
            self.members.insert(self.first, first.start_time());
        }
        loop {
            let system = &self.system;
            let is_member = |id: Pid| {
                let started = self.members.get(&id);
                started.is_some()
                    && started == system.process(id).map(|it| it.start_time()).as_ref()
            };
            let joined: Vec<_> = system
                .processes()
                .iter()
                .filter(|(id, process)| !is_member(**id) && process.parent().is_some_and(is_member))
                .map(|(id, process)| (*id, process.start_time()))
                .collect();
            if joined.is_empty() {
                return;
            }
            self.members.extend(joined);
        }
    }

    fn running(&self) -> impl Iterator<Item = &sysinfo::Process> {
        self.members.iter().filter_map(|(id, started)| {
            let process = self.system.process(*id)?;
            (process.start_time() == *started).then_some(process)
        })
    }

    /// Nothing if no member can be seen.
    fn memory(&mut self) -> Option<u64> {
        self.refresh();
        self.running()
            .map(sysinfo::Process::memory)
            .reduce(|sum, memory| sum + memory)
    }
}

impl Drop for Family {
    fn drop(&mut self) {
        self.refresh();
        for process in self.running() {
            process.kill();
        }
    }
}
