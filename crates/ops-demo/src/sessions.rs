//! The SSH sessions of a demo host, some of them forgotten long ago.

use std::{
    fmt::Write,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::docker::Reply;

const TICKS: u64 = 100;
/// Seconds the host seems to have been running.
const UPTIME: u64 = 9_000_000;
const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
/// The process every client is told to be connected through.
const OWN: u32 = 5200;

struct Fixture {
    process: u32,
    age: u64,
    title: &'static str,
    address: &'static str,
    /// What runs in it, as the host tells it, and for how long it was not used.
    programs: &'static [(&'static str, Option<u64>)],
    /// Whether it is ours to close.
    closable: bool,
    /// Whether it ignores a polite request to end.
    stubborn: bool,
}

const FIXTURES: [Fixture; 7] = [
    Fixture {
        process: 1180,
        age: 94 * DAY,
        title: "deploy@pts/0",
        address: "198.51.100.23",
        programs: &[("bash", Some(93 * DAY))],
        closable: true,
        stubborn: false,
    },
    Fixture {
        process: 1764,
        age: 41 * DAY,
        title: "deploy@pts/1",
        address: "198.51.100.23",
        programs: &[("less", Some(41 * DAY))],
        closable: true,
        stubborn: true,
    },
    Fixture {
        process: 2075,
        age: 12 * DAY,
        title: "ana@pts/2",
        address: "203.0.113.88",
        programs: &[("vim", Some(5 * HOUR))],
        closable: false,
        stubborn: false,
    },
    Fixture {
        process: 2410,
        age: 3 * DAY,
        title: "deploy@notty",
        address: "",
        programs: &[("F", None)],
        closable: true,
        stubborn: false,
    },
    Fixture {
        process: 3902,
        age: 26 * HOUR,
        title: "deploy",
        address: "",
        programs: &[],
        closable: true,
        stubborn: false,
    },
    Fixture {
        process: 4821,
        age: 35 * MINUTE,
        title: "deploy@notty",
        address: "192.0.2.14",
        programs: &[("rsync", None)],
        closable: true,
        stubborn: false,
    },
    Fixture {
        process: OWN,
        age: 4 * MINUTE,
        title: "deploy@pts/3",
        address: "192.0.2.7",
        programs: &[("bash", Some(8))],
        closable: true,
        stubborn: false,
    },
];

impl Fixture {
    fn started(&self) -> u64 {
        (UPTIME - self.age) * TICKS
    }
}

/// Forgets the sessions that were closed.
#[derive(Default)]
pub struct Sessions {
    closed: Vec<u32>,
}

impl Sessions {
    pub fn answer(&mut self, command: &str) -> Option<Reply> {
        if !command.contains("sshd-session") {
            return None;
        }
        let text = match command.split_once("w=\"") {
            Some((_, rest)) => {
                let (targets, rest) = rest.split_once('"')?;
                self.close(targets, rest.trim_start().starts_with("k=KILL"))
            }
            None => self.list(),
        };
        Some(Reply::Text { text, status: 0 })
    }

    fn open(&self) -> impl Iterator<Item = &'static Fixture> {
        FIXTURES
            .iter()
            .filter(|fixture| !self.closed.contains(&fixture.process))
    }

    fn list(&self) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let mut text = format!("L {UPTIME} {TICKS} {now}\nO {OWN}\nK\n");
        for fixture in self.open() {
            let process = fixture.process;
            let (started, may) = (fixture.started(), u8::from(fixture.closable));
            let _ = writeln!(text, "S {process} {started} {may} {}", fixture.title);
            if !fixture.address.is_empty() {
                let _ = writeln!(text, "A {process} {}", fixture.address);
            }
            for (name, idle) in fixture.programs {
                let _ = match (*name, idle) {
                    ("F", _) => writeln!(text, "C {process} F"),
                    (_, Some(idle)) => writeln!(text, "C {process} T {} {name}", now - idle),
                    (_, None) => writeln!(text, "C {process} X {name}"),
                };
            }
        }
        text
    }

    fn close(&mut self, targets: &str, force: bool) -> String {
        let targets: Vec<(u32, u64)> = targets
            .split(' ')
            .filter_map(|target| {
                let (process, started) = target.split_once(':')?;
                Some((process.parse().ok()?, started.parse().ok()?))
            })
            .collect();
        if targets.iter().any(|(process, _)| *process == OWN) {
            return "own\n".into();
        }
        let mut text = String::new();
        for (process, started) in targets {
            let found = self
                .open()
                .find(|fixture| fixture.process == process && fixture.started() == started);
            let fate = match found {
                None => "gone",
                Some(fixture) if !fixture.closable => "denied",
                Some(fixture) if fixture.stubborn && !force => "stayed",
                Some(_) => {
                    self.closed.push(process);
                    "closed"
                }
            };
            let _ = writeln!(text, "{process} {fate}");
        }
        text
    }
}
