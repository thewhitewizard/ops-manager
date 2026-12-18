//! What deserves a desktop notification, and the words for it.
//!
//! Checks and disks raise [`Alert`]s. [`Alerts`] waits a few seconds before
//! it says anything, so that what happens together, as when the computer loses
//! its network, makes one [`Notice`].

use std::{
    mem::{discriminant, take},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde::{Serialize, de::DeserializeOwned};
use tokio::time::sleep;

use crate::{
    disk::{Disk, FullDisks},
    store::JsonFile,
    workspace::lock,
};

/// Alerts raised this long after a first one are told with it.
const GATHERING: Duration = Duration::from_secs(5);
/// How many names a notification gives.
const MAX_NAMES: usize = 5;

/// Something the user should know without looking at the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alert {
    /// A check failed several times in a row.
    Down { check: String, reason: String },
    /// A check whose failure was told works again.
    Up { check: String, answer: String },
    /// A certificate comes to its end; the days are negative once it has.
    Certificate { check: String, days: i64 },
    /// A disk is almost full.
    Disk {
        host: String,
        mount: String,
        percent: u32,
    },
}

/// A notification, ready to be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Shows notifications. Called from any thread.
pub trait Observer: Send + Sync {
    fn notify(&self, notice: &Notice);
}

/// Gathers alerts into notifications.
pub struct Alerts {
    observer: Arc<dyn Observer>,
    gathered: Mutex<Vec<Alert>>,
    disks: FullDisks,
}

impl Alerts {
    pub fn new(data: &Path, observer: Arc<dyn Observer>) -> Self {
        Self {
            observer,
            gathered: Mutex::default(),
            disks: FullDisks::open(data),
        }
    }

    /// Tells the user shortly, along with what else happens until then. Has to
    /// be called within a Tokio runtime.
    pub fn raise(self: &Arc<Self>, alert: Alert) {
        let mut gathered = lock(&self.gathered);
        gathered.push(alert);
        if gathered.len() > 1 {
            return;
        }
        let alerts = self.clone();
        tokio::spawn(async move {
            sleep(GATHERING).await;
            let gathered = take(&mut *lock(&alerts.gathered));
            if let Some(notice) = Notice::of(&gathered) {
                alerts.observer.notify(&notice);
            }
        });
    }

    /// Looks at disks that were just read: nothing is read for it. Has to be
    /// called within a Tokio runtime.
    pub fn disks_read(self: &Arc<Self>, host: &str, disks: &[Disk]) {
        for alert in self.disks.look_at(host, disks) {
            self.raise(alert);
        }
    }
}

impl Notice {
    /// One notification for everything that happened, if anything did.
    fn of(alerts: &[Alert]) -> Option<Self> {
        match alerts {
            [] => return None,
            [alert] => {
                return Some(Self {
                    title: alert.headline(),
                    body: alert.detail(),
                });
            }
            _ => {}
        }
        let mut kinds: Vec<Vec<&Alert>> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for alert in alerts {
            match kinds
                .iter_mut()
                .find(|kind| discriminant(kind[0]) == discriminant(alert))
            {
                Some(kind) => kind.push(alert),
                None => kinds.push(vec![alert]),
            }
            let name = alert.subject();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let title: Vec<_> = kinds
            .iter()
            .map(|kind| match kind.len() {
                1 => kind[0].headline(),
                count => kind[0].headline_for(count),
            })
            .collect();
        let more = names.len().saturating_sub(MAX_NAMES);
        names.truncate(MAX_NAMES);
        let mut body = names.join(", ");
        if more > 0 {
            body.push_str(&format!(" and {more} more"));
        }
        Some(Self {
            title: title.join(", "),
            body,
        })
    }
}

impl Alert {
    fn headline(&self) -> String {
        match self {
            Self::Down { check, .. } => format!("{check} is down"),
            Self::Up { check, .. } => format!("{check} answers again"),
            Self::Certificate { check, days: ..0 } => {
                format!("The certificate of {check} has expired")
            }
            Self::Certificate { check, .. } => format!("The certificate of {check} ends soon"),
            Self::Disk { host, .. } => format!("A disk of {host} is almost full"),
        }
    }

    /// The same for several alerts of this kind.
    fn headline_for(&self, count: usize) -> String {
        match self {
            Self::Down { .. } => format!("{count} checks are down"),
            Self::Up { .. } => format!("{count} checks answer again"),
            Self::Certificate { .. } => format!("{count} certificates need renewing"),
            Self::Disk { .. } => format!("{count} disks are almost full"),
        }
    }

