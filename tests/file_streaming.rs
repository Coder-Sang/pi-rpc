#![cfg(feature = "pi_1_4")]

use base64::{Engine, engine::general_purpose::STANDARD};
use pi_rpc::{
    CallOptions, Config, Error, Pi14, PiConnection, Transport,
    codec::JsonlReader,
    protocol::{Command, FileImage, ImageSource, InputImage, UserInput},
};
use serde_json::{Value, json};
use std::{
    io::{Seek, Write},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadHalf, WriteHalf};

fn attach(
    pipe_size: usize,
    config: Config,
) -> (
    pi_rpc::PiClient<Pi14>,
    pi_rpc::PiEvents<Pi14>,
    PiConnection<Pi14>,
    DuplexStream,
) {
    let (local, peer) = tokio::io::duplex(pipe_size);
    let (r, w) = tokio::io::split(local);
    let (client, events, owner) =
        PiConnection::connect(Transport::new(r, w, "1.4.0").unwrap(), config).unwrap();
    (client, events, owner, peer)
}

fn file_image(bytes: &[u8], offset: u64, len: u64) -> InputImage {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    assert_eq!(file.stream_position().unwrap(), bytes.len() as u64);
    InputImage {
        mime_type: "image/png".into(),
        source: ImageSource::File(FileImage { file, offset, len }),
    }
}

fn make_input(kind: &str, message: String, images: Vec<InputImage>) -> Command {
    let input = UserInput {
        message,
        images: Some(images),
    };
    match kind {
        "prompt" => Command::Prompt {
            input,
            streaming_behavior: Some(pi_rpc::protocol::StreamingBehavior::FollowUp),
        },
        "steer" => Command::Steer { input },
        "follow_up" => Command::FollowUp { input },
        _ => unreachable!(),
    }
}

fn state() -> Value {
    json!({"thinkingLevel":"off","isStreaming":false,"isCompacting":false,
        "steeringMode":"all","followUpMode":"all","sessionId":"fixture",
        "autoCompactionEnabled":true,"messageCount":0,"pendingMessageCount":0})
}
async fn reply(w: &mut WriteHalf<DuplexStream>, cmd: &Value) {
    let data = match cmd["type"].as_str().unwrap() {
        "prompt" => json!({"disposition":"started"}),
        "steer" | "follow_up" => json!({"disposition":"queued"}),
        "get_state" => state(),
        "get_commands" => json!({"commands":[]}),
        _ => unreachable!(),
    };
    w.write_all(&pi_rpc::codec::encode(&json!({"type":"response","id":cmd["id"],"command":cmd["type"],"success":true,"data":data}), 4096).unwrap()).await.unwrap();
}
async fn next(r: &mut JsonlReader<ReadHalf<DuplexStream>>) -> Value {
    r.next().await.unwrap().unwrap().0
}

#[tokio::test]
async fn mixed_files_and_inline_keep_wire_and_explicit_range_for_all_commands() {
    let (client, _events, _owner, peer) = attach(
        137,
        Config {
            max_writer_resident_bytes: 4096,
            ..Default::default()
        },
    );
    let data: Vec<_> = (0..(48 * 1024 + 4)).map(|i| (i % 251) as u8).collect();
    let message = "中文😀\n\"\\\r".to_owned() + &(0_u8..32).map(char::from).collect::<String>();
    let (r, mut w) = tokio::io::split(peer);
    let mut reader = JsonlReader::new(r, 256 * 1024);
    for kind in ["prompt", "steer", "follow_up"] {
        let c = client.clone();
        let expected = json!([
            {"type":"image","mimeType":"image/png","data":STANDARD.encode(&data[1..data.len()-1])},
            {"type":"image","mimeType":"image/png","data":"/w=="},
            {"type":"image","mimeType":"image/png","data":"AAE="}
        ]);
        let cmd = make_input(
            kind,
            message.clone(),
            vec![
                file_image(&data, 1, (data.len() - 2) as u64),
                file_image(&[255], 0, 1),
                InputImage {
                    mime_type: "image/png".into(),
                    source: ImageSource::Base64("AAE=".into()),
                },
            ],
        );
        let task = tokio::spawn(async move { c.command(cmd, Default::default()).await });
        let got = next(&mut reader).await;
        assert_eq!(got["type"], kind);
        assert_eq!(got["message"], message);
        assert_eq!(got["images"], expected);
        if kind == "prompt" {
            assert_eq!(got["streamingBehavior"], "followUp");
        }
        reply(&mut w, &got).await;
        assert!(task.await.unwrap().unwrap().success);
    }
}

