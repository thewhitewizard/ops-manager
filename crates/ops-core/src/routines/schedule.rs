//! When a routine runs, in the time zone of this computer.

use jiff::{SignedDuration, ToSpan, ZonedDateTime, civil};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

const MINUTES_IN_A_DAY: u32 = 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Schedule {
    /// At a steady pace, counted from the start of the previous run.
    Every { minutes: u32 },
    /// At a time of the day, on some days of the week (1 is Monday).
    Days { at: civil::Time, days: Vec<i8> },
}

impl Schedule {
    pub(crate) fn check(&self) -> Result<()> {
        match self {
            Self::Every { minutes } if !(1..=MINUTES_IN_A_DAY).contains(minutes) => {
                Err(Error::InvalidSchedule("between 1 minute and 1 day"))
            }
            Self::Days { days, .. } if days.is_empty() => {
                Err(Error::InvalidSchedule("on at least one day"))
            }
            Self::Days { days, .. } if days.iter().any(|day| !(1..=7).contains(day)) => {
                Err(Error::InvalidSchedule("on days numbered from 1 to 7"))
            }
            _ => Ok(()),
        }
    }

    /// The first occurrence after a moment.
    pub(crate) fn next(&self, after: &ZonedDateTime) -> Option<ZonedDateTime> {
        match self {
            Self::Every { minutes } => after
                .checked_add(SignedDuration::from_mins(i64::from(*minutes)))
                .ok(),
            // A week and a day, as today's occurrence may be over.
            Self::Days { at, days } => (0..=7).find_map(|offset| {
                let date = after.date().checked_add(offset.days()).ok()?;
                let chosen = days.contains(&date.weekday().to_monday_one_offset());
                let moment = date
                    .to_datetime(*at)
                    .to_zoned_datetime(after.time_zone().clone())
                    .ok()?;
                (chosen && moment > *after).then_some(moment)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(schedule: &Schedule, after: &str) -> String {
        let after: ZonedDateTime = format!("{after}[Europe/Paris]").parse().unwrap();
        schedule.next(&after).unwrap().datetime().to_string()
    }

    fn days(at: &str, days: &[i8]) -> Schedule {
        Schedule::Days {
            at: at.parse().unwrap(),
            days: days.to_vec(),
        }
    }

    #[test]
    fn picks_the_next_chosen_day() {
        let every_day = days("08:00", &[1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(next(&every_day, "2026-12-13T07:59"), "2026-12-13T08:00:00");
        assert_eq!(next(&every_day, "2026-12-13T08:00"), "2026-12-14T08:00:00");
        // 2026-12-14 is a Monday.
        let mondays = days("08:00", &[1]);
        assert_eq!(next(&mondays, "2026-12-14T09:00"), "2026-12-21T08:00:00");
    }

    #[test]
    fn keeps_the_wall_clock_time_when_clocks_change() {
        let nights = days("03:30", &[1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(next(&nights, "2026-10-24T12:00"), "2026-10-25T03:30:00");
        // 02:30 does not exist on 2026-03-29: it runs right after the gap.
        let skipped = days("02:30", &[7]);
        assert_eq!(next(&skipped, "2026-03-28T12:00"), "2026-03-29T03:30:00");
    }

    #[test]
    fn repeats_from_the_last_run() {
        let schedule = Schedule::Every { minutes: 90 };
        assert_eq!(next(&schedule, "2026-12-13T23:00"), "2026-12-14T00:30:00");
    }

    #[test]
    fn refuses_schedules_that_never_or_always_run() {
        assert!(Schedule::Every { minutes: 0 }.check().is_err());
        assert!(days("08:00", &[]).check().is_err());
        assert!(days("08:00", &[8]).check().is_err());
        assert!(days("08:00", &[7]).check().is_ok());
    }

    #[test]
    fn reads_what_the_interface_sends() {
        let json = r#"{"type":"days","at":"08:00","days":[1,5]}"#;
        assert_eq!(
            serde_json::from_str::<Schedule>(json).unwrap(),
            days("08:00", &[1, 5])
        );
    }
}
