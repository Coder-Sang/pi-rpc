type PiClient = crate::PiClient<crate::Pi14>;
type PiConnection = crate::PiConnection<crate::Pi14>;
type PiEvents = crate::PiEvents<crate::Pi14>;
use super::outbound::Payload;
use super::*;
use crate::protocol::*;
use serde_json::Value;

fn budget_fixture(config: Config) -> (PiClient, PiEvents, PiConnection) {
    PiConnection::connect(
        Transport::new(tokio::io::empty(), tokio::io::sink(), "1.4.0").unwrap(),
        config,
    )
    .unwrap()
}

#[tokio::test]
async fn dropped_unsubmitted_and_submitted_futures_release_pending_slots() {
    let (local, _peer) = tokio::io::duplex(1);
    let (r, w) = tokio::io::split(local);
    let (client, _events, owner) = PiConnection::connect(
        Transport::new(r, w, "1.4.0").unwrap(),
        Config {
            max_pending_commands: 1,
            ..Config::default()
        },
    )
    .unwrap();
    drop(client.command(Command::GetState, Default::default()));
    assert_eq!(client.admission.available_permits(), 1);
    let mut command = Box::pin(client.command(Command::GetState, Default::default()));
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(command.as_mut().poll(cx)))
            .await
            .is_pending()
    );
    assert_eq!(client.admission.available_permits(), 0);
    assert_eq!(client.shared.pending_count(), 1);
    drop(command);
    assert_eq!(client.admission.available_permits(), 1);
    assert!(client.shared.pending_count() == 0);
    // The admitted write still owns its budget after the waiter is dropped.
    assert!(client.budget.available_permits() < client.shared.config.max_writer_resident_bytes);
    drop(owner);
}

#[tokio::test]
async fn small_record_releases_a_large_input_allocation_before_admission() {
    let (client, _events, owner) = budget_fixture(Config {
        max_writer_resident_bytes: 128,
        ..Config::default()
    });
    let mut name = String::with_capacity(33 * 1024 * 1024);
    name.push_str("ok");
    let deadline = Instant::now() + Duration::from_secs(1);
    let payload = client
        .plan_command("test-id", Command::SetSessionName { name }, deadline, None)
        .unwrap();
    let Payload::Buffered(bytes) = &payload else {
        panic!("short record must compact")
    };
    let actual = bytes.capacity();
    let expected = serde_json::json!({"id":"test-id","type":"set_session_name","name":"ok"});
    assert_eq!(serde_json::from_slice::<Value>(bytes).unwrap(), expected);
    let prepared = client.prepare_command(payload, deadline).unwrap();
    assert_eq!(client.budget.available_permits(), 128 - actual);
    drop(prepared);
    assert_eq!(client.budget.available_permits(), 128);
    drop(owner);
}

#[tokio::test]
async fn ui_without_record_cap_charges_only_its_own_residency() {
    let (client, _events, owner) = budget_fixture(Config {
        max_outbound_record_bytes: None,
        max_writer_resident_bytes: 256,
        ..Config::default()
    });
    let deadline = Instant::now() + Duration::from_secs(1);
    let request = ui_request();
    let prepared = client
        .prepare_ui(&request, UiAnswer::Value("reply".into()), deadline)
        .unwrap();
    let Payload::Buffered(bytes) = &prepared.payload else {
        panic!("short UI reply must compact")
    };
    let actual = bytes.capacity();
    assert_eq!(client.budget.available_permits(), 256 - actual);
    let other = client
        .plan_command("test-id", Command::Abort, deadline, None)
        .unwrap();
    let other = client.prepare_command(other, deadline).unwrap();
    assert!(client.budget.available_permits() > 0);
    drop((prepared, other));
    assert_eq!(client.budget.available_permits(), 256);
    drop(owner);
}

fn ui_request() -> UiRequest {
    UiRequest {
        id: "test-ui".into(),
        method: UiMethod::Input {
            title: "fixture".into(),
            placeholder: None,
            timeout: None,
        },
        extra: Default::default(),
    }
}

#[tokio::test]
async fn write_and_flush_errors_return_reserved_bytes() {
    struct FailingWriter {
        fail_flush: bool,
    }
    impl tokio::io::AsyncWrite for FailingWriter {
        fn poll_write(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
            bytes: &[u8],
        ) -> std::task::Poll<std::io::Result<usize>> {
            std::task::Poll::Ready(if self.fail_flush {
                Ok(bytes.len())
            } else {
                Err(std::io::Error::other("write failed"))
            })
        }
        fn poll_flush(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Err(std::io::Error::other("flush failed")))
        }
        fn poll_shutdown(
            self: std::pin::Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::io::Result<()>> {
            std::task::Poll::Ready(Ok(()))
        }
    }
    for fail_flush in [false, true] {
        let (input, _peer) = tokio::io::duplex(64);
        let (client, _events, mut owner) = PiConnection::connect(
            Transport::new(input, FailingWriter { fail_flush }, "1.4.0").unwrap(),
            Config {
                max_writer_resident_bytes: 128,
                ..Config::default()
            },
        )
        .unwrap();
        let prepared = client
            .prepare_ui(
                &ui_request(),
                UiAnswer::Cancel,
                Instant::now() + Duration::from_secs(1),
            )
            .unwrap();
        assert!(client.budget.available_permits() < 128);
        let (sent, _) = client.shared.enqueue_reply(prepared).unwrap();
        let error = sent.await.unwrap().unwrap_err();
        assert!(matches!(&error, Error::OutcomeUnknown(_)));
        assert_eq!(owner.wait_terminal().await, error);
        assert_eq!(client.budget.available_permits(), 128);
    }
}

#[tokio::test]
async fn closed_event_channel_waits_for_publication_and_cancelled_recv_keeps_error() {
    let (tx, rx) = mpsc::channel(1);
    let (terminal, terminal_rx) = watch::channel(None);
    let mut events = PiEvents {
        info: Arc::new(ConnectionInfo::new("1.4.0", crate::VersionSource::Declared)),
        rx,
        terminal: terminal_rx,
        error_delivered: false,
    };
    drop(tx); // Deterministically create the reader/supervisor publication gap.
    assert!(
        tokio::time::timeout(Duration::from_millis(5), events.recv())
            .await
            .is_err()
    );
    terminal.send_replace(Some(Error::Transport("delayed terminal".into())));
    assert_eq!(
        events.recv().await,
        Some(Err(Error::Transport("delayed terminal".into())))
    );
    assert_eq!(events.recv().await, None);
}

#[tokio::test]
async fn terminal_authority_disappearing_after_event_close_returns_closed_once() {
    let (tx, rx) = mpsc::channel(1);
    let (terminal, terminal_rx) = watch::channel(None);
    let mut events = PiEvents {
        info: Arc::new(ConnectionInfo::new("1.4.0", crate::VersionSource::Declared)),
        rx,
        terminal: terminal_rx,
        error_delivered: false,
    };
    drop(tx);
    drop(terminal);
    assert_eq!(events.recv().await, Some(Err(Error::Closed)));
    assert_eq!(events.recv().await, None);
}