#[tokio::test]
async fn fifteen_mib_file_uses_a_small_resident_budget() {
    const LEN: u64 = 15 * 1024 * 1024;
    let file = tempfile::tempfile().unwrap();
    file.set_len(LEN).unwrap();
    let input = InputImage {
        mime_type: "image/png".into(),
        source: ImageSource::File(FileImage {
            file,
            offset: 0,
            len: LEN,
        }),
    };
    let (c, _events, _owner, peer) = attach(
        64 * 1024,
        Config {
            max_writer_resident_bytes: 4096,
            ..Default::default()
        },
    );
    let (r, mut w) = tokio::io::split(peer);
    let mut reader = JsonlReader::new(r, 32 * 1024 * 1024);
    let task = tokio::spawn(async move {
        c.command(
            make_input("prompt", "fixture".into(), vec![input]),
            Default::default(),
        )
        .await
    });
    let got = next(&mut reader).await;
    let b64 = got["images"][0]["data"].as_str().unwrap();
    assert_eq!(b64.len(), 20 * 1024 * 1024);
    assert!(b64.as_bytes().iter().all(|b| *b == b'A'));
    reply(&mut w, &got).await;
    task.await.unwrap().unwrap();
}

#[tokio::test]
async fn outbound_none_ignores_wire_cap_but_not_memory_and_keeps_read_cap() {
    let (c, _events, mut owner, peer) = attach(
        128,
        Config {
            max_outbound_record_bytes: None,
            max_inbound_record_bytes: Some(80),
            max_writer_resident_bytes: 4096,
            ..Default::default()
        },
    );
    assert_eq!(
        c.command(
            Command::SetSessionName {
                name: "x".repeat(8192)
            },
            Default::default()
        )
        .await,
        Err(Error::Capacity("writer bytes"))
    );
    let task = tokio::spawn(async move {
        c.command(
            make_input("steer", "x".repeat(500), vec![]),
            Default::default(),
        )
        .await
    });
    let (r, mut w) = tokio::io::split(peer);
    let got = next(&mut JsonlReader::new(r, 4096)).await;
    assert_eq!(got["message"].as_str().unwrap().len(), 500);
    let oversized = json!({"type":"response","id":got["id"],"command":"steer","success":true,"data":"x".repeat(160)});
    if let Err(e) = w
        .write_all(&pi_rpc::codec::encode(&oversized, 1024).unwrap())
        .await
    {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe);
    }
    assert!(matches!(task.await.unwrap(), Err(Error::Protocol(_))));
    assert!(matches!(owner.wait_terminal().await, Error::Protocol(_)));
}

#[tokio::test]
async fn inbound_none_keeps_outbound_limit_and_accepts_large_matching_reply() {
    let (c, _events, _owner, peer) = attach(
        128,
        Config {
            max_outbound_record_bytes: Some(70),
            max_inbound_record_bytes: None,
            ..Default::default()
        },
    );
    assert!(matches!(
        c.command(
            make_input("prompt", "x".repeat(150), vec![]),
            Default::default()
        )
        .await,
        Err(Error::RecordTooLarge { limit: 70 })
    ));
    let task = tokio::spawn(async move { c.command(Command::GetState, Default::default()).await });
    let (r, mut w) = tokio::io::split(peer);
    let got = next(&mut JsonlReader::new(r, 4096)).await;
    let mut payload = state();
    payload["large"] = json!("x".repeat(9000));
    let response = json!({"type":"response","id":got["id"],"command":"get_state","success":true,"data":payload});
    w.write_all(&pi_rpc::codec::encode(&response, 16_384).unwrap())
        .await
        .unwrap();
    assert_eq!(task.await.unwrap().unwrap().data.unwrap(), payload);
}

