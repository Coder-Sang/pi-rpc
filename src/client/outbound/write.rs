//! Fragment writer: a single FIFO record with bounded scratch, never interleaved.
use super::{
    Payload,
    record::{Part, escaped_bytes},
};
use crate::protocol::FileImage;
use crate::transport::Writer;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::Arc,
};
use tokio::{
    io::AsyncWriteExt,
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};

const RAW: usize = 48 * 1024; // Divisible by 3; only the last chunk gets padding.
const ENCODED: usize = RAW / 3 * 4;

pub(in crate::client) struct RecordWriter<'a> {
    io: &'a mut Writer,
    small: [u8; 8192],
    used: usize,
    deadline: Instant,
    pub(in crate::client) wrote: bool,
    pub(in crate::client) io_failed: bool,
}

impl<'a> RecordWriter<'a> {
    pub(in crate::client) fn new(io: &'a mut Writer, deadline: Instant) -> Self {
        Self {
            io,
            small: [0; 8192],
            used: 0,
            deadline,
            wrote: false,
            io_failed: false,
        }
    }

    pub(in crate::client) async fn send(
        &mut self,
        payload: Payload,
        permits: Arc<OwnedSemaphorePermit>,
        scratch_slot: &Arc<Semaphore>,
    ) -> io::Result<()> {
        match payload {
            Payload::Buffered(bytes) => self.bytes(&bytes).await?,
            Payload::Plan(plan) => {
                let mut scratch = None;
                let scratch_lease = if plan.has_file {
                    Some(Arc::new(
                        scratch_slot
                            .clone()
                            .acquire_owned()
                            .await
                            .map_err(io::Error::other)?,
                    ))
                } else {
                    None
                };
                for part in plan.parts {
                    match part {
                        Part::Literal(bytes) => self.append(bytes).await?,
                        Part::Text(text) => self.text(&text).await?,
                        Part::SharedText(text) => self.text(&text).await?,
                        Part::File(file) => {
                            self.file(
                                file,
                                permits.clone(),
                                scratch_lease.as_ref().unwrap().clone(),
                                &mut scratch,
                            )
                            .await?
                        }
                    }
                }
                self.append(b"\n").await?;
                self.flush_small().await?;
            }
        }
        check_deadline(self.deadline)?;
        self.io.flush().await.inspect_err(|_| self.io_failed = true)
    }

    async fn file(
        &mut self,
        FileImage {
            mut file,
            offset,
            len,
        }: FileImage,
        permits: Arc<OwnedSemaphorePermit>,
        scratch_lease: Arc<OwnedSemaphorePermit>,
        scratch: &mut Option<(Vec<u8>, Vec<u8>)>,
    ) -> io::Result<()> {
        if len == 0 {
            return Ok(());
        }
        let (mut raw, mut encoded) = scratch
            .take()
            .unwrap_or_else(|| (vec![0; RAW], vec![0; ENCODED]));
        let mut remaining = len;
        let mut first = true;
        while remaining != 0 {
            let n = remaining.min(RAW as u64) as usize;
            // A running blocking operation can outlive its cancelled await. It
            // owns the file, the scratch and the permits until it really exits.
            let held = (permits.clone(), scratch_lease.clone());
            (file, raw) = tokio::task::spawn_blocking(move || {
                let _held = held;
                if first {
                    file.seek(SeekFrom::Start(offset))?;
                }
                file.read_exact(&mut raw[..n])?;
                Ok::<_, io::Error>((file, raw))
            })
            .await
            .map_err(io::Error::other)??;
            first = false;
            remaining -= n as u64;
            let written = STANDARD
                .encode_slice(&raw[..n], &mut encoded)
                .map_err(io::Error::other)?;
            self.flush_small().await?;
            self.bytes(&encoded[..written]).await?;
        }
        *scratch = Some((raw, encoded));
        Ok(())
    }

    async fn text(&mut self, text: &str) -> io::Result<()> {
        // Scan incrementally so an unbounded outbound text field cannot
        // monopolize an executor turn before the first transport write.
        for raw in text.as_bytes().chunks(64 * 1024) {
            check_deadline(self.deadline)?;
            self.escaped_chunk(raw).await?;
            tokio::task::consume_budget().await;
        }
        Ok(())
    }

    async fn escaped_chunk(&mut self, raw: &[u8]) -> io::Result<()> {
        let mut start = 0;
        let mut escaped = [0; 6];
        for (i, &byte) in raw.iter().enumerate() {
            let Some(piece) = escaped_bytes(byte, &mut escaped) else {
                continue;
            };
            self.append(&raw[start..i]).await?;
            self.append(piece).await?;
            start = i + 1;
        }
        self.append(&raw[start..]).await
    }

    async fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.len() > self.small.len() - self.used {
            self.flush_small().await?;
        }
        if bytes.len() >= self.small.len() {
            return self.bytes(bytes).await;
        }
        self.small[self.used..self.used + bytes.len()].copy_from_slice(bytes);
        self.used += bytes.len();
        Ok(())
    }

    async fn flush_small(&mut self) -> io::Result<()> {
        write_bytes(
            self.io,
            &self.small[..self.used],
            &mut self.wrote,
            self.deadline,
        )
        .await
        .inspect_err(|e| self.io_failed = e.kind() != io::ErrorKind::TimedOut)?;
        self.used = 0;
        Ok(())
    }

    async fn bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        write_bytes(self.io, bytes, &mut self.wrote, self.deadline)
            .await
            .inspect_err(|e| self.io_failed = e.kind() != io::ErrorKind::TimedOut)
    }
}

async fn write_bytes(
    io: &mut Writer,
    mut bytes: &[u8],
    wrote: &mut bool,
    deadline: Instant,
) -> io::Result<()> {
    while !bytes.is_empty() {
        check_deadline(deadline)?;
        let n = io.write(bytes).await?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        *wrote = true;
        bytes = &bytes[n..];
    }
    Ok(())
}

fn check_deadline(deadline: Instant) -> io::Result<()> {
    if Instant::now() >= deadline {
        Err(io::ErrorKind::TimedOut.into())
    } else {
        Ok(())
    }
}
