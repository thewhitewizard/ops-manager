//! When a check deserves a notification.

use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{CheckId, State};
use crate::alerts::Told;

/// Failures in a row before the user is told: one may be a hiccup.
const FAILURES: u32 = 2;
/// A certificate that ends sooner deserves a look.
const WARNING_DAYS: i64 = 21;
/// A certificate that ends sooner needs renewing now.
const ALERT_DAYS: i64 = 7;
const DAY_SECONDS: i64 = 24 * 60 * 60;

/// How close a certificate is to its end, for notifications and for the
/// interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ending {
    Soon,
    /// Or it has expired already.
    Now,
}

impl Ending {
    pub(super) fn of(certificate: Timestamp, now: Timestamp) -> Option<Self> {
        match days_left(certificate, now) {
            ..ALERT_DAYS => Some(Self::Now),
            ALERT_DAYS..WARNING_DAYS => Some(Self::Soon),
            _ => None,
        }
    }
}

/// Whole days before a certificate ends, negative once it has.
fn days_left(certificate: Timestamp, now: Timestamp) -> i64 {
    (certificate.as_second() - now.as_second()).div_euclid(DAY_SECONDS)
}

/// What the user should be told about a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Turn {
    Down,
    Up,
}

/// The failures of a check, and whether the user was told.
#[derive(Debug, Default)]
pub(super) struct Streak {
    failures: u32,
    told: bool,
}

impl Streak {
    /// Takes the outcome of a request into account, and says what to tell.
    /// Nobody is told about a silent check.
    pub fn record(&mut self, state: State, silent: bool) -> Option<Turn> {
        match state {
            State::Down => {
                self.failures = self.failures.saturating_add(1);
                if silent || self.told || self.failures < FAILURES {
                    return None;
                }
                self.told = true;
                Some(Turn::Down)
            }
            State::Up => {
                self.failures = 0;
                (std::mem::take(&mut self.told) && !silent).then_some(Turn::Up)
            }
            // The service was not asked: that says nothing about it.
            State::Pending | State::Waiting | State::Blocked | State::Paused => {
                self.failures = 0;
                None
            }
        }
    }
}

/// A certificate the user was told about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Known {
    check: CheckId,
    /// Tells a certificate from the one that replaces it.
    expires: Timestamp,
    ending: Ending,
}

/// The certificates the user was told about, in `certificates.json`.
pub(super) struct Certificates(Told<Vec<Known>>);

impl Certificates {
    pub fn open(data: &Path) -> Self {
        Self(Told::open(data.join("certificates.json")))
    }

    /// The days left on a certificate, when the user should be told.
    pub fn look_at(&self, check: CheckId, expires: Timestamp, now: Timestamp) -> Option<i64> {
        let ending = Ending::of(expires, now)?;
        self.0.update(|list| {
            let known = list
                .iter_mut()
                .find(|known| known.check == check && known.expires == expires);
            match known {
                Some(known) if known.ending >= ending => return None,
                Some(known) => known.ending = ending,
                None => {
                    // Servers behind one address may have different ones for a
                    // while: those still valid are not forgotten.
                    list.retain(|known| known.check != check || known.expires > now);
                    list.push(Known {
                        check,
                        expires,
                        ending,
                    });
                }
            }
            Some(days_left(expires, now))
        })
    }

    pub fn forget(&self, check: CheckId) {
        self.0
            .update(|list| list.retain(|known| known.check != check));
    }
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan;

    use super::*;

    fn now() -> Timestamp {
        "2026-12-15T12:00:00Z".parse().unwrap()
    }

    /// With an hour to spare.
    fn in_days(days: i64) -> Timestamp {
        now() + (days * 24 + 1).hours()
    }

    #[test]
    fn tells_about_two_failures_in_a_row_once() {
        let mut streak = Streak::default();
        assert_eq!(streak.record(State::Down, false), None);
        assert_eq!(streak.record(State::Up, false), None, "it was not told");
        assert_eq!(streak.record(State::Down, false), None);
        assert_eq!(streak.record(State::Down, false), Some(Turn::Down));
        assert_eq!(streak.record(State::Down, false), None);
        assert_eq!(streak.record(State::Up, false), Some(Turn::Up));
        assert_eq!(streak.record(State::Up, false), None);
    }

    #[test]
    fn what_was_not_asked_is_not_a_failure() {
        for state in [State::Waiting, State::Blocked] {
            let mut streak = Streak::default();
            for _ in 0..3 {
                assert_eq!(streak.record(state, false), None);
            }
            streak.record(State::Down, false);
            streak.record(state, false);
            assert_eq!(streak.record(State::Down, false), None, "not in a row");
            assert_eq!(streak.record(State::Down, false), Some(Turn::Down));
            streak.record(state, false);
            assert_eq!(streak.record(State::Down, false), None, "already told");
            assert_eq!(streak.record(State::Down, false), None, "already told");
            assert_eq!(streak.record(State::Up, false), Some(Turn::Up));
        }
    }

    #[test]
    fn a_silent_check_says_nothing() {
        let mut streak = Streak::default();
        for state in [State::Down, State::Down, State::Down, State::Up] {
            assert_eq!(streak.record(state, true), None);
        }
        streak.record(State::Down, false);
        streak.record(State::Down, false);
        assert_eq!(streak.record(State::Up, true), None);
        assert_eq!(streak.record(State::Up, false), None, "that is over");
    }

    #[test]
    fn certificates_end_in_two_steps() {
        let ending = |days| Ending::of(in_days(days), now());
        assert_eq!(ending(21), None);
        assert_eq!(ending(20), Some(Ending::Soon));
        assert_eq!(ending(7), Some(Ending::Soon));
        assert_eq!(ending(6), Some(Ending::Now));
        assert_eq!(ending(-3), Some(Ending::Now));
        assert_eq!(days_left(now() - 1.hours(), now()), -1);
    }

    #[test]
    fn tells_about_a_certificate_once_for_each_step_even_after_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let expires = in_days(30);
        let on_day = |certificates: &Certificates, day: i64| {
            certificates.look_at(1, expires, now() + (day * 24).hours())
        };
        let certificates = Certificates::open(directory.path());
        assert_eq!(on_day(&certificates, 0), None);
        assert_eq!(on_day(&certificates, 10), Some(20));
        assert_eq!(on_day(&certificates, 11), None);

        let certificates = Certificates::open(directory.path());
        assert_eq!(on_day(&certificates, 12), None);
        assert_eq!(on_day(&certificates, 24), Some(6));

        let certificates = Certificates::open(directory.path());
        assert_eq!(on_day(&certificates, 25), None);
        assert_eq!(on_day(&certificates, 31), None);
    }

    #[test]
    fn tells_about_each_certificate() {
        let directory = tempfile::tempdir().unwrap();
        let certificates = Certificates::open(directory.path());
        let told = |check, days| certificates.look_at(check, in_days(days), now());
        assert_eq!(told(1, 5), Some(5));
        assert_eq!(told(2, 5), Some(5), "another check");
        assert_eq!(told(1, 15), Some(15), "the next certificate");
        assert_eq!(told(1, 5), None, "both served in turn");
        certificates.forget(2);
        assert_eq!(told(2, 5), Some(5), "a new check with its number");
        assert_eq!(told(1, 5), None);
    }
}
