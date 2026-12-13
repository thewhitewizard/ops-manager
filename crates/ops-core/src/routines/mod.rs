//! Scripts that run by themselves on some hosts and keep what they printed.

mod results;
mod schedule;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use futures_util::future::join_all;
use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};
use serde::{Deserialize, Serialize};
use tokio::{sync::Notify, time::timeout};

use self::results::Results;
pub use self::schedule::Schedule;
use crate::{Attendance, Error, Result, Workspace, commands::required, store::JsonFile};

pub type RoutineId = u32;

/// The clock is checked at least this often, as it may jump: the computer
/// wakes up, or its time is changed.
const CHECK_INTERVAL: Duration = Duration::from_secs(30);
const MAX_DURATION: Duration = Duration::from_secs(60 * 60);
const MAX_KEPT_RUNS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Routine {
    /// Zero for a routine that is not saved yet.
    pub id: RoutineId,
    pub name: String,
    /// Aliases from the SSH configuration.
    pub hosts: Vec<String>,
    pub script: String,
    pub schedule: Schedule,
    pub enabled: bool,
    /// How many results to keep for each host.
    pub keep: usize,
}

/// One run of a routine on one host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: u32,
    pub routine: RoutineId,
    pub host: String,
    pub started: Timestamp,
    pub seconds: f64,
    pub outcome: Outcome,
    /// File holding the output, from the root of the results.
    pub file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Outcome {
    /// The script ended by itself, successfully if the code is 0.
    Finished { code: u32 },
    /// The script did not start or did not reach its end.
    Failed { message: String },
}

impl Outcome {
    pub fn is_success(&self) -> bool {
        *self == Self::Finished { code: 0 }
    }
}

/// A routine and where it stands.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(flatten)]
    pub routine: Routine,
    /// When it runs next, unless it is paused.
    pub next: Option<Timestamp>,
    pub running: bool,
    /// The last run on each of its hosts.
    pub last: Vec<Run>,
}

/// Follows what happens to routines. Called from any thread.
pub trait Observer: Send + Sync {
    /// Routines, their state or their results changed.
    fn changed(&self);
    /// A routine that worked, or never ran, stopped working on a host.
    fn failed(&self, routine: &Routine, run: &Run);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    routine: Routine,
    /// Occurrences before this moment do not count: the routine did not
    /// exist, was paused, or had another schedule.
    since: Timestamp,
}

#[derive(Default)]
struct Activity {
    /// Last start of each routine since the application started.
    started: HashMap<RoutineId, Timestamp>,
    running: Vec<RoutineId>,
}

pub struct Routines {
    routines: JsonFile<Vec<Stored>>,
    /// Oldest first.
    history: JsonFile<Vec<Run>>,
    results: Results,
    workspace: Arc<Workspace>,
    observer: Arc<dyn Observer>,
    activity: Mutex<Activity>,
    changed: Notify,
}

impl Routines {
    pub fn new(
        data: &Path,
        results: PathBuf,
        workspace: Arc<Workspace>,
        observer: Arc<dyn Observer>,
    ) -> Self {
        Self {
            routines: JsonFile::new(data.join("routines.json")),
            history: JsonFile::new(data.join("history.json")),
            results: Results::new(results),
            workspace,
            observer,
            activity: Mutex::default(),
            changed: Notify::new(),
        }
    }

    pub fn list(&self) -> Result<Vec<Status>> {
        let history = self.history.read()?;
        let mut list: Vec<_> = self
            .routines
            .read()?
            .into_iter()
            .map(|stored| {
                let routine = &stored.routine;
                Status {
                    next: self.next(&stored, &history),
                    running: self.activity().running.contains(&routine.id),
                    last: routine
                        .hosts
                        .iter()
                        .filter_map(|host| last_run(&history, routine.id, host).cloned())
                        .collect(),
                    routine: stored.routine,
                }
            })
            .collect();
        list.sort_by_key(|status| status.routine.name.to_lowercase());
        Ok(list)
    }

    /// Adds a routine, or replaces the one with the same identifier.
    pub fn save(&self, mut routine: Routine) -> Result<RoutineId> {
        routine.name = required(&routine.name, "a name")?;
        routine.script = required(&routine.script, "a command")?;
        routine.schedule.check()?;
        routine.keep = routine.keep.clamp(1, MAX_KEPT_RUNS);
        if routine.hosts.is_empty() {
            return Err(Error::Missing("a host"));
        }
        let since = Timestamp::now();
        let id = self.routines.update(|list| {
            match list.iter_mut().find(|known| known.routine.id == routine.id) {
                Some(known) => {
                    let rescheduled = known.routine.schedule != routine.schedule
                        || known.routine.enabled != routine.enabled;
                    if rescheduled {
                        known.since = since;
                    }
                    known.routine = routine.clone();
                }
                None => {
                    routine.id = 1 + list.iter().map(|known| known.routine.id).max().unwrap_or(0);
                    let routine = routine.clone();
                    list.push(Stored { routine, since });
                }
            }
            Ok(routine.id)
        })?;
        self.announce();
        Ok(id)
    }