#[tokio::test]
async fn overflow_including_padding_has_zero_writes_even_when_queue_is_full() {
    let (c, _events, owner, mut peer) = attach(
        1,
        Config {
            max_outbound_record_bytes: Some(160),
            max_pending_commands: 1,
            max_writer_records: 1,
            ..Default::default()
        },
    );
    let a = c.clone();
    let running =
        tokio::spawn(async move { a.command(Command::GetState, Default::default()).await });
    let mut byte = [0];
    peer.read_exact(&mut byte).await.unwrap();
    let file = file_image(&[0; 128], 0, 128);
    assert_eq!(
        c.command(
            make_input("follow_up", "oversize".into(), vec![file]),
            Default::default()
        )
        .await,
        Err(Error::RecordTooLarge { limit: 160 })
    );
    assert_eq!(
        c.command(Command::Abort, Default::default()).await,
        Err(Error::Capacity("pending commands"))
    );
    assert_eq!(owner.terminal_reason(), None);
    let (r, mut w) = tokio::io::split(peer);
    let mut r = JsonlReader::new(byte.as_slice().chain(r), 4096);
    let got = tokio::time::timeout(Duration::from_secs(2), r.next())
        .await
        .expect("drain first record")
        .unwrap()
        .unwrap()
        .0;
    tokio::time::timeout(Duration::from_secs(2), reply(&mut w, &got))
        .await
        .expect("send response");
    tokio::time::timeout(Duration::from_secs(2), running)
        .await
        .expect("caller response")
        .unwrap()
        .unwrap();
    drop(owner);
}

#[tokio::test(start_paused = true)]
async fn expired_queued_command_never_writes_after_the_head_unblocks() {
    let (c, _events, owner, mut peer) = attach(1, Config::default());
    let a = c.clone();
    let first = tokio::spawn(async move { a.command(Command::GetState, Default::default()).await });
    let mut first_byte = [0];
    peer.read_exact(&mut first_byte).await.unwrap();
    let b = c.clone();
    let expired = tokio::spawn(async move {
        b.command(
            Command::Abort,
            CallOptions {
                timeout: Some(Duration::from_millis(20)),
            },
        )
        .await
    });
    tokio::task::yield_now().await;
    tokio::time::advance(Duration::from_millis(21)).await;
    assert!(matches!(expired.await.unwrap(), Err(Error::NotSent(_))));
    let (r, mut w) = tokio::io::split(peer);
    let mut r = JsonlReader::new(first_byte.as_slice().chain(r), 4096);
    let a = r.next().await.unwrap().unwrap().0;
    reply(&mut w, &a).await;
    first.await.unwrap().unwrap();
    let third =
        tokio::spawn(async move { c.command(Command::GetCommands, Default::default()).await });
    let c = r.next().await.unwrap().unwrap().0;
    assert_eq!(c["type"], "get_commands");
    reply(&mut w, &c).await;
    third.await.unwrap().unwrap();
    drop(owner);
}

#[tokio::test]
async fn short_file_before_any_wire_byte_is_not_sent_and_connection_survives() {
    let (c, _events, owner, peer) = attach(137, Config::default());
    let cmd = make_input("prompt", "x".into(), vec![file_image(&[1], 0, 2)]);
    assert!(matches!(
        c.command(cmd, Default::default()).await,
        Err(Error::NotSent(_))
    ));
    assert_eq!(owner.terminal_reason(), None);
    let task = tokio::spawn(async move { c.command(Command::GetState, Default::default()).await });
    let (r, mut w) = tokio::io::split(peer);
    let got = next(&mut JsonlReader::new(r, 4096)).await;
    assert_eq!(got["type"], "get_state");
    reply(&mut w, &got).await;
    task.await.unwrap().unwrap();
}

