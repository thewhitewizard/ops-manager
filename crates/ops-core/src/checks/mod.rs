//! Web services asked, again and again, whether they are well.
//!
//! A check sends one request to an address, from this computer or from a host
//! through its SSH connection: from there, `localhost` and ports that are not
//! published can be reached. The certificate of a secure address is read on
//! the way, to see it coming to its end.

pub(crate) mod probe;
mod watch;

use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tokio::{net::TcpStream, sync::Notify, time::timeout};

pub use self::watch::Ending;
use self::{
    probe::{Address, Answer, Probe, probe},
    watch::{Certificates, Streak, Turn},
};
use crate::{Attendance, Error, Result, Workspace, alerts::Alert, store::JsonFile};

pub type CheckId = u32;

/// The longest a request may take, connection included.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How many past response times are kept for each check.
const HISTORY: usize = 30;
const MIN_INTERVAL: u32 = 10;
const MAX_INTERVAL: u32 = 24 * 60 * 60;
/// Saved checks are read again at least this often.
const RELOAD: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// Zero for a check that is not saved yet.
    pub id: CheckId,
    /// Empty to name it after its address.
    #[serde(default)]
    pub name: String,
    pub url: String,
    /// The host the request leaves from, or this computer.
    pub from: Option<String>,
    /// The status code to expect; any below 400 will do otherwise.
    pub expect: Option<u16>,
    /// Text the answer has to contain, if any.
    #[serde(default)]
    pub containing: String,
    /// Seconds between two requests.
    pub every: u32,
    pub enabled: bool,
    /// Whether the user wants notifications about it.
    #[serde(default = "yes")]
    pub notify: bool,
}

/// Checks saved by an earlier version notify.
fn yes() -> bool {
    true
}

impl Check {
    /// Its name, or its address without the scheme, as in the interface.
    fn label(&self) -> &str {
        if !self.name.trim().is_empty() {
            return self.name.trim();
        }
        let address = self.url.trim();
        let address = address.split_once("://").map_or(address, |(_, rest)| rest);
        address.strip_suffix('/').unwrap_or(address)
    }

    /// Paused checks can still be asked by hand: the user is there to see.
    fn is_silent(&self) -> bool {
        !self.enabled || !self.notify
    }

    /// Whether what was found for `other` is also true of this one.
    fn asks_the_same(&self, other: &Self) -> bool {
        (&self.url, &self.from, self.expect, &self.containing)
            == (&other.url, &other.from, other.expect, &other.containing)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Not asked yet.
    Pending,
    Up,
    Down,
    /// Its host needs the user to connect.
    Waiting,
    /// Its host refuses to pass requests on: the service could not be asked.
    Blocked,
    Paused,
}

/// A check and where it stands.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(flatten)]
    pub check: Check,
    pub state: State,
    /// Why it is down, waiting or blocked.
    pub problem: Option<String>,
    /// The last status code received.
    pub code: Option<u16>,
    /// How long the last answer took.
    pub millis: Option<u32>,
    /// Recent response times, oldest first; none for a request that failed.
    pub history: Vec<Option<u32>>,
    /// When the certificate of the server expires.
    pub certificate: Option<Timestamp>,
    /// Whether that is soon.
    pub ending: Option<Ending>,
    pub checked: Option<Timestamp>,
}

/// Follows what happens to checks. Called from any thread.
pub trait Observer: Send + Sync {
    /// Checks or their state changed.
    fn changed(&self);
    /// Something the user should be told, see [`crate::alerts`].
    fn alert(&self, alert: Alert);
}

#[derive(Default)]
struct Live {
    state: Option<State>,
    problem: Option<String>,
    code: Option<u16>,
    millis: Option<u32>,
    history: VecDeque<Option<u32>>,
    certificate: Option<Timestamp>,
    checked: Option<Timestamp>,
    /// When the last request started.
    started: Option<Instant>,
    /// The request on its way: the answer to any other does not count.
    running: Option<Ticket>,
    streak: Streak,
}

impl Live {
    /// Makes the check due, whatever is on its way.
    fn ask_again(&mut self) {
        self.started = None;
        self.running = None;
    }
}

/// Tells requests apart.
type Ticket = u64;

#[derive(Default)]
struct Activity {
    live: HashMap<CheckId, Live>,
    /// Hosts that refused to connect without the user: they are not tried
    /// again before the user connects, or the server could ban this computer.
    waiting: HashSet<String>,
    last_ticket: Ticket,
}

pub struct Checks {
    file: JsonFile<Vec<Check>>,
    workspace: Arc<Workspace>,
    observer: Arc<dyn Observer>,
    certificates: Certificates,
    activity: Mutex<Activity>,
    wake: Notify,
}

