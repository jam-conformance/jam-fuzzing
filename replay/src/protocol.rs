//! The fuzzer protocol, fuzzer side: messages and the connection to the target.
//!
//! See `protocol/README.md` and `protocol/fuzz-v1.asn` of this repository. A message has a
//! 4-byte little-endian length prefix, then a 1-byte tag and the encoded payload.

use crate::{
    block::GP_VERSION,
    codec::{Reader, Writer},
    trace::Hash,
};
use serde::Serialize;
use std::{
    fmt,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};

/// Fuzzer protocol version.
pub const FUZZ_VERSION: u8 = 1;

/// The features that the tool announces, the same as polkajam-fuzz: `feature-fork`.
pub const FEATURES: u32 = feature::FORK;

pub mod feature {
    pub const ANCESTRY: u32 = 1 << 0;
    pub const FORK: u32 = 1 << 1;
}

/// The application name that the tool announces.
pub const APP_NAME: &str = "jam-replay";

/// The maximum size of a message, as in polkajam-fuzz.
const MAX_MESSAGE_SIZE: u32 = 256 * 1024 * 1024;

pub mod tag {
    pub const PEER_INFO: u8 = 0;
    pub const INITIALIZE: u8 = 1;
    pub const STATE_ROOT: u8 = 2;
    pub const IMPORT_BLOCK: u8 = 3;
    pub const GET_STATE: u8 = 4;
    pub const STATE: u8 = 5;
    pub const ERROR: u8 = 255;
}

/// Builds a message: the length prefix, the tag and the parts of the payload.
pub fn frame(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let len = 1 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut out = Vec::with_capacity(4 + len);
    out.extend_from_slice(&(len as u32).to_le_bytes());
    out.push(tag);
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Version {
    pub major: u8,
    pub minor: u8,
    pub patch: u8,
}

impl Version {
    /// Parses `major.minor.patch`. A missing or invalid part is 0.
    pub fn parse(text: &str) -> Self {
        let mut parts = text.split('.').map(|p| p.parse().unwrap_or(0));
        Self {
            major: parts.next().unwrap_or(0),
            minor: parts.next().unwrap_or(0),
            patch: parts.next().unwrap_or(0),
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PeerInfo {
    pub fuzz_version: u8,
    pub fuzz_features: u32,
    pub jam_version: Version,
    pub app_version: Version,
    pub app_name: String,
}

impl PeerInfo {
    /// The peer info of this tool.
    pub fn local() -> Self {
        Self {
            fuzz_version: FUZZ_VERSION,
            fuzz_features: FEATURES,
            jam_version: Version::parse(GP_VERSION),
            app_version: Version::parse(env!("CARGO_PKG_VERSION")),
            app_name: APP_NAME.to_owned(),
        }
    }

    pub fn encode(&self, w: &mut Writer) {
        w.u8(self.fuzz_version);
        w.u32(self.fuzz_features);
        for v in [self.jam_version, self.app_version] {
            w.u8(v.major);
            w.u8(v.minor);
            w.u8(v.patch);
        }
        w.string(&self.app_name);
    }

    fn decode(r: &mut Reader) -> crate::codec::Result<Self> {
        let fuzz_version = r.u8()?;
        let fuzz_features = r.u32()?;
        let mut version = || -> crate::codec::Result<Version> {
            Ok(Version {
                major: r.u8()?,
                minor: r.u8()?,
                patch: r.u8()?,
            })
        };
        let jam_version = version()?;
        let app_version = version()?;
        let app_name = r.string()?;
        Ok(Self {
            fuzz_version,
            fuzz_features,
            jam_version,
            app_version,
            app_name,
        })
    }
}

impl fmt::Display for PeerInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}-{}_gp-{}",
            self.app_name, self.app_version, self.jam_version
        )
    }
}

/// A message from the target.
#[derive(Debug, PartialEq, Eq)]
pub enum Message {
    PeerInfo(PeerInfo),
    StateRoot(Hash),
    /// The key-values with their length prefix.
    State(Vec<u8>),
    Error(String),
    /// A message that the target must not send, with its tag.
    Other(u8),
}

impl Message {
    fn decode(data: &[u8]) -> crate::codec::Result<Self> {
        let mut r = Reader::new(data);
        // As polkajam-fuzz, ignore bytes after the message.
        Ok(match r.u8()? {
            tag::PEER_INFO => Message::PeerInfo(PeerInfo::decode(&mut r)?),
            tag::STATE_ROOT => Message::StateRoot(r.array()?),
            tag::STATE => {
                let start = r.pos();
                for _ in 0..r.length(31 + 1)? {
                    r.skip(31)?;
                    r.bytes()?;
                }
                Message::State(r.since(start).to_vec())
            }
            tag::ERROR => Message::Error(r.string()?),
            // Messages that only the fuzzer sends. As polkajam-fuzz, an unknown tag is a decode
            // failure.
            other @ (tag::INITIALIZE | tag::IMPORT_BLOCK | tag::GET_STATE) => Message::Other(other),
            _ => return Err(r.error("unknown message tag")),
        })
    }
}

/// A communication failure. The text is the same as in polkajam-fuzz.
#[derive(Debug)]
pub enum CommError {
    Io(io::Error),
    Timeout,
    /// The target sent a message of the wrong kind.
    Unexpected,
}

impl fmt::Display for CommError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommError::Io(e) => write!(f, "IO error: {e}"),
            CommError::Timeout => write!(f, "Timeout waiting for peer"),
            CommError::Unexpected => write!(f, "Unexpected response"),
        }
    }
}

