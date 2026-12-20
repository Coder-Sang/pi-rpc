//! One continuous reader, one serialized writer, ID-correlated command futures.
#![doc = include_str!("../docs/connections.md")]
use crate::{
    ConnectionInfo, Error, PiProtocol, Result,
    protocol::{Command, Event, Response},
    transport::Transport,
};
use serde::de::DeserializeOwned;
use std::{
    marker::PhantomData,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    task::{JoinHandle, JoinSet},
    time::Instant,
};

mod auto;
pub use auto::{AutoConnection, connect_auto};
#[cfg(feature = "bolt_message_id")]
mod bolt_message_id;
mod commands;
mod outbound;
mod runtime;
mod state;
#[cfg(all(test, feature = "pi_1_4"))]
mod tests;

use outbound::WriteMessage;
use runtime::{read_loop, write_loop};
use state::{PendingGuard, Shared};

/// Dialog policy selected before connecting; one-way UI notifications are delivered in both modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiPolicy {
    /// Automatically cancel every dialog, including confirm, while still delivering its event.
    Cancel,
    /// Let the host answer dialogs with [`PiClient::respond_ui`].
    Manual,
}
/// Connection admission, wire budgets and deadlines.
///
/// Capacity limits must be positive and fit Tokio permit counts. They bound serialized
/// records and queues, not total process memory. See the
/// [connection guide](https://github.com/Coder-Sang/pi-rpc/blob/v0.3.2/docs/connections.md#bounds-and-backpressure).
#[derive(Debug, Clone)]
pub struct Config {
    /// Maximum JSON bytes per inbound record, excluding LF/CR. Default: 32 MiB.
    /// None disables the size check; large records still accumulate in memory.
    pub max_inbound_record_bytes: Option<usize>,
    /// Maximum JSON bytes per outbound record, excluding LF. Default: 32 MiB.
    /// None skips wire-size preflight, not resident byte or queue budgets.
    pub max_outbound_record_bytes: Option<usize>,
    /// Maximum admitted commands, including response waits. Default: 128.
    pub max_pending_commands: usize,
    /// Maximum queued writer records. Default: 128.
    pub max_writer_records: usize,
    /// Retained heap bytes in queued and in-flight plans or buffered UI replies.
    /// Fixed writer scratch and transport memory are separate. Default: 64 MiB.
    pub max_writer_resident_bytes: usize,
    /// Maximum queued events in the single-consumer stream. Default: 1,024.
    pub max_event_count: usize,
    /// Sum of queued events' original UTF-8 JSON record bytes, excluding LF/CR.
    /// Default: 128 MiB; decoded representations may occupy more memory.
    pub max_event_bytes: usize,
    /// Default end-to-end command deadline, from preparation to reply: 30 seconds.
    pub command_timeout: Duration,
    /// Deadline for orderly connection close and write draining. Default: five seconds.
    pub close_timeout: Duration,
    /// Extension dialog policy. Default: [`UiPolicy::Cancel`].
    pub ui_policy: UiPolicy,
    /// The caller has verified tracking schema v1 on this exact runtime.
    /// A Pi/Bolt version string alone is not evidence of this capability.
    #[cfg(feature = "bolt_message_id")]
    pub bolt_message_id_v1: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            max_inbound_record_bytes: Some(32 * 1024 * 1024),
            max_outbound_record_bytes: Some(32 * 1024 * 1024),
            max_pending_commands: 128,
            max_writer_records: 128,
            max_writer_resident_bytes: 64 * 1024 * 1024,
            max_event_count: 1024,
            max_event_bytes: 128 * 1024 * 1024,
            command_timeout: Duration::from_secs(30),
            close_timeout: Duration::from_secs(5),
            ui_policy: UiPolicy::Cancel,
            #[cfg(feature = "bolt_message_id")]
            bolt_message_id_v1: false,
        }
    }
}
impl Config {
    pub(crate) fn check_profile<P: PiProtocol>(&self, version: &str) -> Result<()> {
        if !P::matches_version(version) {
            return Err(Error::Version);
        }
        #[cfg(feature = "bolt_message_id")]
        if P::REQUIRES_BOLT_MESSAGE_ID_V1 && !self.bolt_message_id_v1 {
            return Err(Error::MissingCapability("bolt-message-id-v1"));
        }
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        let now = Instant::now();
        if now.checked_add(self.command_timeout).is_none()
            || now.checked_add(self.close_timeout).is_none()
        {
            return Err(Error::Capacity("invalid configuration"));
        }
        if [
            self.max_inbound_record_bytes,
            self.max_outbound_record_bytes,
        ]
        .contains(&Some(0))
        {
            return Err(Error::Capacity("invalid configuration"));
        }
        for n in [
            self.max_pending_commands,
            self.max_writer_records,
            self.max_writer_resident_bytes,
            self.max_event_count,
            self.max_event_bytes,
        ] {
            if n == 0 || n > u32::MAX as usize || n > Semaphore::MAX_PERMITS {
                return Err(Error::Capacity("invalid configuration"));
            }
        }
        Ok(())
    }
}
/// Overrides for a single command submission.
#[derive(Debug, Clone, Copy, Default)]
pub struct CallOptions {
    /// Duration from the first poll of the command to its matching Pi response.
    /// None uses the connection's configured command timeout.
    pub timeout: Option<Duration>,
}
struct BufferedEvent<P: PiProtocol> {
    event: Event<P>,
    _budget: OwnedSemaphorePermit,
}
/// Clone drops are inert. Dropping a command future never withdraws a queued record.
#[derive(Clone)]
pub struct PiClient<P: PiProtocol> {
    info: Arc<ConnectionInfo>,
    marker: PhantomData<P>,
    shared: Arc<Shared>,
    writer: mpsc::Sender<WriteMessage>,
    budget: Arc<Semaphore>,
    ids: Arc<AtomicU64>,
    admission: Arc<Semaphore>,
}
/// Single consumer, ordered across all session events. Not a per-prompt stream.
pub struct PiEvents<P: PiProtocol> {
    info: Arc<ConnectionInfo>,
    rx: mpsc::Receiver<BufferedEvent<P>>,
    terminal: watch::Receiver<Option<Error>>,
    error_delivered: bool,
}
impl<P: PiProtocol> PiEvents<P> {
    pub fn info(&self) -> &ConnectionInfo {
        &self.info
    }
    /// Drains buffered events, then waits for the supervisor's authoritative
    /// terminal reason. Channel closure can precede terminal publication.
    /// Cancelling this await does not consume the terminal error.
    pub async fn recv(&mut self) -> Option<Result<Event<P>>> {
        if let Some(e) = self.rx.recv().await {
            return Some(Ok(e.event));
        }
        if self.error_delivered {
            return None;
        }
        loop {
            // Clone before awaiting so a watch read guard never blocks finish.
            let reason = self.terminal.borrow().clone();
            if let Some(reason) = reason {
                self.error_delivered = true;
                return Some(Err(reason));
            }
            if self.terminal.changed().await.is_err() {
                // Defensive fallback if every authority disappears without a
                // reason. Owner drop normally publishes Closed before aborting.
                self.error_delivered = true;
                return Some(Err(Error::Closed));
            }
        }
    }
}
/// Sole background-task owner. Drop closes the connection and aborts all I/O tasks.
/// A remote transport is dropped, not remotely terminated.
pub struct PiConnection<P: PiProtocol> {
    client: PiClient<P>,
    task: Option<JoinHandle<()>>,
    terminal: watch::Receiver<Option<Error>>,
}
impl<P: PiProtocol> PiConnection<P> {
    pub fn info(&self) -> &ConnectionInfo {
        self.client.info()
    }
    /// Begins reading immediately, with the event buffer installed before return.
    pub fn connect(
        transport: Transport,
        config: Config,
    ) -> Result<(PiClient<P>, PiEvents<P>, Self)> {
        config.validate()?;
        config.check_profile::<P>(transport.info.version())?;
        let info = Arc::new(transport.info);
        let (terminal, terminal_rx) = watch::channel(None);
        let shared = Arc::new(Shared::new(config.clone(), terminal));
        let (writer, writer_rx) = mpsc::channel(config.max_writer_records);
        let client = PiClient {
            info: info.clone(),
            marker: PhantomData,
            shared: shared.clone(),
            writer,
            budget: Arc::new(Semaphore::new(config.max_writer_resident_bytes)),
            ids: Arc::new(AtomicU64::new(1)),
            admission: Arc::new(Semaphore::new(config.max_pending_commands)),
        };
        let (events, event_rx) = mpsc::channel(config.max_event_count);
        let event_budget = Arc::new(Semaphore::new(config.max_event_bytes));
        let read_client = client.clone();
        let mut stop = terminal_rx.clone();
        let task = tokio::spawn(async move {
            let mut tasks = JoinSet::new();
            tasks.spawn(read_loop(
                transport.reader,
                transport.exit,
                read_client,
                events,
                event_budget,
            ));
            tasks.spawn(write_loop(transport.writer, writer_rx));
            let result = tokio::select! {
                r=tasks.join_next()=>match r { Some(Ok(r))=>r, _=>Err(Error::Transport("I/O task failed".into())) },
                _=stop.changed()=>Ok(())
            };
            if let Err(e) = result {
                shared.finish(e);
            }
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
        });
        let events = PiEvents {
            info,
            rx: event_rx,
            terminal: terminal_rx.clone(),
            error_delivered: false,
        };
        let owner = Self {
            client: client.clone(),
            task: Some(task),
            terminal: terminal_rx,
        };
        Ok((client, events, owner))
    }
    pub fn terminal_reason(&self) -> Option<Error> {
        self.terminal.borrow().clone()
    }
    pub async fn wait_terminal(&mut self) -> Error {
        loop {
            if let Some(e) = self.terminal.borrow().clone() {
                return e;
            }
            if self.terminal.changed().await.is_err() {
                return Error::Closed;
            }
        }
    }
    /// Excludes all submissions, drains already queued writes, shuts down stdin,
    /// and keeps reading until EOF or deadline. Does not issue abort/clear_queue.
    pub async fn close(&mut self) -> Error {
        self.client.shared.begin_close();
        let deadline = self.client.shared.config.close_timeout;
        let writer = self.client.writer.clone();
        let result = tokio::time::timeout(deadline, async {
            let _ = writer.send(WriteMessage::Close).await;
            self.wait_terminal().await
        })
        .await;
        let reason = match result {
            Ok(e) => e,
            Err(_) => {
                self.client.shared.finish(Error::CloseTimeout);
                Error::CloseTimeout
            }
        };
        if let Some(t) = self.task.take() {
            let _ = t.await;
        }
        reason
    }
    #[cfg(feature = "subprocess")]
    pub(crate) fn fail(&self, reason: Error) {
        self.client.shared.finish(reason);
    }
    #[cfg(feature = "subprocess")]
    pub(crate) fn terminal_receiver(&self) -> watch::Receiver<Option<Error>> {
        self.terminal.clone()
    }
}
impl<P: PiProtocol> Drop for PiConnection<P> {
    fn drop(&mut self) {
        self.client.shared.finish(Error::Closed);
        if let Some(t) = self.task.take() {
            t.abort();
        }
    }
}
impl<P: PiProtocol> PiClient<P> {
    pub fn info(&self) -> &ConnectionInfo {
        &self.info
    }
    /// Submits a typed command. Deadline expiry before writing suppresses the
    /// pending record. Once writing starts, delivery can be uncertain.
    /// This method never retries a command.
    pub async fn command(&self, command: Command, options: CallOptions) -> Result<Response> {
        self.command_record(command, options, None).await
    }
    async fn command_record(
        &self,
        command: Command,
        options: CallOptions,
        message_id: Option<std::sync::Arc<String>>,
    ) -> Result<Response> {
        let timeout = options
            .timeout
            .unwrap_or(self.shared.config.command_timeout);
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| Error::NotSent("deadline out of range".into()))?;
        self.shared.check_open()?;
        let id = format!("pi-rpc-{}", self.ids.fetch_add(1, Ordering::Relaxed));
        let name = command.name();
        let plan = self.plan_command(&id, command, deadline, message_id)?;
        self.shared.check_command_capacity()?;
        let admission = self
            .admission
            .clone()
            .try_acquire_owned()
            .map_err(|_| Error::Capacity("pending commands"))?;
        let prepared = self.prepare_command(plan, deadline)?;
        let (response, mut rx) = oneshot::channel();
        let (sent, progress) = self
            .shared
            .enqueue_command(&id, name, response, admission, prepared)?;
        let _guard = PendingGuard::new(self.shared.clone(), id);
        tokio::time::timeout_at(deadline, async {
            let write_result = sent
                .await
                .unwrap_or_else(|_| Err(progress.lost(self.shared.reason())));
            if let Err(e) = write_result {
                // A matching response is stronger evidence than a flush error.
                return match rx.try_recv() {
                    Ok(Ok(response)) => Ok(response),
                    Ok(Err(reject @ Error::Rejected { .. })) => Err(reject),
                    _ => Err(e),
                };
            }
            match rx.await {
                Ok(Ok(response)) => Ok(response),
                Ok(Err(e @ (Error::Rejected { .. } | Error::Protocol(_)))) => Err(e),
                Ok(Err(e)) => Err(progress.lost(e)),
                Err(_) => Err(progress.lost(self.shared.reason())),
            }
        })
        .await
        .unwrap_or_else(|_| Err(progress.timeout()))
    }
    fn typed<T: DeserializeOwned>(
        &self,
        command: Command,
    ) -> impl std::future::Future<Output = Result<T>> + Send {
        let response = self.command(command, CallOptions::default());
        async move { response.await?.decode() }
    }
}
