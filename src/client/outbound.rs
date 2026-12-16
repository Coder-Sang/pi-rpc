//! FIFO writer reservations and one-way UI submissions.
use super::PiClient;
use crate::{
    Error, PiProtocol, Result,
    protocol::{Command, UiAnswer, UiRequest},
};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use tokio::{
    sync::{OwnedSemaphorePermit, mpsc, oneshot},
    time::Instant,
};

mod record;
mod write;
use record::Record;
pub(super) use write::RecordWriter;

const QUEUED: u8 = 0;
const WRITING: u8 = 1;
const EXPIRED: u8 = 2;

#[derive(Debug)]
pub(super) struct Progress(AtomicU8);
impl Progress {
    fn new() -> Arc<Self> {
        Arc::new(Self(AtomicU8::new(QUEUED)))
    }
    pub(super) fn start(&self) -> bool {
        self.0
            .compare_exchange(QUEUED, WRITING, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    pub(super) fn lost(&self, cause: Error) -> Error {
        match self.0.load(Ordering::Acquire) {
            QUEUED | EXPIRED => Error::NotSent(cause.to_string()),
            _ if matches!(cause, Error::OutcomeUnknown(_)) => cause,
            _ => Error::OutcomeUnknown(cause.to_string()),
        }
    }
    pub(super) fn timeout(&self) -> Error {
        if matches!(
            self.0
                .compare_exchange(QUEUED, EXPIRED, Ordering::AcqRel, Ordering::Acquire),
            Ok(_) | Err(EXPIRED)
        ) {
            Error::NotSent("deadline elapsed before writing".into())
        } else {
            Error::OutcomeUnknown("deadline elapsed after writer started".into())
        }
    }
}

pub(super) type WriteReceipt = (oneshot::Receiver<Result<()>>, Arc<Progress>);

pub(super) enum Payload {
    Buffered(Vec<u8>),
    Plan(Record),
}
pub(super) struct Outbound {
    pub(super) payload: Payload,
    pub(super) permits: Arc<OwnedSemaphorePermit>,
    pub(super) sent: oneshot::Sender<Result<()>>,
    pub(super) progress: Arc<Progress>,
    pub(super) deadline: Instant,
}
pub(super) enum WriteMessage {
    Record(Outbound),
    Close,
}
pub(super) struct PreparedRecord {
    slot: mpsc::OwnedPermit<WriteMessage>,
    pub(super) payload: Payload,
    permits: Arc<OwnedSemaphorePermit>,
    deadline: Instant,
}
impl PreparedRecord {
    pub(super) fn enqueue(self) -> WriteReceipt {
        let (sent, rx) = oneshot::channel();
        let progress = Progress::new();
        self.slot.send(WriteMessage::Record(Outbound {
            payload: self.payload,
            permits: self.permits,
            sent,
            progress: progress.clone(),
            deadline: self.deadline,
        }));
        (rx, progress)
    }
}

impl<P: PiProtocol> PiClient<P> {
    fn slot(&self) -> Result<mpsc::OwnedPermit<WriteMessage>> {
        self.writer
            .clone()
            .try_reserve_owned()
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => Error::Capacity("writer records"),
                mpsc::error::TrySendError::Closed(_) => Error::Closed,
            })
    }
    pub(super) fn plan_command(
        &self,
        id: &str,
        command: Command,
        deadline: Instant,
        message_id: Option<Arc<String>>,
    ) -> Result<Payload> {
        let record = Record::command(
            id.to_owned(),
            command,
            self.shared.config.max_writer_resident_bytes,
            message_id,
        )?;
        self.plan(record, deadline)
    }
    fn plan(&self, record: Record, deadline: Instant) -> Result<Payload> {
        let limit = self.shared.config.max_outbound_record_bytes;
        let payload = match record.small(limit)? {
            Some(bytes) => Payload::Buffered(bytes),
            None => {
                record.check_size(limit)?;
                Payload::Plan(record)
            }
        };
        if Instant::now() >= deadline {
            return Err(Error::NotSent("deadline elapsed before enqueue".into()));
        }
        Ok(payload)
    }
    pub(super) fn prepare_command(
        &self,
        payload: Payload,
        deadline: Instant,
    ) -> Result<PreparedRecord> {
        let slot = self.slot()?;
        let bytes = match &payload {
            Payload::Plan(plan) => plan.retained_bytes()?,
            Payload::Buffered(bytes) => bytes.capacity(),
        };
        let permits = self
            .budget
            .clone()
            .try_acquire_many_owned(
                u32::try_from(bytes).map_err(|_| Error::Capacity("writer bytes"))?,
            )
            .map_err(|_| Error::Capacity("writer bytes"))?;
        Ok(PreparedRecord {
            slot,
            payload,
            permits: Arc::new(permits),
            deadline,
        })
    }
    pub(super) fn prepare_ui(
        &self,
        request: &UiRequest,
        answer: UiAnswer,
        deadline: Instant,
    ) -> Result<PreparedRecord> {
        let record = Record::ui(request, answer)?;
        self.prepare_command(self.plan(record, deadline)?, deadline)
    }

    /// UI responses share the command writer but do not receive an RPC reply.
    pub async fn respond_ui(&self, request: &UiRequest, answer: UiAnswer) -> Result<()> {
        self.shared.check_open()?;
        let deadline = Instant::now() + self.shared.config.command_timeout;
        let prepared = self.prepare_ui(request, answer, deadline)?;
        let (sent, progress) = self.shared.enqueue_reply(prepared)?;
        tokio::time::timeout_at(deadline, async {
            sent.await
                .map_err(|_| progress.lost(self.shared.reason()))?
        })
        .await
        .unwrap_or_else(|_| Err(progress.timeout()))
    }
    pub(super) fn cancel_ui_if_open(&self, request: &UiRequest) -> Result<()> {
        if !self.shared.should_cancel_ui()? {
            return Ok(());
        }
        let prepared = self.prepare_ui(
            request,
            UiAnswer::Cancel,
            Instant::now() + self.shared.config.command_timeout,
        );
        self.shared.enqueue_auto_reply(prepared)
    }
}
