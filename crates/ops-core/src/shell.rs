//! Interactive programs running in a remote pseudo-terminal.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use futures_util::FutureExt;
use russh::{Channel, ChannelMsg, ChannelReadHalf, ChannelWriteHalf, client::Msg};
use serde::Serialize;
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

use crate::Result;

const TERM: &str = "xterm-256color";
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
    /// The remote program ended.
    Finished { code: Option<u32> },
    /// The connection went away under it.
    Lost,
}

/// Receives what a shell prints. Called from a single task, in order.
pub trait Screen: Send + 'static {
    fn output(&mut self, bytes: Vec<u8>);
    fn exited(&mut self, exit: Exit);
}

enum Input {
    Bytes(Vec<u8>),
    Resize(Size),
}

/// Handle to a running shell. Dropping it ends the remote program.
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
        let (input, queue) = mpsc::unbounded_channel();
        let flow = Arc::new(Flow::default());
        let closed = CancellationToken::new();
        tokio::spawn(pump_input(writer, queue, closed.clone()));
        tokio::spawn(pump_output(reader, screen, flow.clone(), closed.clone()));
        Ok(Self {
            input,
            flow,
            closed,
        })
    }

    pub fn write(&self, bytes: Vec<u8>) {
        let _ = self.input.send(Input::Bytes(bytes));
    }

    pub fn resize(&self, size: Size) {
        let _ = self.input.send(Input::Resize(size));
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
    mut reader: ChannelReadHalf,
    mut screen: impl Screen,
    flow: Arc<Flow>,
    closed: CancellationToken,
) {
    let mut exit = Exit::Lost;
    loop {
        let first = tokio::select! {
            message = reader.wait() => message,
            () = closed.cancelled() => return,
        };
        let (batch, ended) = collect(&mut reader, first, &mut exit);
        if !batch.is_empty() {
            flow.delivered(batch.len());
            screen.output(batch);
        }
        if ended {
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

/// Merges `first` with everything already waiting, without blocking. Returns
/// the output gathered and whether the channel is gone.
fn collect(
    reader: &mut ChannelReadHalf,
    first: Option<ChannelMsg>,
    exit: &mut Exit,
) -> (Vec<u8>, bool) {
    let mut batch = Vec::new();
    let mut next = first;
    loop {
        match next {
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                batch.extend_from_slice(&data);
            }
            Some(ChannelMsg::ExitStatus { exit_status }) => {
                *exit = Exit::Finished {
                    code: Some(exit_status),
                };
            }
            Some(ChannelMsg::Eof | ChannelMsg::Close | ChannelMsg::ExitSignal { .. })
                if *exit == Exit::Lost =>
            {
                *exit = Exit::Finished { code: None };
            }
            Some(_) => {}
            None => return (batch, true),
        }
        if batch.len() >= BATCH_BYTES {
            return (batch, false);
        }
        match reader.wait().now_or_never() {
            Some(message) => next = message,
            None => return (batch, false),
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