impl Checks {
    pub fn new(data: &Path, workspace: Arc<Workspace>, observer: Arc<dyn Observer>) -> Self {
        Self {
            file: JsonFile::new(data.join("checks.json")),
            workspace,
            observer,
            certificates: Certificates::open(data),
            activity: Mutex::default(),
            wake: Notify::new(),
        }
    }

    pub fn list(&self) -> Result<Vec<Status>> {
        let (checks, now) = (self.file.read()?, Timestamp::now());
        let activity = self.activity();
        Ok(checks
            .into_iter()
            .map(|check| {
                let live = activity.live.get(&check.id);
                let certificate = live.and_then(|live| live.certificate);
                let state = match live.and_then(|live| live.state) {
                    _ if !check.enabled => State::Paused,
                    Some(state) => state,
                    None => State::Pending,
                };
                Status {
                    state,
                    problem: live.and_then(|live| live.problem.clone()),
                    code: live.and_then(|live| live.code),
                    millis: live.and_then(|live| live.millis),
                    history: live
                        .map_or_else(Vec::new, |live| live.history.iter().copied().collect()),
                    certificate,
                    ending: certificate.and_then(|expires| Ending::of(expires, now)),
                    checked: live.and_then(|live| live.checked),
                    check,
                }
            })
            .collect())
    }

    /// Adds a check, or replaces the one with the same identifier, and asks
    /// right away.
    pub fn save(&self, mut check: Check) -> Result<CheckId> {
        Address::parse(&check.url)?;
        check.url = check.url.trim().to_owned();
        check.name = check.name.trim().to_owned();
        check.containing = check.containing.trim().to_owned();
        check.from = check
            .from
            .map(|alias| alias.trim().to_owned())
            .filter(|alias| !alias.is_empty());
        check.every = check.every.clamp(MIN_INTERVAL, MAX_INTERVAL);
        if check
            .expect
            .is_some_and(|code| !(100..=599).contains(&code))
        {
            return Err(Error::Check("A status code is between 100 and 599".into()));
        }
        let (id, same) = self.file.update(|list| {
            let mut same = false;
            match list.iter_mut().find(|known| known.id == check.id) {
                Some(known) => {
                    same = known.asks_the_same(&check) && known.enabled == check.enabled;
                    *known = check.clone();
                }
                None => {
                    check.id = 1 + list.iter().map(|known| known.id).max().unwrap_or(0);
                    list.push(check.clone());
                }
            }
            Ok((check.id, same))
        })?;
        {
            let mut activity = self.activity();
            if !same {
                // What it found before may not be true of the new address.
                activity.live.remove(&id);
            } else if let Some(live) = activity.live.get_mut(&id) {
                live.ask_again();
            }
        }
        self.announce();
        Ok(id)
    }

    pub fn delete(&self, id: CheckId) -> Result<()> {
        self.file.update(|list| {
            list.retain(|known| known.id != id);
            Ok(())
        })?;
        self.activity().live.remove(&id);
        // Its number may be given to another check.
        self.certificates.forget(id);
        self.announce();
        Ok(())
    }

    /// Pauses or resumes a check.
    pub fn enable(&self, id: CheckId, enabled: bool) -> Result<()> {
        self.file.update(|list| {
            if let Some(known) = list.iter_mut().find(|known| known.id == id) {
                known.enabled = enabled;
            }
            Ok(())
        })?;
        if let Some(live) = self.activity().live.get_mut(&id) {
            live.ask_again();
            live.streak = Streak::default();
        }
        self.announce();
        Ok(())
    }

    /// Asks now, with the user around to answer questions.
    pub async fn run_now(&self, id: CheckId) -> Result<()> {
        let check = self
            .file
            .read()?
            .into_iter()
            .find(|known| known.id == id)
            .ok_or_else(|| Error::Check("This check does not exist any more".into()))?;
        if let Some(alias) = &check.from {
            self.activity().waiting.remove(alias);
        }
        if let Some(ticket) = self.begin(id) {
            self.run(&check, ticket, Attendance::Attended).await;
        }
        Ok(())
    }

    pub fn has_enabled(&self) -> bool {
        self.file
            .read()
            .is_ok_and(|list| list.iter().any(|known| known.enabled))
    }