    /// Pauses or resumes a routine.
    pub fn enable(&self, id: RoutineId, enabled: bool) -> Result<()> {
        self.routines.update(|list| {
            if let Some(known) = list.iter_mut().find(|known| known.routine.id == id) {
                known.routine.enabled = enabled;
                known.since = Timestamp::now();
            }
            Ok(())
        })?;
        self.announce();
        Ok(())
    }

    /// Forgets a routine and its history. The files it wrote stay.
    pub fn delete(&self, id: RoutineId) -> Result<()> {
        self.routines.update(|list| {
            list.retain(|known| known.routine.id != id);
            Ok(())
        })?;
        self.forget(id)?;
        self.announce();
        Ok(())
    }

    /// Past runs of a routine, latest first.
    pub fn runs(&self, id: RoutineId) -> Result<Vec<Run>> {
        let mut runs = self.history.read()?;
        runs.retain(|run| run.routine == id);
        runs.reverse();
        Ok(runs)
    }

    /// What a run printed, or the end of it when it is very long.
    pub fn output(&self, run: u32) -> Result<String> {
        let history = self.history.read()?;
        let file = history
            .iter()
            .find(|known| known.id == run)
            .and_then(|run| run.file.as_deref());
        file.map_or_else(|| Ok(String::new()), |file| Ok(self.results.read(file)?))
    }

