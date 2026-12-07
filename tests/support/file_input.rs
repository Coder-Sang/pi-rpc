use pi_rpc::protocol::{Command, FileImage, ImageSource, InputImage, UserInput};
use std::io::{Seek, Write};

pub fn file_image(bytes: &[u8], offset: u64, len: u64) -> InputImage {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    assert_eq!(file.stream_position().unwrap(), bytes.len() as u64);
    InputImage {
        mime_type: "image/png".into(),
        source: ImageSource::File(FileImage { file, offset, len }),
    }
}

pub fn make_input(kind: &str, message: String, images: Vec<InputImage>) -> Command {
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