#[tokio::test]
async fn short_file_after_a_chunk_retires_the_partial_json_stream() {
    let (c, _events, mut owner, mut peer) = attach(1024, Config::default());
    let len = 48 * 1024;
    let cmd = make_input(
        "prompt",
        "x".into(),
        vec![file_image(&vec![0; len], 0, len as u64 + 1)],
    );
    let task = tokio::spawn(async move { c.command(cmd, Default::default()).await });
    let mut raw = Vec::new();
    peer.read_to_end(&mut raw).await.unwrap();
    assert!(raw.len() > 64 * 1024);
    assert!(!raw.contains(&b'\n'));
    assert!(serde_json::from_slice::<Value>(&raw).is_err());
    assert!(matches!(task.await.unwrap(), Err(Error::OutcomeUnknown(_))));
    assert!(matches!(
        owner.wait_terminal().await,
        Error::OutcomeUnknown(_)
    ));
}

#[cfg(feature = "subprocess")]
#[tokio::test]
#[ignore = "opt-in native Pi 1.4.0; isolated offline input hook, no model"]
async fn local_pi_1_4_accepts_file_input_without_a_model_call() {
    use std::process::Stdio;
    let pi = std::env::var_os("PI_RPC_LOCAL_PI").expect("absolute path to Pi 1.4.0");
    let runtime_path = std::env::var_os("PI_RPC_LOCAL_PATH")
        .unwrap_or_else(|| "/usr/local/bin:/opt/homebrew/bin:/usr/bin:/bin".into());
    let root = tempfile::tempdir().unwrap();
    let extension = root.path().join("input.ts");
    std::fs::write(&extension, include_str!("fixtures/rpc_file_input.ts")).unwrap();
    let mut command = tokio::process::Command::new(&pi);
    command
        .env_clear()
        .env("PATH", &runtime_path)
        .env("HOME", root.path())
        .env("PI_CODING_AGENT_DIR", root.path().join("agent"))
        .current_dir(root.path());
    let version = command.arg("--version").output().await.unwrap();
    assert!(version.status.success());
    assert_eq!(
        std::str::from_utf8(&version.stdout).unwrap().trim(),
        "1.4.0"
    );
    let mut child = tokio::process::Command::new(&pi)
        .env_clear()
        .env("PATH", &runtime_path)
        .env("HOME", root.path())
        .env("PI_CODING_AGENT_DIR", root.path().join("agent"))
        .args([
            "--mode",
            "rpc",
            "--offline",
            "--no-session",
            "--no-extensions",
            "--no-skills",
            "--no-prompt-templates",
            "--no-tools",
            "-e",
        ])
        .arg(extension)
        .current_dir(root.path())
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let stdin = child.stdin.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let diagnostics = tokio::spawn(async move {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await.unwrap();
        bytes
    });
    let (client, mut events, mut owner) = PiConnection::<Pi14>::connect(
        Transport::new(stdout, stdin, "1.4.0").unwrap(),
        Config {
            max_writer_resident_bytes: 4096,
            ..Default::default()
        },
    )
    .unwrap();
    let consume_events = tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            if let Ok(pi_rpc::protocol::v1_4::Event::Known(
                pi_rpc::protocol::v1_4::KnownEvent::AgentStart,
            )) = event
            {
                panic!("offline fixture must consume input without running the agent");
            }
        }
    });
    assert!(!client.get_state().await.unwrap().is_streaming);
    for method in ["prompt", "steer", "follow_up"] {
        let response = client
            .command(
                make_input(
                    method,
                    method.into(),
                    vec![file_image(&[99, 0, 1, 2, 3, 4, 99], 1, 5)],
                ),
                Default::default(),
            )
            .await;
        assert_eq!(response.unwrap().data.unwrap()["disposition"], "handled");
    }
    owner.close().await;
    let exit = tokio::time::timeout(Duration::from_secs(3), child.wait())
        .await
        .unwrap()
        .unwrap();
    assert!(
        exit.success(),
        "stderr: {}",
        String::from_utf8_lossy(&diagnostics.await.unwrap())
    );
    consume_events.await.unwrap();
}

