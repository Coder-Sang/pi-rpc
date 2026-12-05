use super::*;

pub(super) fn command_fixtures() -> Vec<Value> {
    vec![
        json!({"type":"prompt","message":"x","streamingBehavior":"followUp","images":[{"type":"image","data":"AA==","mimeType":"image/png"}]}),
        json!({"type":"steer","message":"x"}),
        json!({"type":"follow_up","message":"x"}),
        json!({"type":"abort"}),
        json!({"type":"clear_queue"}),
        json!({"type":"new_session","parentSession":"p"}),
        json!({"type":"get_state"}),
        json!({"type":"set_model","provider":"p","modelId":"m"}),
        json!({"type":"cycle_model"}),
        json!({"type":"get_available_models"}),
        json!({"type":"set_thinking_level","level":"max"}),
        json!({"type":"cycle_thinking_level"}),
        json!({"type":"get_available_thinking_levels"}),
        json!({"type":"set_steering_mode","mode":"one-at-a-time"}),
        json!({"type":"set_follow_up_mode","mode":"all"}),
        json!({"type":"compact","customInstructions":"x"}),
        json!({"type":"set_auto_compaction","enabled":true}),
        json!({"type":"set_auto_retry","enabled":false}),
        json!({"type":"abort_retry"}),
        json!({"type":"bash","command":"x","excludeFromContext":true}),
        json!({"type":"abort_bash"}),
        json!({"type":"get_session_stats"}),
        json!({"type":"export_html","outputPath":"p"}),
        json!({"type":"switch_session","sessionPath":"p"}),
        json!({"type":"fork","entryId":"e"}),
        json!({"type":"clone"}),
        json!({"type":"get_fork_messages"}),
        json!({"type":"get_entries","since":"s"}),
        json!({"type":"get_tree"}),
        json!({"type":"get_last_assistant_text"}),
        json!({"type":"set_session_name","name":"n"}),
        json!({"type":"get_messages"}),
        json!({"type":"get_commands"}),
    ]
}

#[tokio::test]
async fn every_command_emits_the_expected_wire_name_and_casing() {
    use pi_rpc::{Config, PiConnection, Transport, codec::JsonlReader};
    use tokio::io::AsyncWriteExt;
    let (local, remote) = tokio::io::duplex(4096);
    let (r, w) = tokio::io::split(local);
    let (client, _events, _owner) = PiConnection::<super::Profile>::connect(
        Transport::new(r, w, super::PROFILE_VERSION).unwrap(),
        Config::default(),
    )
    .unwrap();
    let commands = vec![
        Command::Prompt {
            input: UserInput {
                message: "x".into(),
                images: Some(vec![InputImage {
                    mime_type: "image/png".into(),
                    source: ImageSource::Base64("AA==".into()),
                }]),
            },
            streaming_behavior: Some(StreamingBehavior::FollowUp),
        },
        Command::Steer {
            input: UserInput::text("x"),
        },
        Command::FollowUp {
            input: UserInput::text("x"),
        },
        Command::Abort,
        Command::ClearQueue,
        Command::NewSession {
            parent_session: Some("p".into()),
        },
        Command::GetState,
        Command::SetModel {
            provider: "p".into(),
            model_id: "m".into(),
        },
        Command::CycleModel,
        Command::GetAvailableModels,
        Command::SetThinkingLevel {
            level: ThinkingLevel::Max,
        },
        Command::CycleThinkingLevel,
        Command::GetAvailableThinkingLevels,
        Command::SetSteeringMode {
            mode: QueueMode::OneAtATime,
        },
        Command::SetFollowUpMode {
            mode: QueueMode::All,
        },
        Command::Compact {
            custom_instructions: Some("x".into()),
        },
        Command::SetAutoCompaction { enabled: true },
        Command::SetAutoRetry { enabled: false },
        Command::AbortRetry,
        Command::Bash {
            command: "x".into(),
            exclude_from_context: Some(true),
        },
        Command::AbortBash,
        Command::GetSessionStats,
        Command::ExportHtml {
            output_path: Some("p".into()),
        },
        Command::SwitchSession {
            session_path: "p".into(),
        },
        Command::Fork {
            entry_id: "e".into(),
        },
        Command::Clone,
        Command::GetForkMessages,
        Command::GetEntries {
            since: Some("s".into()),
        },
        Command::GetTree,
        Command::GetLastAssistantText,
        Command::SetSessionName { name: "n".into() },
        Command::GetMessages,
        Command::GetCommands,
    ];
    let fixtures = command_fixtures();
    assert_eq!(commands.len(), fixtures.len());
    let (r, mut w) = tokio::io::split(remote);
    let reader = tokio::spawn(async move {
        let mut reader = JsonlReader::new(r, 4096);
        for expected in fixtures {
            let (mut got, _) = reader.next().await.unwrap().unwrap();
            let id = got.as_object_mut().unwrap().remove("id").unwrap();
            assert_eq!(got, expected);
            let response = json!({"type":"response","id":id,"command":got["type"],"success":false,"error":"wire accepted"});
            w.write_all(&pi_rpc::codec::encode(&response, 4096).unwrap())
                .await
                .unwrap();
        }
    });
    for cmd in commands {
        assert!(matches!(
            client.command(cmd, Default::default()).await,
            Err(Error::Rejected { .. })
        ));
    }
    reader.await.unwrap();
}