    /// Asks every check when it is due, forever.
    pub async fn follow(self: Arc<Self>) {
        loop {
            let wait = match self.file.read() {
                Ok(checks) => {
                    let mut wait = RELOAD;
                    for check in checks.into_iter().filter(|check| check.enabled) {
                        match self.due_in(&check) {
                            Some(left) => wait = wait.min(left),
                            None => {
                                if let Some(ticket) = self.begin(check.id) {
                                    let checks = self.clone();
                                    tokio::spawn(async move {
                                        checks.run(&check, ticket, Attendance::Unattended).await;
                                    });
                                }
                            }
                        }
                    }
                    wait
                }
                Err(error) => {
                    tracing::warn!("checks are on hold: {error}");
                    RELOAD
                }
            };
            let _ = timeout(wait, self.wake.notified()).await;
        }
    }

    /// How long until a check is due, or nothing if it is due now.
    fn due_in(&self, check: &Check) -> Option<Duration> {
        let activity = self.activity();
        let live = activity.live.get(&check.id)?;
        if live.running.is_some() {
            return Some(RELOAD);
        }
        let started = live.started?;
        let every = Duration::from_secs(check.every.into());
        every
            .checked_sub(started.elapsed())
            .filter(|left| !left.is_zero())
    }

    /// Marks a check as running, unless it already was.
    fn begin(&self, id: CheckId) -> Option<Ticket> {
        let mut activity = self.activity();
        let ticket = activity.last_ticket + 1;
        let live = activity.live.entry(id).or_default();
        if live.running.is_some() {
            return None;
        }
        live.running = Some(ticket);
        live.started = Some(Instant::now());
        activity.last_ticket = ticket;
        Some(ticket)
    }

    async fn run(&self, check: &Check, ticket: Ticket, attendance: Attendance) {
        let outcome = self.ask(check, attendance).await;
        let now = Timestamp::now();
        let mut alerts = Vec::new();
        {
            let mut activity = self.activity();
            let live = activity.live.get_mut(&check.id);
            let Some(live) = live.filter(|live| live.running == Some(ticket)) else {
                // It was changed, paused or deleted in the meantime.
                return;
            };
            live.running = None;
            live.checked = Some(now);
            let state = match outcome {
                Outcome::Waiting(problem) => {
                    live.problem = Some(problem);
                    State::Waiting
                }
                Outcome::Blocked(problem) => {
                    live.problem = Some(problem);
                    State::Blocked
                }
                Outcome::Probed(Probe {
                    answer,
                    certificate,
                }) => {
                    if let Some(expires) = certificate {
                        live.certificate = Some(expires);
                        if !check.is_silent()
                            && let Some(days) = self.certificates.look_at(check.id, expires, now)
                        {
                            alerts.push(Alert::Certificate {
                                check: check.label().to_owned(),
                                days,
                            });
                        }
                    }
                    let (state, problem) = judge(check, &answer);
                    live.problem = problem;
                    live.code = answer.as_ref().ok().map(|answer| answer.code);
                    live.millis = answer.as_ref().ok().map(|answer| answer.millis);
                    if live.history.len() == HISTORY {
                        live.history.pop_front();
                    }
                    live.history
                        .push_back(answer.ok().map(|answer| answer.millis));
                    state
                }
            };
            live.state = Some(state);
            let check_name = || check.label().to_owned();
            match live.streak.record(state, check.is_silent()) {
                Some(Turn::Down) => alerts.push(Alert::Down {
                    check: check_name(),
                    reason: live.problem.clone().unwrap_or_default(),
                }),
                Some(Turn::Up) => alerts.push(Alert::Up {
                    check: check_name(),
                    answer: match (live.code, live.millis) {
                        (Some(code), Some(millis)) => format!("{code} · {millis} ms"),
                        _ => String::new(),
                    },
                }),
                None => {}
            }
        }
        self.observer.changed();
        for alert in alerts {
            self.observer.alert(alert);
        }
    }

    async fn ask(&self, check: &Check, attendance: Attendance) -> Outcome {
        let address = match Address::parse(&check.url) {
            Ok(address) => address,
            Err(error) => return Outcome::failed(error),
        };
        let started = Instant::now();
        let Some(alias) = &check.from else {
            let connecting = TcpStream::connect((address.host.as_str(), address.port));
            return match timeout(TIMEOUT, connecting).await {
                Ok(Ok(stream)) => self.probe(stream, &address, started).await,
                Ok(Err(error)) => Outcome::failed(Error::Check(format!(
                    "Nothing answers on {}:{} ({error})",
                    address.host, address.port
                ))),
                Err(_) => Outcome::failed(no_answer()),
            };
        };
        let link = match self.workspace.connected(alias).await {
            Ok(link) => {
                self.activity().waiting.remove(alias);
                link
            }
            Err(_) if self.activity().waiting.contains(alias) => {
                return Outcome::Waiting(format!("Open a shell on {alias} to check from it"));
            }
            Err(_) => match self.workspace.link(alias, attendance).await {
                Ok(link) => link,
                Err(error) if error.needs_user() => {
                    self.activity().waiting.insert(alias.clone());
                    return Outcome::Waiting(format!("Open a shell on {alias} to check from it"));
                }
                Err(error) => return Outcome::failed(error),
            },
        };
        let opening = link.connection.open_stream(&address.host, address.port);
        match timeout(TIMEOUT, opening).await {
            Ok(Ok(stream)) => self.probe(stream, &address, started).await,
            Ok(Err(error @ Error::TunnelsForbidden)) => Outcome::Blocked(error.to_string()),
            Ok(Err(error)) => Outcome::failed(error),
            Err(_) => Outcome::failed(no_answer()),
        }
    }

