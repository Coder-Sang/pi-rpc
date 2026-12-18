//! Opt-in native file input smoke and an in-memory shutdown regression.
#[cfg(any(
    feature = "pi_1_4",
    feature = "pi_1_6",
    feature = "pi_1_7",
    feature = "pi_1_8",
    feature = "pi_1_9",
    feature = "pi_1_10"
))]
#[path = "support/file_input.rs"]
mod file_input;

#[tokio::test]
#[ignore = "opt-in native Pi; isolated offline input hook, no model"]
async fn local_pi_accepts_file_input_without_a_model_call() {
    let expected =
        std::env::var("PI_RPC_LOCAL_VERSION").unwrap_or_else(|_| pi_rpc::PI_VERSION.into());
    #[cfg(any(
        feature = "pi_1_4",
        feature = "pi_1_6",
        feature = "pi_1_7",
        feature = "pi_1_8",
        feature = "pi_1_9",
        feature = "pi_1_10"
    ))]
    macro_rules! run {
        ($profile:ty, $module:ident) => {
            harness::run_native_input::<$profile>(&expected, |event| {
                matches!(
                    event,
                    pi_rpc::protocol::$module::Event::Known(
                        pi_rpc::protocol::$module::KnownEvent::AgentStart
                    )
                )
            })
            .await
        };
    }
    match expected.as_str() {
        #[cfg(feature = "pi_1_4")]
        "1.4.0" => run!(pi_rpc::Pi14, v1_4),
        #[cfg(feature = "pi_1_6")]
        "1.6.0" | "1.6.1" => run!(pi_rpc::Pi16, v1_6),
        #[cfg(feature = "pi_1_7")]
        "1.7.0" => run!(pi_rpc::Pi17, v1_7),
        #[cfg(feature = "pi_1_8")]
        "1.8.0" => run!(pi_rpc::Pi18, v1_8),
        #[cfg(feature = "pi_1_9")]
        "1.9.0" | "1.9.1" => run!(pi_rpc::Pi19, v1_9),
        #[cfg(feature = "pi_1_10")]
        "1.10.0" => run!(pi_rpc::Pi110, v1_10),
        _ => panic!(
            "unsupported or disabled test fixture version {expected}; enable the matching Pi protocol feature"
        ),
    }
}

#[cfg(any(
    feature = "pi_1_4",
    feature = "pi_1_6",
    feature = "pi_1_7",
    feature = "pi_1_8",
    feature = "pi_1_9",
    feature = "pi_1_10"
))]
mod harness {
    use super::file_input::{file_image, make_input};
    use pi_rpc::{
        Config, Error, PiConnection, PiEvents, PiProtocol, Transport,
        protocol::{FileImage, ImageSource, InputImage},
    };
    use std::time::Duration;
    use tokio::io::AsyncReadExt;

    async fn observe_terminal<P: PiProtocol>(
        mut events: PiEvents<P>,
        is_agent_start: impl Fn(P::Event) -> bool,
    ) -> Error {
        let mut terminal = None;
        while let Some(record) = events.recv().await {
            assert!(
                terminal.is_none(),
                "received a record after the terminal event"
            );
            match record {
                Ok(event) => assert!(
                    !is_agent_start(event),
                    "offline fixture must not run the agent"
                ),
                Err(reason) => terminal = Some(reason),
            }
        }
        terminal.expect("missing terminal event")
    }

    fn require_orderly_close(close: Error, terminal: Error) {
        assert_eq!(
            terminal, close,
            "event and owner termination reasons differ"
        );
        assert_eq!(
            close,
            Error::Closed,
            "file-input smoke did not close cleanly"
        );
    }

    pub async fn run_native_input<P: PiProtocol>(
        expected: &str,
        is_agent_start: impl Fn(P::Event) -> bool + Send + 'static,
    ) {
        use std::process::Stdio;
        let pi = std::env::var_os("PI_RPC_LOCAL_PI").expect("absolute path to the Pi executable");
        assert!(
            std::path::Path::new(&pi).is_absolute(),
            "PI_RPC_LOCAL_PI must be an absolute path"
        );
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
            expected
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
        let (client, events, mut owner) = PiConnection::<P>::connect(
            Transport::new(stdout, stdin, expected).unwrap(),
            Config {
                max_writer_resident_bytes: 4096,
                ..Default::default()
            },
        )
        .unwrap();
        let consume_events = tokio::spawn(observe_terminal(events, is_agent_start));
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
        let file = tempfile::tempfile().unwrap();
        let bytes = 15 * 1024 * 1024;
        file.set_len(bytes).unwrap();
        let large = client
            .command(
                make_input(
                    "prompt",
                    "large-file".into(),
                    vec![InputImage {
                        mime_type: "image/png".into(),
                        source: ImageSource::File(FileImage {
                            file,
                            offset: 0,
                            len: bytes,
                        }),
                    }],
                ),
                Default::default(),
            )
            .await
            .unwrap();
        assert_eq!(large.data.unwrap()["disposition"], "handled");
        let close = owner.close().await;
        let exit = tokio::time::timeout(Duration::from_secs(3), child.wait())
            .await
            .unwrap()
            .unwrap();
        assert!(
            exit.success(),
            "stderr: {}",
            String::from_utf8_lossy(&diagnostics.await.unwrap())
        );
        require_orderly_close(close, consume_events.await.unwrap());
    }

    #[cfg(feature = "pi_1_8")]
    async fn terminal_after_last_response(malformed: bool) -> (Error, Error) {
        use pi_rpc::{Pi18, codec::JsonlReader};
        use serde_json::json;
        use tokio::io::AsyncWriteExt;

        let (local, peer) = tokio::io::duplex(4096);
        let (read, write) = tokio::io::split(local);
        let (client, events, mut owner) = PiConnection::<Pi18>::connect(
            Transport::new(read, write, "1.8.0").unwrap(),
            Config::default(),
        )
        .unwrap();
        let consumer = tokio::spawn(observe_terminal(events, |_| false));
        let remote = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(peer);
            let mut reader = JsonlReader::new(read, 4096);
            let (command, _) = reader.next().await.unwrap().unwrap();
            let reply = json!({"type":"response","id":command["id"],
                "command":"get_messages","success":true,"data":{"messages":[]}});
            write
                .write_all(&pi_rpc::codec::encode(&reply, 4096).unwrap())
                .await
                .unwrap();
            // Wait for the owner to close stdin before injecting a late stdout event.
            assert!(reader.next().await.unwrap().is_none());
            if malformed {
                write
                    .write_all(b"{\"type\":\"message_end\"}\n")
                    .await
                    .unwrap();
            }
        });
        assert!(client.get_messages().await.unwrap().messages.is_empty());
        let close = owner.close().await;
        remote.await.unwrap();
        (close, consumer.await.unwrap())
    }

    #[cfg(feature = "pi_1_8")]
    #[tokio::test]
    async fn orderly_eof_delivers_the_expected_terminal() {
        let (close, terminal) = terminal_after_last_response(false).await;
        require_orderly_close(close, terminal);
    }

    #[cfg(feature = "pi_1_8")]
    #[tokio::test]
    #[should_panic(expected = "file-input smoke did not close cleanly")]
    async fn malformed_event_after_last_success_fails_the_smoke_check() {
        let (close, terminal) = terminal_after_last_response(true).await;
        assert!(matches!(close, Error::Protocol(_)), "{close:?}");
        require_orderly_close(close, terminal);
    }
}
