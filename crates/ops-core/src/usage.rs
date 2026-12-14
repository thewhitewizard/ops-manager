//! Processor and memory of a Linux host, read from `/proc`.

use serde::Serialize;

use crate::connection::Output;

pub(crate) const READ: &str =
    "grep -hE '^(cpu|Mem|Swap)' /proc/stat /proc/meminfo; cat /proc/loadavg";
const KIB: u64 = 1024;
/// User, nice, system, idle, waiting for a disk, interrupts (2) and stolen.
/// What follows is already counted in the first two.
const TIMES: usize = 8;
const IDLE: [usize; 2] = [3, 4];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Usage {
    pub cores: usize,
    /// Processor time since the host started, all cores together. Only the
    /// difference between two readings tells how busy it is.
    pub busy: u64,
    pub elapsed: u64,
    /// Programs running or waiting to, on average over the last minute.
    pub load: f64,
    pub memory: Space,
    /// Its size is zero when there is none.
    pub swap: Space,
}

/// Sizes in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Space {
    pub size: u64,
    /// What programs can still ask for. Linux keeps files in memory that is
    /// not used, and gives it back: it counts as available, not as free.
    pub available: u64,
}

/// Returns `None` when the host does not tell, as it does not run Linux.
pub(crate) fn read(output: &Output) -> Option<Usage> {
    let lines = || output.stdout.lines();
    let bytes = |name: &str| {
        let value = lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?;
        let value: u64 = value.split_whitespace().next()?.parse().ok()?;
        value.checked_mul(KIB)
    };
    let times: Vec<u64> = lines()
        .find_map(|line| line.strip_prefix("cpu "))?
        .split_whitespace()
        .take(TIMES)
        .map_while(|time| time.parse().ok())
        .collect();
    let elapsed: u64 = times.iter().sum();
    let idle: u64 = IDLE.iter().filter_map(|index| times.get(*index)).sum();
    let is_core = |line: &&str| {
        line.strip_prefix("cpu")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    Some(Usage {
        cores: lines().filter(is_core).count(),
        busy: elapsed - idle,
        elapsed,
        load: lines().last()?.split(' ').next()?.parse().ok()?,
        memory: Space {
            size: bytes("MemTotal")?,
            available: bytes("MemAvailable")?,
        },
        swap: Space {
            size: bytes("SwapTotal").unwrap_or(0),
            available: bytes("SwapFree").unwrap_or(0),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(stdout: &str) -> Output {
        Output {
            status: Some(0),
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    #[test]
    fn counts_what_can_be_given_back_as_available() {
        let usage = read(&output(
            "cpu  100 5 45 800 40 0 6 4 90 0\n\
             cpu0 50 5 20 400 20 0 3 2 45 0\n\
             cpu1 50 0 25 400 20 0 3 2 45 0\n\
             MemTotal:        8000000 kB\n\
             MemFree:          200000 kB\n\
             MemAvailable:    5000000 kB\n\
             SwapCached:            0 kB\n\
             SwapTotal:       2000000 kB\n\
             SwapFree:        1500000 kB\n\
             0.42 0.30 0.25 2/512 12345\n",
        ))
        .unwrap();
        assert_eq!((usage.cores, usage.busy, usage.elapsed), (2, 160, 1000));
        assert!((usage.load - 0.42).abs() < f64::EPSILON);
        assert_eq!(usage.memory.available, 5_000_000 * KIB);
        assert_eq!(usage.swap.size, 2_000_000 * KIB);
    }

    #[test]
    fn says_nothing_about_other_systems() {
        assert_eq!(read(&output("")), None);
        assert_eq!(read(&output("cpu  1 2 3 4\n0.1 0.1 0.1 1/2 3\n")), None);
    }
}