    async fn probe<S>(&self, stream: S, address: &Address, started: Instant) -> Outcome
    where
        S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send,
    {
        let left = TIMEOUT.saturating_sub(started.elapsed());
        match timeout(left, probe(stream, address, started)).await {
            Ok(probe) => Outcome::Probed(probe),
            Err(_) => Outcome::failed(no_answer()),
        }
    }

    fn announce(&self) {
        self.wake.notify_one();
        self.observer.changed();
    }

    fn activity(&self) -> MutexGuard<'_, Activity> {
        self.activity.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

enum Outcome {
    Probed(Probe),
    Waiting(String),
    Blocked(String),
}

impl Outcome {
    fn failed(error: Error) -> Self {
        Self::Probed(Probe {
            answer: Err(error),
            certificate: None,
        })
    }
}

fn no_answer() -> Error {
    Error::Check(format!("No answer within {} seconds", TIMEOUT.as_secs()))
}

/// Whether an answer is the one expected, and why not.
fn judge(check: &Check, answer: &Result<Answer>) -> (State, Option<String>) {
    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => return (State::Down, Some(error.to_string())),
    };
    let code = answer.code;
    let problem = match check.expect {
        Some(expected) if code != expected => {
            Some(format!("Answered {code} instead of {expected}"))
        }
        None if code >= 400 => Some(format!("Answered {code}")),
        _ if !check.containing.is_empty() && !answer.body.contains(&check.containing) => Some(
            format!("The answer does not contain “{}”", check.containing),
        ),
        _ => None,
    };
    match problem {
        Some(problem) => (State::Down, Some(problem)),
        None => (State::Up, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(expect: Option<u16>, containing: &str) -> Check {
        Check {
            id: 1,
            name: String::new(),
            url: "http://localhost/health".into(),
            from: None,
            expect,
            containing: containing.into(),
            every: 60,
            enabled: true,
            notify: true,
        }
    }

    #[test]
    fn checks_of_an_earlier_version_notify() {
        let saved = r#"[{
            "id": 3, "name": "", "url": "https://shop.example.com/", "from": null,
            "expect": null, "containing": "", "every": 60, "enabled": true
        }]"#;
        let checks: Vec<Check> = serde_json::from_str(saved).unwrap();
        assert!(checks[0].notify && !checks[0].is_silent());
    }

    #[test]
    fn names_checks_after_their_address_unless_told_otherwise() {
        let mut check = check(None, "");
        assert_eq!(check.label(), "localhost/health");
        check.url = "https://shop.example.com/".into();
        assert_eq!(check.label(), "shop.example.com");
        check.name = " Shop ".into();
        assert_eq!(check.label(), "Shop");
    }

    fn answer(code: u16, body: &str) -> Result<Answer> {
        Ok(Answer {
            code,
            body: body.into(),
            millis: 12,
        })
    }

    #[test]
    fn judges_answers() {
        let up = (State::Up, None);
        assert_eq!(judge(&check(None, ""), &answer(301, "")), up);
        assert_eq!(
            judge(&check(None, ""), &answer(503, "")),
            (State::Down, Some("Answered 503".into()))
        );
        assert_eq!(
            judge(&check(Some(200), ""), &answer(204, "")),
            (State::Down, Some("Answered 204 instead of 200".into()))
        );
        assert_eq!(judge(&check(Some(401), ""), &answer(401, "")), up);
        assert_eq!(
            judge(&check(None, "ok"), &answer(200, r#"{"status":"ok"}"#)),
            up
        );
        assert_eq!(
            judge(&check(None, "ok"), &answer(200, "fine")).0,
            State::Down
        );
        let failed = Err(Error::Check("No answer within 10 seconds".into()));
        assert_eq!(
            judge(&check(None, ""), &failed),
            (State::Down, Some("No answer within 10 seconds".into()))
        );
    }
}
