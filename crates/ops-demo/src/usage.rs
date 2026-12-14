//! The processor and memory of a demo host.

use std::{fmt::Write, sync::OnceLock, time::Instant};

use crate::docker::Reply;

const CORES: u64 = 4;
/// How long the host seems to have been running, in hundredths of a second.
const UPTIME: u64 = 300_000_000;
const MEMORY_KIB: u64 = 8_161_248;
const SWAP_KIB: u64 = 2_097_148;

/// How busy a host is, and how much of its memory is taken, in percent.
fn figures(name: &str) -> (u64, u64) {
    match name {
        "pi-garage" => (91, 86),
        "bookshop-staging" => (6, 38),
        _ => (23, 64),
    }
}

pub fn answer(command: &str, name: &str) -> Option<Reply> {
    static START: OnceLock<Instant> = OnceLock::new();
    if !command.contains("/proc/meminfo") {
        return None;
    }
    let (busy, taken) = figures(name);
    let ran = u64::try_from(START.get_or_init(Instant::now).elapsed().as_millis()).ok()? / 10;
    // It did little until now: an average since the start would be wrong.
    let used = UPTIME / 50 + ran * busy / 100;
    let idle = UPTIME + ran - used;
    let mut text = format!("cpu  {} 0 0 {} 0 0 0 0 0 0\n", used * CORES, idle * CORES);
    for core in 0..CORES {
        let _ = writeln!(text, "cpu{core} {used} 0 0 {idle} 0 0 0 0 0 0");
    }
    let available = MEMORY_KIB * (100 - taken) / 100;
    let _ = write!(
        text,
        "MemTotal: {MEMORY_KIB} kB\nMemFree: 201344 kB\nMemAvailable: {available} kB\n\
         SwapTotal: {SWAP_KIB} kB\nSwapFree: {} kB\n0.{busy:02} 0.30 0.25 1/512 4242\n",
        SWAP_KIB - 215_040,
    );
    Some(Reply::Text { text, status: 0 })
}
