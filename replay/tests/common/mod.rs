//! A synthetic trace and a mock target, for the replay tests and the binary tests.

// Each test crate uses a different part of this module.
#![allow(dead_code)]

use jam_replay::{
    block::JamSpec,
    codec::Writer,
    protocol::{feature, frame, tag},
    replay::{run, Options},
    report::Report,
    trace::{blake2b_256, load, Hash},
};
use std::{
    io::{Read, Write},
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::Duration,
};

pub const GENESIS_ROOT: Hash = [0x10; 32];
pub const ROOT_1: Hash = [0x11; 32];
pub const ROOT_3: Hash = [0x13; 32];

pub fn header(parent: Hash, slot: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.raw(&parent);
    w.raw(&[0; 32]); // parent_state_root
    w.raw(&[0; 32]); // extrinsic_hash
    w.u32(slot);
    w.u8(0); // no epoch_mark
    w.u8(0); // no tickets_mark
    w.raw(&[0; 2]); // author_index
    w.raw(&[0; 96]); // entropy_source
    w.natural(0); // offenders_mark
    w.raw(&[0; 96]); // seal
    w.into_inner()
}

/// An empty extrinsic: tickets, preimages, guarantees, assurances, verdicts, culprits, faults.
pub const EMPTY_EXTRINSIC: &[u8] = &[0; 7];

/// The extrinsic of the tiny codec block of jam-test-vectors, with items in each list.
pub fn codec_extrinsic() -> &'static [u8] {
    let block: &'static [u8] = include_bytes!("../data/codec/tiny/block.bin");
    let header = include_bytes!("../data/codec/tiny/header_0.bin");
    &block[header.len()..]
}

pub fn state(root: Hash, keyvals: &[([u8; 31], &[u8])]) -> Vec<u8> {
    let mut w = Writer::new();
    w.raw(&root);
    w.natural(keyvals.len() as u64);
    for (key, value) in keyvals {
        w.raw(key);
        w.bytes(value);
    }
    w.into_inner()
}

pub const KEY_A: [u8; 31] = [0xaa; 31];
pub const KEY_B: [u8; 31] = [0xbb; 31];

/// A test folder with a trace of three steps:
/// 1. imports, root ROOT_1 (the block has the extrinsic of the codec block);
/// 2. fails: the pre-state root and the post-state root are equal;
/// 3. imports on block 1, root ROOT_3.
pub struct Fixture {
    pub dir: PathBuf,
    pub headers: Vec<Vec<u8>>,
    /// The blocks of the steps.
    pub blocks: Vec<Vec<u8>>,
}

