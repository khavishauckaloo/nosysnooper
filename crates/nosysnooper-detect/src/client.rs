use crate::PROTOCOL_VERSION;
use nosysnooper_core::InputMessage;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::net::UnixStream;
use std::time::Duration;

pub struct Connection {
    reader: BufReader<UnixStream>,
    stream: UnixStream,
    pub devices: usize,
}

/// Connects and performs the handshake. Failure messages are written for the
/// person using the app.
pub fn connect(path: &str) -> Result<Connection, String> {
    let stream = UnixStream::connect(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "No permission to use the input service. Add your user to the 'nosysnooper' group, then log out and in.".to_string(),
        _ => "The input service is not running (nosysnooper-input.service).".to_string(),
    })?;
    let io = |e: std::io::Error| format!("Input service error: {e}");
    stream.set_read_timeout(Some(Duration::from_secs(3))).map_err(io)?;
    let mut reader = BufReader::new(stream.try_clone().map_err(io)?);
    match read_message(&mut reader).map_err(io)? {
        Some(InputMessage::Hello { version, devices, error }) => {
            if version != PROTOCOL_VERSION {
                return Err("The input service is a different version. Reinstall NosySnooper.".into());
            }
            if let Some(e) = error {
                return Err(e);
            }
            stream.set_read_timeout(None).map_err(io)?;
            Ok(Connection { reader, stream, devices })
        }
        _ => Err("The input service did not answer correctly.".into()),
    }
}

fn read_message(r: &mut impl BufRead) -> std::io::Result<Option<InputMessage>> {
    let mut line = String::new();
    if r.by_ref().take(4096).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    serde_json::from_str(&line).map(Some).map_err(std::io::Error::other)
}

impl Connection {
    /// Handle that lets another thread end a blocking `next`.
    pub fn closer(&self) -> std::io::Result<UnixStream> {
        self.stream.try_clone()
    }

    /// `None` when the service went away.
    pub fn next_message(&mut self) -> Option<InputMessage> {
        read_message(&mut self.reader).ok().flatten()
    }
}