    fn detail(&self) -> String {
        match self {
            Self::Down { reason, .. } => reason.clone(),
            Self::Up { answer, .. } => answer.clone(),
            Self::Certificate { days, .. } => match days {
                ..0 => "Renew it now".into(),
                0 => "It ends today".into(),
                1 => "It ends tomorrow".into(),
                days => format!("It ends in {days} days"),
            },
            Self::Disk { mount, percent, .. } => format!("{mount} is {percent}% full"),
        }
    }

    fn subject(&self) -> String {
        match self {
            Self::Down { check, .. } | Self::Up { check, .. } | Self::Certificate { check, .. } => {
                check.clone()
            }
            Self::Disk { host, mount, .. } => format!("{host}:{mount}"),
        }
    }
}

/// What the user was told, kept in a file so as not to be repeated when the
/// application starts again. Also in memory: a file that cannot be written
/// must not make the same notification come back every minute.
pub(crate) struct Told<T> {
    file: JsonFile<T>,
    known: Mutex<T>,
}

impl<T: Clone + Default + PartialEq + Serialize + DeserializeOwned> Told<T> {
    pub fn open(path: PathBuf) -> Self {
        let file = JsonFile::new(path);
        let known = file.read().unwrap_or_else(|error| {
            tracing::warn!("some notifications may be repeated: {error}");
            T::default()
        });
        Self {
            file,
            known: Mutex::new(known),
        }
    }

    pub fn update<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        let mut known = lock(&self.known);
        let before = known.clone();
        let result = change(&mut known);
        if *known != before {
            let saved = self.file.update(|stored| {
                *stored = known.clone();
                Ok(())
            });
            if let Err(error) = saved {
                tracing::warn!("some notifications may be repeated: {error}");
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use tokio::{sync::mpsc, time::Instant};

    use super::*;

    struct Recorder(mpsc::UnboundedSender<Notice>);

    impl Observer for Recorder {
        fn notify(&self, notice: &Notice) {
            let _ = self.0.send(notice.clone());
        }
    }

    fn down(check: &str) -> Alert {
        Alert::Down {
            check: check.into(),
            reason: "Answered 503".into(),
        }
    }

    fn up(check: &str) -> Alert {
        Alert::Up {
            check: check.into(),
            answer: "200 · 12 ms".into(),
        }
    }

    fn told(alerts: &[Alert]) -> (String, String) {
        let notice = Notice::of(alerts).unwrap();
        (notice.title, notice.body)
    }

    #[test]
    fn one_alert_comes_with_its_reason() {
        assert_eq!(Notice::of(&[]), None);
        let expected = ("API is down".into(), "Answered 503".into());
        assert_eq!(told(&[down("API")]), expected);
        assert_eq!(told(&[up("API")]).0, "API answers again");

        let ending = |days| Alert::Certificate {
            check: "Shop".into(),
            days,
        };
        let (title, body) = told(&[ending(12)]);
        assert_eq!(title, "The certificate of Shop ends soon");
        assert_eq!(body, "It ends in 12 days");
        assert_eq!(told(&[ending(1)]).1, "It ends tomorrow");
        let expired = "The certificate of Shop has expired";
        assert_eq!(told(&[ending(-1)]).0, expired);
    }

    #[test]
    fn several_alerts_make_one_notification() {
        let expected = ("3 checks are down".into(), "API, Shop, Blog".into());
        assert_eq!(told(&[down("API"), down("Shop"), down("Blog")]), expected);
        assert_eq!(
            told(&[down("API"), up("Blog"), down("Shop")]).0,
            "2 checks are down, Blog answers again"
        );
        let many: Vec<_> = (1..=7).map(|index| down(&format!("C{index}"))).collect();
        assert_eq!(told(&many).1, "C1, C2, C3, C4, C5 and 2 more");
    }

    #[tokio::test(start_paused = true)]
    async fn gathers_what_happens_within_a_few_seconds() {
        let directory = tempfile::tempdir().unwrap();
        let (sender, mut notices) = mpsc::unbounded_channel();
        let alerts = Arc::new(Alerts::new(directory.path(), Arc::new(Recorder(sender))));
        let start = Instant::now();
        alerts.raise(down("API"));
        sleep(Duration::from_secs(3)).await;
        alerts.raise(down("Shop"));
        assert_eq!(notices.recv().await.unwrap().title, "2 checks are down");
        assert_eq!(start.elapsed().as_secs(), GATHERING.as_secs());

        alerts.raise(up("API"));
        assert_eq!(notices.recv().await.unwrap().title, "API answers again");
        sleep(Duration::from_secs(60)).await;
        assert!(notices.try_recv().is_err());
    }
}