#[tokio::test]
async fn multiple_file_records_can_queue_without_a_separate_handle_budget() {
    use std::{
        future::{Future, poll_fn},
        task::Poll,
    };
    let (c, _events, _owner, mut peer) = attach(1, Config::default());
    let make = |text: &str| make_input("steer", text.into(), vec![file_image(&[3], 0, 1)]);
    let first_client = c.clone();
    let first = tokio::spawn(async move {
        first_client
            .command(make("first"), Default::default())
            .await
    });
    let mut byte = [0];
    peer.read_exact(&mut byte).await.unwrap();
    let mut second = Box::pin(c.command(make("second"), Default::default()));
    poll_fn(|cx| {
        assert!(
            second.as_mut().poll(cx).is_pending(),
            "second file must queue"
        );
        Poll::Ready(())
    })
    .await;
    let mut third = Box::pin(c.command(make("third"), Default::default()));
    poll_fn(|cx| {
        assert!(
            third.as_mut().poll(cx).is_pending(),
            "third file must queue"
        );
        Poll::Ready(())
    })
    .await;
    let (r, mut w) = tokio::io::split(peer);
    let mut reader = JsonlReader::new(byte.as_slice().chain(r), 4096);
    for expected in ["first", "second", "third"] {
        let got = reader.next().await.unwrap().unwrap().0;
        assert_eq!(got["message"], expected);
        reply(&mut w, &got).await;
    }
    first.await.unwrap().unwrap();
    second.await.unwrap();
    third.await.unwrap();
    let last = tokio::spawn(async move { c.command(make("again"), Default::default()).await });
    let got = reader.next().await.unwrap().unwrap().0;
    assert_eq!(got["message"], "again");
    reply(&mut w, &got).await;
    last.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn deadline_after_partial_write_retires_the_connection() {
    let (c, _events, mut owner, mut peer) = attach(1, Config::default());
    let a = c.clone();
    let running = tokio::spawn(async move {
        a.command(
            Command::GetState,
            CallOptions {
                timeout: Some(Duration::from_millis(20)),
            },
        )
        .await
    });
    let mut byte = [0];
    peer.read_exact(&mut byte).await.unwrap();
    tokio::time::advance(Duration::from_millis(21)).await;
    assert!(matches!(
        running.await.unwrap(),
        Err(Error::OutcomeUnknown(_))
    ));
    assert!(matches!(
        owner.wait_terminal().await,
        Error::OutcomeUnknown(_)
    ));
    let mut remainder = Vec::new();
    peer.read_to_end(&mut remainder).await.unwrap();
    assert!(!remainder.contains(&b'\n'));
}

#[tokio::test]
async fn more_than_128_file_ranges_can_be_queued_when_the_record_fits() {
    let (c, _events, _owner, peer) = attach(1024, Config::default());
    let files: Vec<_> = (0..129).map(|_| file_image(&[], 0, 0)).collect();
    let task = tokio::spawn(async move {
        c.command(
            make_input("prompt", "fixture".into(), files),
            Default::default(),
        )
        .await
    });
    let (r, mut w) = tokio::io::split(peer);
    let got = next(&mut JsonlReader::new(r, 32 * 1024)).await;
    assert_eq!(got["images"].as_array().unwrap().len(), 129);
    reply(&mut w, &got).await;
    task.await.unwrap().unwrap();
}