impl Fixture {
    pub fn new(name: &str, with_genesis: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("jam-replay-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let trace = dir.join("trace");
        std::fs::create_dir_all(&trace).unwrap();

        let genesis = header([0; 32], 0);
        let h1 = header(blake2b_256(&genesis), 1);
        let h2 = header(blake2b_256(&h1), 2);
        let h3 = header(blake2b_256(&h1), 3);
        let kv0: &[([u8; 31], &[u8])] = &[(KEY_A, b"a0")];
        let kv1: &[([u8; 31], &[u8])] = &[(KEY_A, b"a1")];
        let kv3: &[([u8; 31], &[u8])] = &[(KEY_A, b"a3"), (KEY_B, b"b3")];
        if with_genesis {
            std::fs::write(
                trace.join("genesis.bin"),
                [genesis.clone(), state(GENESIS_ROOT, kv0)].concat(),
            )
            .unwrap();
        }
        let blocks = vec![
            [&h1[..], codec_extrinsic()].concat(),
            [&h2[..], EMPTY_EXTRINSIC].concat(),
            [&h3[..], EMPTY_EXTRINSIC].concat(),
        ];
        let steps = [
            (state(GENESIS_ROOT, kv0), state(ROOT_1, kv1)),
            (state(ROOT_1, kv1), state(ROOT_1, kv1)),
            (state(ROOT_1, kv1), state(ROOT_3, kv3)),
        ];
        for (i, ((pre, post), block)) in steps.iter().zip(&blocks).enumerate() {
            let data = [&pre[..], block, post].concat();
            std::fs::write(trace.join(format!("{:08}.bin", i + 1)), data).unwrap();
        }
        std::fs::write(trace.join("00000001.json"), "{}").unwrap();
        Self {
            dir,
            headers: vec![genesis, h1, h2, h3],
            blocks,
        }
    }

    pub fn trace_dir(&self) -> PathBuf {
        self.dir.join("trace")
    }

    pub fn sock(&self) -> PathBuf {
        self.dir.join("target.sock")
    }

    pub fn options(&self) -> Options {
        Options {
            target_sock: self.sock(),
            spec: JamSpec::Tiny,
            timeout: Duration::from_secs(1),
            connect_timeout: Duration::from_secs(5),
            link_overhead: Duration::ZERO,
            step_period: Duration::ZERO,
            max_steps: None,
            verbose: false,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The answer of the mock target to an `ImportBlock`.
#[derive(Clone)]
pub enum Answer {
    Root(Hash),
    Error(&'static str),
    /// A message of the wrong kind.
    PeerInfo,
    /// A message with this tag and payload, sent as it is.
    Raw(Vec<u8>),
    /// The answer, sent one byte at a time with this delay before each byte.
    Drip(Box<Answer>, Duration),
    /// Close the connection.
    Close,
    /// Do not answer.
    Hang,
}

pub struct Mock {
    pub features: u32,
    pub init_root: Hash,
    pub imports: Vec<Answer>,
    /// The answer to `GetState`: key-values with their length prefix. `None` closes the
    /// connection.
    pub state: Option<Vec<u8>>,
}

impl Mock {
    pub fn new(imports: Vec<Answer>) -> Self {
        let mut state = Writer::new();
        state.natural(2);
        state.raw(&KEY_A);
        state.bytes(b"a3");
        state.raw(&KEY_B);
        state.bytes(b"bad");
        Self {
            features: feature::ANCESTRY | feature::FORK,
            init_root: GENESIS_ROOT,
            imports,
            state: Some(state.into_inner()),
        }
    }
}

pub fn peer_info(features: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(1);
    w.u32(features);
    w.raw(&[0, 8, 1, 1, 2, 3]);
    w.string("mock");
    frame(tag::PEER_INFO, &[&w.into_inner()])
}

/// The bytes of an answer, or `None` when the mock closes the connection or does not answer.
fn encode(answer: &Answer, features: u32) -> Option<Vec<u8>> {
    Some(match answer {
        Answer::Root(root) => frame(tag::STATE_ROOT, &[root]),
        Answer::Error(text) => {
            let mut w = Writer::new();
            w.string(text);
            frame(tag::ERROR, &[&w.into_inner()])
        }
        Answer::PeerInfo => peer_info(features),
        Answer::Raw(msg) => [&(msg.len() as u32).to_le_bytes()[..], msg].concat(),
        Answer::Drip(answer, _) => encode(answer, features)?,
        Answer::Close => return None,
        Answer::Hang => {
            std::thread::sleep(Duration::from_secs(3));
            return None;
        }
    })
}

/// Starts the mock target. The thread gives the messages that it received: tag and payload.
pub fn spawn(sock: &Path, mock: Mock) -> JoinHandle<Vec<(u8, Vec<u8>)>> {
    let listener = UnixListener::bind(sock).unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut received = Vec::new();
        let mut imports = mock.imports.into_iter();
        loop {
            let mut prefix = [0u8; 4];
            if stream.read_exact(&mut prefix).is_err() {
                return received;
            }
            let mut msg = vec![0u8; u32::from_le_bytes(prefix) as usize];
            stream.read_exact(&mut msg).unwrap();
            received.push((msg[0], msg[1..].to_vec()));
            let answer = match msg[0] {
                tag::PEER_INFO => peer_info(mock.features),
                tag::INITIALIZE => frame(tag::STATE_ROOT, &[&mock.init_root]),
                tag::GET_STATE => match &mock.state {
                    Some(state) => frame(tag::STATE, &[state]),
                    None => return received,
                },
                tag::IMPORT_BLOCK => {
                    let answer = imports.next().expect("an answer for each import");
                    let Some(bytes) = encode(&answer, mock.features) else {
                        return received;
                    };
                    if let Answer::Drip(_, delay) = answer {
                        for byte in bytes {
                            std::thread::sleep(delay);
                            // The replay can stop to read before the end.
                            if stream.write_all(&[byte]).is_err() {
                                return received;
                            }
                        }
                        continue;
                    }
                    bytes
                }
                other => panic!("unexpected tag {other}"),
            };
            stream.write_all(&answer).unwrap();
        }
    })
}

pub fn replay(fixture: &Fixture, mock: Mock, opts: Options) -> (Report, Vec<(u8, Vec<u8>)>) {
    let trace = load(&fixture.trace_dir(), JamSpec::Tiny).unwrap();
    assert!(trace.warnings.is_empty(), "{:?}", trace.warnings);
    let handle = spawn(&fixture.sock(), mock);
    // `run` closes the connection at its end, and the mock thread then ends.
    let report = run(&trace, &opts).unwrap();
    (report, handle.join().unwrap())
}

pub fn tags(received: &[(u8, Vec<u8>)]) -> Vec<u8> {
    received.iter().map(|(tag, _)| *tag).collect()
}

pub fn steps(report: &Report) -> (u64, u64, u64, u64) {
    let target = &report.target.as_ref().unwrap().stats;
    (
        report.stats.steps,
        report.stats.imported,
        target.steps,
        target.imported,
    )
}