    /// The folder where a routine writes, created if needed.
    pub fn folder(&self, id: RoutineId) -> Result<PathBuf> {
        let folder = self.results.folder(&self.find(id)?.name);
        std::fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    pub fn has_enabled(&self) -> bool {
        self.routines
            .read()
            .is_ok_and(|list| list.iter().any(|known| known.routine.enabled))
    }

    /// Runs a routine now, with the user around to answer questions.
    pub async fn run_now(&self, id: RoutineId) -> Result<()> {
        let routine = self.find(id)?;
        if self.begin(id) {
            self.execute(&routine, Attendance::Attended).await;
        }
        Ok(())
    }

    /// Runs routines when they are due, forever. An occurrence missed while
    /// the application was closed is caught up once.
    pub async fn follow_schedules(self: Arc<Self>) {
        loop {
            let wait = match self.due() {
                Ok((due, wait)) => {
                    for routine in due {
                        if self.begin(routine.id) {
                            let routines = self.clone();
                            tokio::spawn(async move {
                                routines.execute(&routine, Attendance::Unattended).await;
                            });
                        }
                    }
                    wait
                }
                Err(error) => {
                    tracing::warn!("routines are on hold: {error}");
                    CHECK_INTERVAL
                }
            };
            let _ = timeout(wait, self.changed.notified()).await;
        }
    }

    /// Routines to start now, and how long to wait for the next one.
    fn due(&self) -> Result<(Vec<Routine>, Duration)> {
        let (history, now) = (self.history.read()?, Timestamp::now());
        let (mut due, mut wait) = (Vec::new(), CHECK_INTERVAL);
        for stored in self.routines.read()? {
            let Some(next) = self.next(&stored, &history) else {
                continue;
            };
            if self.activity().running.contains(&stored.routine.id) {
                continue;
            }
            match Duration::try_from(next.duration_since(now)) {
                Ok(left) if !left.is_zero() => wait = wait.min(left),
                _ => due.push(stored.routine),
            }
        }
        Ok((due, wait))
    }

    fn next(&self, stored: &Stored, history: &[Run]) -> Option<Timestamp> {
        let routine = &stored.routine;
        if !routine.enabled {
            return None;
        }
        let recorded = history
            .iter()
            .rfind(|run| run.routine == routine.id)
            .map(|run| run.started);
        // Also in memory, so that a history that cannot be written does not
        // make a routine run again and again.
        let started = self.activity().started.get(&routine.id).copied();
        let after = [recorded, started]
            .into_iter()
            .flatten()
            .fold(stored.since, Timestamp::max);
        let next = routine
            .schedule
            .next(&after.to_zoned_datetime(TimeZone::system()))?;
        Some(next.timestamp())
    }

    /// Marks a routine as running; `false` if it already was.
    fn begin(&self, id: RoutineId) -> bool {
        let mut activity = self.activity();
        if activity.running.contains(&id) {
            return false;
        }
        activity.running.push(id);
        activity.started.insert(id, Timestamp::now());
        true
    }

    async fn execute(&self, routine: &Routine, attendance: Attendance) {
        self.observer.changed();
        let started = ZonedDateTime::now();
        let runs = join_all(
            routine
                .hosts
                .iter()
                .map(|host| self.run_on(routine, host, &started, attendance)),
        )
        .await;

        let blocked = runs.iter().any(|(_, blocked)| *blocked);
        let runs: Vec<_> = runs.into_iter().map(|(run, _)| run).collect();
        match self.record(routine, runs) {
            Ok(failures) => {
                for run in &failures {
                    self.observer.failed(routine, run);
                }
            }
            Err(error) => tracing::warn!("a run could not be recorded: {error}"),
        }
        // Trying again and again would not help, and could get this computer
        // banned by the server.
        if blocked
            && attendance == Attendance::Unattended
            && let Err(error) = self.enable(routine.id, false)
        {
            tracing::warn!("a routine could not be paused: {error}");
        }
        self.activity().running.retain(|id| *id != routine.id);
        self.announce();
    }

    /// Also tells whether only the user can make the next run work.
    async fn run_on(
        &self,
        routine: &Routine,
        host: &str,
        started: &ZonedDateTime,
        attendance: Attendance,
    ) -> (Run, bool) {
        let clock = Instant::now();
        let mut file = None;
        let result: Result<u32> = async {
            let mut recording = self.results.create(&routine.name, host, started)?;
            file = Some(recording.path.clone());
            let code = timeout(
                MAX_DURATION,
                self.workspace
                    .run(host, &routine.script, attendance, |bytes| {
                        recording.write(bytes);
                    }),
            )
            .await
            .map_err(|_| Error::TooLong)??;
            recording.finish()?;
            Ok(code)
        }
        .await;
        let blocked = matches!(&result, Err(error) if error.needs_user());
        let run = Run {
            id: 0,
            routine: routine.id,
            host: host.to_owned(),
            started: started.timestamp(),
            seconds: clock.elapsed().as_secs_f64(),
            outcome: match result {
                Ok(code) => Outcome::Finished { code },
                Err(error) => Outcome::Failed {
                    message: error.to_string(),
                },
            },
            file,
        };
        (run, blocked)
    }

    /// Adds runs to the history, drops the oldest ones with their files, and
    /// returns the failures the user does not know about yet.
    fn record(&self, routine: &Routine, runs: Vec<Run>) -> Result<Vec<Run>> {
        let (failures, dropped) = self.history.update(|history| {
            let mut failures = Vec::new();
            for mut run in runs {
                let worked = last_run(history, routine.id, &run.host)
                    .is_none_or(|previous| previous.outcome.is_success());
                run.id = 1 + history.iter().map(|known| known.id).max().unwrap_or(0);
                if worked && !run.outcome.is_success() {
                    failures.push(run.clone());
                }
                history.push(run);
            }
            let mut dropped = Vec::new();
            for host in &routine.hosts {
                let same = |run: &Run| run.routine == routine.id && run.host == *host;
                let mut excess = history
                    .iter()
                    .filter(|run| same(run))
                    .count()
                    .saturating_sub(routine.keep);
                history.retain(|run| {
                    if excess == 0 || !same(run) {
                        return true;
                    }
                    excess -= 1;
                    dropped.extend(run.file.clone());
                    false
                });
            }
            Ok((failures, dropped))
        })?;
        for file in dropped {
            self.results.delete(&file);
        }
        Ok(failures)
    }

    fn find(&self, id: RoutineId) -> Result<Routine> {
        let list = self.routines.read()?;
        list.into_iter()
            .map(|stored| stored.routine)
            .find(|routine| routine.id == id)
            .ok_or(Error::UnknownRoutine)
    }

    fn forget(&self, id: RoutineId) -> Result<()> {
        self.history.update(|history| {
            history.retain(|run| run.routine != id);
            Ok(())
        })
    }

    fn announce(&self) {
        self.changed.notify_one();
        self.observer.changed();
    }

    fn activity(&self) -> MutexGuard<'_, Activity> {
        self.activity.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn last_run<'a>(history: &'a [Run], routine: RoutineId, host: &str) -> Option<&'a Run> {
    history
        .iter()
        .rfind(|run| run.routine == routine && run.host == host)
}
