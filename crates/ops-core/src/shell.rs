//! Interactive programs running in a pseudo-terminal.

use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use futures_util::FutureExt;
use russh::{Channel, ChannelMsg, ChannelReadHalf, ChannelWriteHalf, client::Msg};
use serde::Serialize;
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

use crate::Result;

pub(crate) const TERM: &str = "xterm-256color";
/// Output already received is merged up to this size before being delivered.
const BATCH_BYTES: usize = 128 * 1024;
/// Delivery pauses while the terminal has this much left to render, which
/// pushes back on the remote program instead of filling memory.
const MAX_UNRENDERED_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Size {
    pub cols: u32,
    pub rows: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Exit {
    /// The program ended.
    Finished { code: Option<u32> },
    /// The connection went away under it.
    Lost,
}

/// Receives what a shell prints. Called from a single task, in order.
pub trait Screen: Send + 'static {
    fn output(&mut self, bytes: Vec<u8>);
    fn exited(&mut self, exit: Exit);
}

/// Where the output of a program comes from.
pub(crate) trait Source: Send + 'static {
    /// Adds what comes next to `batch`. Nothing is lost when the future is
    /// dropped before it is ready.
    fn read(&mut self, batch: &mut Vec<u8>) -> impl Future<Output = Progress> + Send;
}

pub(crate) enum Progress {
    More,
    Exited(Exit),
    /// Nothing will come any more.
    Over,
}

pub(crate) enum Input {
    Bytes(Vec<u8>),
    Resize(Size),
}

/// Handle to a running shell. Dropping it ends the program.
pub(crate) struct Shell {
    input: mpsc::UnboundedSender<Input>,
    flow: Arc<Flow>,
    closed: CancellationToken,
}

impl Shell {
    pub async fn start(
        channel: Channel<Msg>,
        command: Option<&str>,
        size: Size,
        screen: impl Screen,
    ) -> Result<Self> {
        channel
            .request_pty(false, TERM, size.cols, size.rows, 0, 0, &[])
            .await?;
        match command {
            Some(command) => channel.exec(false, command).await?,
            None => channel.request_shell(false).await?,
        }
        let (reader, writer) = channel.split();
        let (shell, input, closed) = Self::attach(reader, screen);
        tokio::spawn(pump_input(writer, input, closed));
        Ok(shell)
    }

    /// Shows the output of a program. Returns what the user types, and a token
    /// cancelled once the shell is closed.
    pub fn attach(
        source: impl Source,
        screen: impl Screen,
    ) -> (Self, mpsc::UnboundedReceiver<Input>, CancellationToken) {
        let (input, queue) = mpsc::unbounded_channel();
        let flow = Arc::new(Flow::default());
        let closed = CancellationToken::new();
        tokio::spawn(pump_output(source, screen, flow.clone(), closed.clone()));
        let shell = Self {
            input,
            flow,
            closed: closed.clone(),
        };
        (shell, queue, closed)
    }

    pub fn write(&self, bytes: Vec<u8>) {
        let _ = self.input.send(Input::Bytes(bytes));
    }

    pub fn resize(&self, size: Size) {
        let _ = self.input.send(Input::Resize(size));
    }

    /// Whether the program ended.
    pub fn is_over(&self) -> bool {
        self.closed.is_cancelled()
    }

    /// Tells the shell that the terminal has rendered `bytes` more bytes.
    pub fn rendered(&self, bytes: usize) {
        self.flow.rendered(bytes);
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.closed.cancel();
    }
}

/// Counts bytes delivered to the terminal but not rendered yet.
#[derive(Default)]
struct Flow {
    unrendered: AtomicUsize,
    progress: Notify,
}

impl Flow {
    fn delivered(&self, bytes: usize) {
        self.unrendered.fetch_add(bytes, Ordering::AcqRel);
    }

    fn rendered(&self, bytes: usize) {
        let _ = self
            .unrendered
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                Some(current.saturating_sub(bytes))
            });
        self.progress.notify_one();
    }

    async fn ready(&self) {
        while self.unrendered.load(Ordering::Acquire) > MAX_UNRENDERED_BYTES {
            self.progress.notified().await;
        }
    }
}

async fn pump_input(
    writer: ChannelWriteHalf<Msg>,
    mut queue: mpsc::UnboundedReceiver<Input>,
    closed: CancellationToken,
) {
    let forward = async {
        while let Some(input) = queue.recv().await {
            let sent = match input {
                Input::Bytes(bytes) => writer.data_bytes(bytes).await,
                Input::Resize(size) => writer.window_change(size.cols, size.rows, 0, 0).await,
            };
            if sent.is_err() {
                break;
            }
        }
    };
    tokio::select! {
        () = forward => {}
        () = closed.cancelled() => {}
    }
    let _ = writer.close().await;
}

async fn pump_output(
    mut source: impl Source,
    mut screen: impl Screen,
    flow: Arc<Flow>,
    closed: CancellationToken,
) {
    let mut exit = Exit::Lost;
    loop {
        let mut batch = Vec::new();
        let first = tokio::select! {
            progress = source.read(&mut batch) => progress,
            () = closed.cancelled() => return,
        };
        let over = collect(&mut source, first, &mut batch, &mut exit);
        if !batch.is_empty() {
            flow.delivered(batch.len());
            screen.output(batch);
        }
        if over {
            screen.exited(exit);
            closed.cancel();
            return;
        }
        tokio::select! {
            () = flow.ready() => {}
            () = closed.cancelled() => return,
        }
    }
}

/// Adds everything already waiting to `batch`, without blocking. Returns
/// whether the output is over.
fn collect(
    source: &mut impl Source,
    first: Progress,
    batch: &mut Vec<u8>,
    exit: &mut Exit,
) -> bool {
    let mut next = first;
    loop {
        match next {
            Progress::More => {}
            // The end of the output says less than the status before it.
            Progress::Exited(Exit::Finished { code: None }) if *exit != Exit::Lost => {}
            Progress::Exited(known) => *exit = known,
            Progress::Over => return true,
        }
        if batch.len() >= BATCH_BYTES {
            return false;
        }
        match source.read(batch).now_or_never() {
            Some(progress) => next = progress,
            None => return false,
        }
    }
}

impl Source for ChannelReadHalf {
    async fn read(&mut self, batch: &mut Vec<u8>) -> Progress {
        match self.wait().await {
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                batch.extend_from_slice(&data);
                Progress::More
            }
            Some(ChannelMsg::ExitStatus { exit_status }) => Progress::Exited(Exit::Finished {
                code: Some(exit_status),
            }),
            Some(ChannelMsg::Eof | ChannelMsg::Close | ChannelMsg::ExitSignal { .. }) => {
                Progress::Exited(Exit::Finished { code: None })
            }
            Some(_) => Progress::More,
            None => Progress::Over,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    #[tokio::test]
    async fn flow_blocks_until_the_terminal_catches_up() {
        let flow = Flow::default();
        flow.delivered(MAX_UNRENDERED_BYTES + 1);
        assert!(
            timeout(Duration::from_millis(20), flow.ready())
                .await
                .is_err()
        );
        flow.rendered(1);
        flow.ready().await;
        flow.rendered(usize::MAX);
        assert_eq!(flow.unrendered.load(Ordering::Acquire), 0);
    }
}