impl std::error::Error for CommError {}

impl From<io::Error> for CommError {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => CommError::Timeout,
            _ => CommError::Io(e),
        }
    }
}

impl CommError {
    /// The text of the `communication` error of the report, as polkajam-fuzz writes it.
    pub fn report_text(&self) -> String {
        match self {
            CommError::Unexpected => self.to_string(),
            _ => format!("{self} (potential target crash)"),
        }
    }
}

/// The connection to the target.
pub struct Connection {
    stream: UnixStream,
    timeout: Duration,
    buf: Vec<u8>,
}

impl Connection {
    /// Connects to the socket. Tries again until `connect_timeout` ends, because the target can
    /// still be starting. `timeout` limits the read of the length prefix and the read of the
    /// payload of each answer, and each write.
    pub fn connect(
        path: &Path,
        connect_timeout: Duration,
        timeout: Duration,
    ) -> Result<Self, CommError> {
        // Without a representable deadline, try until the connection is made.
        let deadline = Instant::now().checked_add(connect_timeout);
        let stream = loop {
            match UnixStream::connect(path) {
                Ok(stream) => break stream,
                Err(e) if deadline.is_some_and(|d| Instant::now() >= d) => {
                    return Err(CommError::Io(e))
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        stream.set_write_timeout(Some(timeout))?;
        Ok(Self {
            stream,
            timeout,
            buf: Vec::new(),
        })
    }

    /// Fills `buf` before the timeout ends, as `timeout(read_exact)` of polkajam-fuzz. A read
    /// timeout of the socket limits only one read, so each read gets the time that remains.
    fn read_exact(
        stream: &mut UnixStream,
        mut buf: &mut [u8],
        timeout: Duration,
    ) -> Result<(), CommError> {
        let deadline = Instant::now().checked_add(timeout);
        while !buf.is_empty() {
            let remaining = match deadline {
                Some(deadline) => deadline.saturating_duration_since(Instant::now()),
                None => timeout,
            };
            if remaining.is_zero() {
                return Err(CommError::Timeout);
            }
            stream.set_read_timeout(Some(remaining))?;
            match stream.read(buf) {
                // The text of tokio, which polkajam-fuzz uses.
                Ok(0) => {
                    return Err(CommError::Io(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "early eof",
                    )))
                }
                Ok(n) => buf = &mut buf[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    fn recv(&mut self) -> Result<(), CommError> {
        let mut prefix = [0u8; 4];
        Self::read_exact(&mut self.stream, &mut prefix, self.timeout)?;
        let len = u32::from_le_bytes(prefix);
        if len > MAX_MESSAGE_SIZE {
            return Err(CommError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Message size {len} exceeds maximum {MAX_MESSAGE_SIZE}"),
            )));
        }
        self.buf.resize(len as usize, 0);
        Self::read_exact(&mut self.stream, &mut self.buf, self.timeout)
    }

    fn decode(&self) -> Result<Message, CommError> {
        Message::decode(&self.buf).map_err(|_| {
            CommError::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "Failed to decode message",
            ))
        })
    }

    /// Sends a message (with its length prefix) and reads the answer.
    pub fn request(&mut self, frame: &[u8]) -> Result<Message, CommError> {
        self.stream.write_all(frame)?;
        self.recv()?;
        self.decode()
    }

    /// Like `request`. Also gives the time from the start of the send to the end of the answer.
    pub fn timed_request(&mut self, frame: &[u8]) -> Result<(Message, Duration), CommError> {
        let start = Instant::now();
        self.stream.write_all(frame)?;
        self.recv()?;
        let elapsed = start.elapsed();
        Ok((self.decode()?, elapsed))
    }
}

/// The `GetState` message for a header hash.
pub fn get_state_frame(header_hash: &Hash) -> Vec<u8> {
    frame(tag::GET_STATE, &[header_hash])
}

/// The `PeerInfo` message for `info`.
pub fn peer_info_frame(info: &PeerInfo) -> Vec<u8> {
    let mut w = Writer::new();
    info.encode(&mut w);
    frame(tag::PEER_INFO, &[&w.into_inner()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_info_round_trip() {
        let info = PeerInfo::local();
        let frame = peer_info_frame(&info);
        assert_eq!(
            u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize,
            frame.len() - 4
        );
        assert_eq!(
            Message::decode(&frame[4..]).unwrap(),
            Message::PeerInfo(info)
        );
    }

    #[test]
    fn peer_info_example_bytes() {
        // The PeerInfo of the fuzzer example in protocol/README.md.
        let info = PeerInfo {
            fuzz_version: 1,
            fuzz_features: 2,
            jam_version: Version {
                major: 0,
                minor: 7,
                patch: 0,
            },
            app_version: Version {
                major: 0,
                minor: 1,
                patch: 25,
            },
            app_name: "fuzzer".into(),
        };
        let mut w = Writer::new();
        info.encode(&mut w);
        let mut expected = vec![1, 2, 0, 0, 0, 0, 7, 0, 0, 1, 25, 6];
        expected.extend_from_slice(b"fuzzer");
        assert_eq!(w.into_inner(), expected);
    }

    #[test]
    fn report_text() {
        assert_eq!(
            CommError::Timeout.report_text(),
            "Timeout waiting for peer (potential target crash)"
        );
        assert_eq!(CommError::Unexpected.report_text(), "Unexpected response");
    }
}
