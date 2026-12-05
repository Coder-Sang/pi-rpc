//! Serialized writer, continuous reader and process-exit observation.
use super::{BufferedEvent, PiClient, UiPolicy, WriteMessage, outbound::RecordWriter};
use crate::{
    Error, PiProtocol, Result, codec,
    protocol::{Record, Sealed, decode_record},
};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    sync::{Semaphore, mpsc, watch},
};

pub(super) async fn write_loop(
    mut writer: crate::transport::Writer,
    mut rx: mpsc::Receiver<WriteMessage>,
) -> Result<()> {
    let scratch_slot = Arc::new(Semaphore::new(1));
    while let Some(msg) = rx.recv().await {
        match msg {
            WriteMessage::Record(out) => {
                if tokio::time::Instant::now() >= out.deadline || !out.progress.start() {
                    let _ = out.sent.send(Err(Error::NotSent(
                        "deadline elapsed before writing".into(),
                    )));
                    continue;
                }
                let mut record = RecordWriter::new(&mut writer, out.deadline);
                let result = tokio::select! {
                    biased;
                    _ = tokio::time::sleep_until(out.deadline) => None,
                    result = record.send(out.payload, out.permits, &scratch_slot) => Some(result),
                };
                let (error, retire) = match result {
                    Some(Ok(())) => {
                        let _ = out.sent.send(Ok(()));
                        continue;
                    }
                    Some(Err(e)) => (e.to_string(), record.wrote || record.io_failed),
                    None => ("write deadline elapsed".into(), record.wrote),
                };
                let failure = if retire {
                    Error::OutcomeUnknown(error.clone())
                } else {
                    Error::NotSent(error)
                };
                let _ = out.sent.send(Err(failure.clone()));
                if retire {
                    return Err(failure);
                }
            }
            WriteMessage::Close => {
                writer
                    .shutdown()
                    .await
                    .map_err(|e| Error::Transport(e.to_string()))?;
                drop(writer);
                std::future::pending::<()>().await;
                return Ok(());
            }
        }
    }
    Ok(())
}
pub(super) async fn read_loop<P: PiProtocol>(
    reader: crate::transport::Reader,
    mut exit: Option<watch::Receiver<Option<Error>>>,
    client: PiClient<P>,
    events: mpsc::Sender<BufferedEvent<P>>,
    budget: Arc<Semaphore>,
) -> Result<()> {
    let mut reader =
        codec::JsonlReader::with_limit(reader, client.shared.config.max_inbound_record_bytes);
    // Child exit and pipe EOF are independent: descendants can retain stdout.
    // After exit, drain ready records for at most 50ms, then fail even if a
    // descendant keeps producing output. An EOF gets 100ms exit-race grace.
    let mut exited: Option<(Error, tokio::time::Instant)> = None;
    loop {
        let record = if let Some((reason, deadline)) = &exited {
            tokio::select! { biased;
                _=tokio::time::sleep_until(*deadline)=> {
                    // Preserve ready protocol failures if scheduling crossed the
                    // deadline. This bounded check does not extend event delivery.
                    let checked = std::future::poll_fn(|cx| std::task::Poll::Ready(
                        reader.check_ready_at_exit(cx, |value| decode_record::<P>(value).map(drop))
                    )).await;
                    if let Err(error @ Error::Protocol(_)) = checked {
                        return Err(error);
                    }
                    return Err(reason.clone());
                },
                record=reader.next()=>record?,
            }
        } else {
            tokio::select! { biased;
                reason=wait_exit(&mut exit)=> {
                    exited=Some((reason,tokio::time::Instant::now()+Duration::from_millis(50)));
                    continue;
                }
                record=reader.next()=>record?,
            }
        };
        let Some((value, size)) = record else {
            if let Some((reason, _)) = exited {
                return Err(reason);
            }
            if let Some(rx) = exit.as_mut() {
                let reason = tokio::time::timeout(Duration::from_millis(100), async {
                    loop {
                        if let Some(e) = rx.borrow().clone() {
                            return Some(e);
                        }
                        if rx.changed().await.is_err() {
                            return None;
                        }
                    }
                })
                .await;
                if let Ok(Some(e)) = reason {
                    return Err(e);
                }
            }
            return Err(if client.shared.is_closing() {
                Error::Closed
            } else {
                Error::Eof
            });
        };
        let event = match decode_record::<P>(value)? {
            Record::Response(response) => match client.shared.dispatch_response(response)? {
                Some(response) => <P as Sealed>::response(response),
                None => continue,
            },
            Record::Event(e) => e,
        };
        if let Some(u) = <P as Sealed>::ui_request(&event)
            && u.method.is_dialog()
            && client.shared.config.ui_policy == UiPolicy::Cancel
        {
            // Enqueue without awaiting the writer, so the reader remains continuous.
            client.cancel_ui_if_open(u)?;
        }
        let permit = budget
            .clone()
            .try_acquire_many_owned(u32::try_from(size).map_err(|_| Error::EventOverflow)?)
            .map_err(|_| Error::EventOverflow)?;
        events
            .try_send(BufferedEvent::<P> {
                event,
                _budget: permit,
            })
            .map_err(|_| Error::EventOverflow)?;
    }
}
async fn wait_exit(exit: &mut Option<watch::Receiver<Option<Error>>>) -> Error {
    if let Some(rx) = exit {
        loop {
            if let Some(e) = rx.borrow().clone() {
                return e;
            }
            if rx.changed().await.is_err() {
                break;
            }
        }
    }
    std::future::pending().await
}

#[cfg(all(test, feature = "pi_1_4"))]
mod tests;
