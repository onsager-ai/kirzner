//! The owner desktop route remains closed until CSDN has a trusted grant
//! producer and independent active-account evidence.
use serde::Deserialize;
use std::io::{self, Read, Write};

pub const CALLER: &str = "chrome-extension://liicegaikemacldahcggmdehleejdiac/";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    command: Command,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Command {
    Status,
}

pub fn run(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let size = u32::from_ne_bytes(size) as usize;
    if size > 128 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut message = [0; 128];
    input.read_exact(&mut message[..size])?;
    let reply: &[u8] = match serde_json::from_slice::<Request>(&message[..size]) {
        Ok(Request {
            command: Command::Status,
        }) => br#"{"state":"blocked"}"#,
        Err(_) => br#"{"state":"rejected"}"#,
    };
    output.write_all(&(reply.len() as u32).to_ne_bytes())?;
    output.write_all(reply)?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_host_can_only_report_blocked() -> io::Result<()> {
        for (request, expected) in [
            (
                r#"{"command":"status"}"#,
                br#"{"state":"blocked"}"#.as_slice(),
            ),
            (
                r#"{"command":"claim"}"#,
                br#"{"state":"rejected"}"#.as_slice(),
            ),
            (
                r#"{"command":"claim","account":"synthetic-account","grant":"synthetic-grant"}"#,
                br#"{"state":"rejected"}"#.as_slice(),
            ),
            (
                r#"{"command":"receipt","grant":"synthetic-grant","outcome":"prepared"}"#,
                br#"{"state":"rejected"}"#.as_slice(),
            ),
            (
                r#"{"command":"status","path":"/etc/passwd"}"#,
                br#"{"state":"rejected"}"#.as_slice(),
            ),
        ] {
            let mut frame = (request.len() as u32).to_ne_bytes().to_vec();
            frame.extend_from_slice(request.as_bytes());
            let mut output = Vec::new();
            run(frame.as_slice(), &mut output)?;
            assert_eq!(output[4..], *expected);
        }
        assert!(run(129_u32.to_ne_bytes().as_slice(), Vec::new()).is_err());
        Ok(())
    }
}
