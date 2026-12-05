use crate::protocol::v1_4::Event;
type PiConnection = crate::PiConnection<crate::Pi14>;
use super::*;
use crate::{client::Config, transport::Transport};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

// A direct read-loop future lets the test deterministically leave its partial
// record buffered while EOF becomes ready and the executor clock passes exit.
async fn deadline_case(initial: &[u8], tail: &[u8], eof: bool, limit: usize) -> Result<()> {
    let (local, _live_peer) = tokio::io::duplex(64);
    let (r, w) = tokio::io::split(local);
    let config = Config {
        max_inbound_record_bytes: Some(limit),
        ..Config::default()
    };
    let (client, _events, owner) =
        PiConnection::connect(Transport::new(r, w, "1.4.0").unwrap(), config).unwrap();
    let slots = client.writer.capacity();
    let (reader, mut peer) = tokio::io::duplex(16384);
    peer.write_all(initial).await.unwrap();
    let (_exit_tx, exit) = watch::channel(Some(Error::ProcessExit(Some(7))));
    let (events, mut rx) = mpsc::channel(8);
    let read = read_loop(
        Box::new(reader),
        Some(exit),
        client.clone(),
        events,
        Arc::new(Semaphore::new(65536)),
    );
    tokio::pin!(read);
    std::future::poll_fn(|cx| {
        assert!(read.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    })
    .await;
    peer.write_all(tail).await.unwrap();
    let peer = if eof {
        drop(peer);
        None
    } else {
        Some(peer)
    };
    tokio::time::advance(Duration::from_millis(51)).await;
    let now = tokio::time::Instant::now();
    let result = read.await;
    assert_eq!(
        tokio::time::Instant::now(),
        now,
        "final validation must not wait"
    );
    assert!(
        rx.try_recv().is_err(),
        "expired drain must not dispatch events"
    );
    assert_eq!(
        client.writer.capacity(),
        slots,
        "expired UI must not enqueue"
    );
    drop(peer);
    drop(owner);
    result
}

#[tokio::test(start_paused = true)]
async fn ready_protocol_errors_precede_elapsed_exit_deadline() {
    for (initial, tail, eof, limit) in [
        (&b"{\"type\":"[..], &b""[..], true, 4096),
        (&b"{\"type\":"[..], &b"invalid}\n"[..], true, 4096),
        (&b"{\"type\":"[..], &b"\"message_end\"}\n"[..], true, 4096),
        (&b"{\"type\":"[..], &b"\xff}\n"[..], true, 4096),
        (&b"{\"type\":"[..], &b"123456789"[..], false, 8),
        (
            &b""[..],
            &b"{\"type\":\"agent_start\"}\n{invalid}\n"[..],
            true,
            4096,
        ),
    ] {
        assert!(matches!(
            deadline_case(initial, tail, eof, limit).await,
            Err(Error::Protocol(_))
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn exit_deadline_checks_eof_at_the_exact_ready_byte_budget() {
    for tail_bytes in [4095, 4096, 4097] {
        let tail = vec![b' '; tail_bytes];
        for eof in [false, true] {
            let result = deadline_case(b"{\"type\":", &tail, eof, 8192).await;
            if eof && tail_bytes <= 4096 {
                assert_eq!(
                    result,
                    Err(Error::Protocol("unterminated record at EOF".into())),
                    "{tail_bytes} ready bytes followed by EOF"
                );
            } else {
                assert_eq!(
                    result,
                    Err(Error::ProcessExit(Some(7))),
                    "{tail_bytes} ready bytes, EOF={eof}"
                );
            }
        }
    }
    // A complete record at the boundary remains valid. An LF outside the
    // validation allowance is only lookahead and must not dispatch the record.
    for prefix in [
        &b"{\"type\":\"agent_start\"}"[..],
        &b"{\"type\":\"extension_ui_request\",\"id\":\"ui\",\"method\":\"input\",\"title\":\"Title\"}"[..],
        &b"{\"type\":\"response\",\"command\":\"abort\",\"success\":true}"[..],
    ] {
        for record_bytes in [4095, 4096, 4097] {
            for ending in [&b"\n"[..], &b"\r\n"[..]] {
                let mut record = prefix.to_vec();
                record.resize(record_bytes - ending.len(), b' ');
                record.extend_from_slice(ending);
                assert_eq!(
                    deadline_case(b"", &record, true, 8192).await,
                    Err(Error::ProcessExit(Some(7))),
                    "complete {record_bytes}-byte record at cutoff"
                );
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn elapsed_exit_keeps_cutoff_for_valid_ui_and_unfinished_live_pipes() {
    for (initial, tail, eof) in [
        (&b""[..], &b""[..], true),
        (&b"{\"type\":"[..], &b""[..], false),
        (&b""[..], &b"{\"type\":\"agent_start\"}\n"[..], true),
        (&b""[..], &b"{\"type\":\"extension_ui_request\",\"id\":\"ui\",\"method\":\"input\",\"title\":\"Title\"}\n"[..], true),
    ] {
        assert_eq!(deadline_case(initial, tail, eof, 4096).await,
            Err(Error::ProcessExit(Some(7))));
    }
}

struct PendingRead {
    reader: tokio::io::DuplexStream,
    pending: Option<tokio::sync::oneshot::Sender<()>>,
    ready: Pin<Box<tokio::time::Sleep>>,
    reads: Arc<Mutex<Vec<(usize, usize, tokio::time::Instant)>>>,
}
impl AsyncRead for PendingRead {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let after_initial = self.pending.is_none();
        // The initial event/partial record is read normally. Once its Pending
        // barrier fires, hold all tail data until the paused exit deadline.
        if after_initial && self.ready.as_mut().poll(cx).is_pending() {
            return Poll::Pending;
        }
        let limit = buffer.remaining();
        let before = buffer.filled().len();
        let result = Pin::new(&mut self.reader).poll_read(cx, buffer);
        if after_initial && matches!(&result, Poll::Ready(Ok(()))) {
            self.reads.lock().unwrap().push((
                limit,
                buffer.filled().len() - before,
                tokio::time::Instant::now(),
            ));
        }
        if result.is_pending()
            && let Some(sender) = self.pending.take()
        {
            let _ = sender.send(());
        }
        result
    }
}
struct Flushed(Option<tokio::sync::oneshot::Sender<()>>);
impl AsyncWrite for Flushed {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Poll::Ready(Ok(bytes.len()))
    }
    fn poll_flush(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
        Poll::Ready(Ok(()))
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[tokio::test(start_paused = true)]
async fn exit_deadline_protocol_failure_reaches_pending_owner_and_events_once() {
    for tail_bytes in [0, 4096] {
        let started = tokio::time::Instant::now();
        let cutoff = started + Duration::from_millis(50);
        let checked_at = started + Duration::from_millis(51);
        // Queue the entire tail without backpressure. The read gate, not pipe
        // capacity or executor scheduling, keeps it unread until the cutoff.
        let (reader, mut peer) = tokio::io::duplex(8192);
        peer.write_all(b"{\"type\":\"agent_start\"}\n{\"type\":")
            .await
            .unwrap();
        let (pending_tx, pending) = tokio::sync::oneshot::channel();
        let (flushed_tx, flushed) = tokio::sync::oneshot::channel();
        let reads = Arc::new(Mutex::new(Vec::new()));
        let (_exit_tx, exit) = watch::channel(Some(Error::ProcessExit(Some(0))));
        let mut transport = Transport::new(
            PendingRead {
                reader,
                pending: Some(pending_tx),
                ready: Box::pin(tokio::time::sleep_until(cutoff)),
                reads: reads.clone(),
            },
            Flushed(Some(flushed_tx)),
            "1.4.0",
        )
        .unwrap();
        transport.exit = Some(exit);
        let (client, mut events, mut owner) =
            PiConnection::connect(transport, Config::default()).unwrap();
        let command_client = client.clone();
        let command = tokio::spawn(async move { command_client.get_state().await });
        pending.await.unwrap();
        flushed.await.unwrap();
        peer.write_all(&vec![b' '; tail_bytes]).await.unwrap();
        drop(peer);
        assert_eq!(tokio::time::Instant::now(), started);
        assert!(reads.lock().unwrap().is_empty(), "tail must remain unread");
        assert_eq!(client.shared.pending_count(), 1);
        assert_eq!(
            client.admission.available_permits(),
            Config::default().max_pending_commands - 1
        );
        tokio::time::advance(Duration::from_millis(51)).await;
        let terminal = owner.wait_terminal().await;
        assert!(matches!(terminal, Error::Protocol(_)), "{terminal:?}");
        assert_eq!(tokio::time::Instant::now(), checked_at);
        let expected_reads = if tail_bytes == 0 {
            vec![(4096, 0, checked_at)]
        } else {
            // A normal JsonlReader::next EOF read would request 4096 again.
            // The one-byte request proves the terminal EOF probe was reached.
            vec![(4096, 4096, checked_at), (1, 0, checked_at)]
        };
        assert_eq!(*reads.lock().unwrap(), expected_reads);
        assert_eq!(command.await.unwrap(), Err(terminal.clone()));
        assert_eq!(
            events.recv().await,
            Some(Ok(Event::Known(
                crate::protocol::v1_4::KnownEvent::AgentStart
            )))
        );
        assert_eq!(events.recv().await, Some(Err(terminal.clone())));
        assert_eq!(events.recv().await, None);
        assert_eq!(client.shared.pending_count(), 0);
        assert_eq!(
            client.admission.available_permits(),
            Config::default().max_pending_commands
        );
        assert_eq!(
            client.budget.available_permits(),
            Config::default().max_writer_resident_bytes
        );
        assert_eq!(owner.close().await, terminal);
    }
}

struct WriterDropNotice(Option<tokio::sync::oneshot::Sender<()>>);
impl Drop for WriterDropNotice {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

struct BlockedWriter {
    block_flush: bool,
    written: usize,
    blocked: Option<tokio::sync::oneshot::Sender<usize>>,
    shutdown_calls: Arc<AtomicUsize>,
    shutdown_on_drop: bool,
    _drop_notice: WriterDropNotice,
}
impl AsyncWrite for BlockedWriter {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.block_flush || self.written == 0 {
            let count = if self.block_flush {
                bytes.len()
            } else {
                bytes.len().min(1)
            };
            self.written += count;
            return Poll::Ready(Ok(count));
        }
        if let Some(sender) = self.blocked.take() {
            let _ = sender.send(self.written);
        }
        Poll::Pending
    }
    fn poll_flush(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        assert!(self.block_flush, "partial write must remain blocked");
        if let Some(sender) = self.blocked.take() {
            let _ = sender.send(self.written);
        }
        Poll::Pending
    }
    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        self.shutdown_calls.fetch_add(1, Ordering::SeqCst);
        panic!("Protocol termination must abort the blocked writer");
    }
}
impl Drop for BlockedWriter {
    fn drop(&mut self) {
        if self.shutdown_on_drop {
            // Negative control: the notice field still drops during unwinding,
            // after shutdown increments the counter and the I/O task panics.
            let _ =
                Pin::new(self).poll_shutdown(&mut Context::from_waker(std::task::Waker::noop()));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn protocol_termination_refunds_in_flight_and_queued_writes() {
    for block_flush in [false, true] {
        protocol_termination_case(block_flush, false, Arc::new(AtomicUsize::new(0))).await;
    }
}

#[tokio::test(start_paused = true)]
async fn forbidden_shutdown_fails_resource_checks_despite_background_panic() {
    for block_flush in [false, true] {
        let shutdown_calls = Arc::new(AtomicUsize::new(0));
        let error = tokio::spawn(protocol_termination_case(
            block_flush,
            true,
            shutdown_calls.clone(),
        ))
        .await
        .expect_err("forbidden shutdown must fail the resource checks");
        assert!(error.is_panic(), "{error}");
        assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
        let payload = error.into_panic();
        let message = payload
            .downcast_ref::<String>()
            .expect("the explicit shutdown-count assertion must panic");
        assert!(
            message.contains("Protocol termination must not call shutdown"),
            "unexpected panic: {message}"
        );
    }
}

async fn protocol_termination_case(
    block_flush: bool,
    shutdown_on_drop: bool,
    shutdown_calls: Arc<AtomicUsize>,
) {
    let started = tokio::time::Instant::now();
    let checked_at = started + Duration::from_millis(51);
    let (reader, mut peer) = tokio::io::duplex(8192);
    peer.write_all(b"{\"type\":\"agent_start\"}\n{\"type\":")
        .await
        .unwrap();
    let (pending_tx, pending) = tokio::sync::oneshot::channel();
    let (blocked_tx, blocked) = tokio::sync::oneshot::channel();
    let (dropped_tx, dropped) = tokio::sync::oneshot::channel();
    let reads = Arc::new(Mutex::new(Vec::new()));
    let (_exit_tx, exit) = watch::channel(Some(Error::ProcessExit(Some(0))));
    let mut transport = Transport::new(
        PendingRead {
            reader,
            pending: Some(pending_tx),
            ready: Box::pin(tokio::time::sleep_until(
                started + Duration::from_millis(50),
            )),
            reads: reads.clone(),
        },
        BlockedWriter {
            block_flush,
            written: 0,
            blocked: Some(blocked_tx),
            shutdown_calls: shutdown_calls.clone(),
            shutdown_on_drop,
            _drop_notice: WriterDropNotice(Some(dropped_tx)),
        },
        "1.4.0",
    )
    .unwrap();
    transport.exit = Some(exit);
    let config = Config {
        max_pending_commands: 2,
        max_writer_records: 1,
        max_writer_resident_bytes: 1024,
        ..Config::default()
    };
    let (client, mut events, mut owner) = PiConnection::connect(transport, config.clone()).unwrap();

    // Keep both command futures unpolled after admission, so PendingGuard
    // cannot hide missing supervisor cleanup by removing their pending IDs.
    let in_flight = client.get_state();
    tokio::pin!(in_flight);
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(in_flight.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    pending.await.unwrap();
    let written = blocked.await.unwrap();
    let record_bytes = config.max_writer_resident_bytes - client.budget.available_permits();
    assert!(record_bytes > 1);
    assert_eq!(
        written,
        if block_flush {
            b"{\"id\":\"pi-rpc-1\",\"type\":\"get_state\"}\n".len()
        } else {
            1
        }
    );
    assert_eq!(client.shared.pending_count(), 1);
    assert_eq!(client.admission.available_permits(), 1);
    assert_eq!(client.writer.capacity(), 1);

    let queued = client.get_state();
    tokio::pin!(queued);
    assert!(
        std::future::poll_fn(|cx| Poll::Ready(queued.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert_eq!(client.shared.pending_count(), 2);
    assert_eq!(client.admission.available_permits(), 0);
    assert_eq!(client.writer.capacity(), 0);
    assert_eq!(
        client.budget.available_permits(),
        config.max_writer_resident_bytes - 2 * record_bytes
    );
    peer.write_all(&[b' '; 4096]).await.unwrap();
    drop(peer);
    assert_eq!(tokio::time::Instant::now(), started);
    assert!(reads.lock().unwrap().is_empty(), "tail must remain unread");

    tokio::time::advance(Duration::from_millis(51)).await;
    let terminal = owner.wait_terminal().await;
    assert_eq!(
        terminal,
        Error::Protocol("unterminated record at EOF".into())
    );
    assert_eq!(
        *reads.lock().unwrap(),
        vec![(4096, 4096, checked_at), (1, 0, checked_at)]
    );
    assert_eq!(client.shared.pending_count(), 0);
    assert_eq!(
        client.admission.available_permits(),
        config.max_pending_commands
    );
    // Terminal publication precedes I/O task cancellation. Wait for the
    // writer's Drop, not command completion or close(), to check refunds.
    tokio::time::timeout(Duration::from_millis(1), dropped)
        .await
        .expect("blocked writer must be dropped without waiting for I/O")
        .unwrap();
    assert_eq!(tokio::time::Instant::now(), checked_at);
    assert_eq!(
        shutdown_calls.load(Ordering::SeqCst),
        0,
        "Protocol termination must not call shutdown"
    );
    assert_eq!(
        client.budget.available_permits(),
        config.max_writer_resident_bytes
    );
    assert_eq!(client.writer.capacity(), config.max_writer_records);
    assert!(client.writer.is_closed());
    assert_eq!(
        in_flight.await,
        Err(Error::OutcomeUnknown(terminal.to_string()))
    );
    assert_eq!(queued.await, Err(Error::NotSent(terminal.to_string())));
    assert_eq!(
        events.recv().await,
        Some(Ok(Event::Known(
            crate::protocol::v1_4::KnownEvent::AgentStart
        )))
    );
    assert_eq!(events.recv().await, Some(Err(terminal.clone())));
    assert_eq!(events.recv().await, None);
    assert_eq!(owner.close().await, terminal);
    assert_eq!(owner.terminal_reason(), Some(terminal));
    assert_eq!(events.recv().await, None);
    assert_eq!(tokio::time::Instant::now(), checked_at);
}
