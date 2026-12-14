//! Runs a command on several hosts at once, for the user to compare what they
//! answer.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Instant,
};

use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::{Attendance, Result, Workspace, excerpt::Excerpt};

/// What is kept of a long output: its start, and more of its end.
const HEAD_BYTES: usize = 64 * 1024;
const TAIL_BYTES: usize = 192 * 1024;

/// Chosen by the caller, to stop what it started.
pub type BroadcastId = u32;

/// What a command printed on one host and how it ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    pub output: String,
    /// Whether the middle of the output was left out.
    pub cut: bool,
    /// `None` when the user stopped waiting for it.
    pub status: Option<u32>,
    pub seconds: f64,
}

/// The commands that are running.
#[derive(Default)]
pub struct Broadcasts(Mutex<HashMap<BroadcastId, CancellationToken>>);

impl Broadcasts {
    /// Runs a command on one host, connecting if needed. Hosts are independent:
    /// the caller asks for each one, under the same identifier.
    pub async fn run(
        &self,
        workspace: &Workspace,
        id: BroadcastId,
        alias: &str,
        script: &str,
    ) -> Result<Answer> {
        let stopped = self.running().entry(id).or_default().clone();
        let clock = Instant::now();
        let mut output = Excerpt::new(HEAD_BYTES, TAIL_BYTES);
        let run = workspace.run(alias, script, Attendance::Attended, |bytes| {
            output.push(bytes);
        });
        let status = tokio::select! {
            biased;
            () = stopped.cancelled() => None,
            status = run => Some(status?),
        };
        Ok(Answer {
            cut: output.is_cut(),
            output: output.finish(),
            status,
            seconds: clock.elapsed().as_secs_f64(),
        })
    }

    /// Stops waiting on every host. What runs without a terminal may go on
    /// there: nothing in SSH tells a program to end.
    pub fn stop(&self, id: BroadcastId) {
        if let Some(running) = self.running().remove(&id) {
            running.cancel();
        }
    }

    pub fn stop_all(&self) {
        for (_, running) in self.running().drain() {
            running.cancel();
        }
    }

    fn running(&self) -> MutexGuard<'_, HashMap<BroadcastId, CancellationToken>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
