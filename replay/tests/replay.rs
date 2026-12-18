//! Replays of a small synthetic trace against a mock target, one test for each outcome.

use jam_replay::{
    block::JamSpec,
    codec::{Reader, Writer},
    protocol::{feature, frame, tag},
    replay::{run, Options},
    report::{ImportDiff, Report, ReportError},
    trace::{blake2b_256, load, Hash},
};
use std::{
    io::{Read, Write},
    os::unix::net::UnixListener,
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::Duration,
};

const GENESIS_ROOT: Hash = [0x10; 32];
const ROOT_1: Hash = [0x11; 32];
const ROOT_3: Hash = [0x13; 32];

fn header(parent: Hash, slot: u32) -> Vec<u8> {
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
const EMPTY_EXTRINSIC: &[u8] = &[0; 7];

/// The extrinsic of the tiny codec block of jam-test-vectors, with items in each list.
fn codec_extrinsic() -> &'static [u8] {
    let block: &'static [u8] = include_bytes!("data/codec/tiny/block.bin");
    let header = include_bytes!("data/codec/tiny/header_0.bin");
    &block[header.len()..]
}

fn state(root: Hash, keyvals: &[([u8; 31], &[u8])]) -> Vec<u8> {
    let mut w = Writer::new();
    w.raw(&root);
    w.natural(keyvals.len() as u64);
    for (key, value) in keyvals {
        w.raw(key);
        w.bytes(value);
    }
    w.into_inner()
}

const KEY_A: [u8; 31] = [0xaa; 31];
const KEY_B: [u8; 31] = [0xbb; 31];

/// A test folder with a trace of three steps:
/// 1. imports, root ROOT_1 (the block has the extrinsic of the codec block);
/// 2. fails: the pre-state root and the post-state root are equal;
/// 3. imports on block 1, root ROOT_3.
struct Fixture {
    dir: PathBuf,
    headers: Vec<Vec<u8>>,
    /// The blocks of the steps.
    blocks: Vec<Vec<u8>>,
}

impl Fixture {
    fn new(name: &str, with_genesis: bool) -> Self {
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

    fn trace_dir(&self) -> PathBuf {
        self.dir.join("trace")
    }

    fn sock(&self) -> PathBuf {
        self.dir.join("target.sock")
    }

    fn options(&self) -> Options {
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
enum Answer {
    Root(Hash),
    Error(&'static str),
    /// A message of the wrong kind.
    PeerInfo,
    /// Close the connection.
    Close,
    /// Do not answer.
    Hang,
}

struct Mock {
    features: u32,
    init_root: Hash,
    imports: Vec<Answer>,
    /// The answer to `GetState`: key-values with their length prefix.
    state: Vec<u8>,
}

impl Mock {
    fn new(imports: Vec<Answer>) -> Self {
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
            state: state.into_inner(),
        }
    }
}

fn peer_info(features: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(1);
    w.u32(features);
    w.raw(&[0, 8, 1, 1, 2, 3]);
    w.string("mock");
    frame(tag::PEER_INFO, &[&w.into_inner()])
}

/// Starts the mock target. The thread gives the messages that it received: tag and payload.
fn spawn(sock: &Path, mock: Mock) -> JoinHandle<Vec<(u8, Vec<u8>)>> {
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
                tag::GET_STATE => frame(tag::STATE, &[&mock.state]),
                tag::IMPORT_BLOCK => match imports.next().expect("an answer for each import") {
                    Answer::Root(root) => frame(tag::STATE_ROOT, &[&root]),
                    Answer::Error(text) => {
                        let mut w = Writer::new();
                        w.string(text);
                        frame(tag::ERROR, &[&w.into_inner()])
                    }
                    Answer::PeerInfo => peer_info(mock.features),
                    Answer::Close => return received,
                    Answer::Hang => {
                        std::thread::sleep(Duration::from_secs(3));
                        return received;
                    }
                },
                other => panic!("unexpected tag {other}"),
            };
            stream.write_all(&answer).unwrap();
        }
    })
}

fn replay(fixture: &Fixture, mock: Mock, opts: Options) -> (Report, Vec<(u8, Vec<u8>)>) {
    let trace = load(&fixture.trace_dir(), JamSpec::Tiny).unwrap();
    assert!(trace.warnings.is_empty(), "{:?}", trace.warnings);
    let handle = spawn(&fixture.sock(), mock);
    // `run` closes the connection at its end, and the mock thread then ends.
    let report = run(&trace, &opts).unwrap();
    (report, handle.join().unwrap())
}

fn tags(received: &[(u8, Vec<u8>)]) -> Vec<u8> {
    received.iter().map(|(tag, _)| *tag).collect()
}

fn steps(report: &Report) -> (u64, u64, u64, u64) {
    let target = &report.target.as_ref().unwrap().stats;
    (
        report.stats.steps,
        report.stats.imported,
        target.steps,
        target.imported,
    )
}

#[test]
fn pass() {
    let fixture = Fixture::new("pass", true);
    let mock = Mock::new(vec![
        Answer::Root(ROOT_1),
        Answer::Error("bad block"),
        Answer::Root(ROOT_3),
    ]);
    let (report, received) = replay(&fixture, mock, fixture.options());
    assert_eq!(report.error, None);
    assert_eq!(tags(&received), [0, 1, 3, 3, 3]);
    assert_eq!(steps(&report), (3, 2, 3, 2));
    let target = report.target.as_ref().unwrap();
    assert_eq!(target.info.app_name, "mock");
    assert!(target.stats.import_max_step >= 1);
    assert_eq!(report.config.max_steps, 3);
    assert_eq!(report.stats.import_mean, 0.0);

    // Initialize: the genesis header, the genesis key-values and an empty ancestry.
    let genesis_kv = &state(GENESIS_ROOT, &[(KEY_A, b"a0")])[32..];
    assert_eq!(
        received[1].1,
        [&fixture.headers[0][..], genesis_kv, &[0]].concat()
    );
    // ImportBlock: the block bytes of the trace.
    for (i, block) in fixture.blocks.iter().enumerate() {
        assert_eq!(received[2 + i].1, *block, "block {}", i + 1);
    }

    // The JSON has the same values as the report.
    let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
    assert_eq!(json["error"], serde_json::Value::Null);
    assert_eq!(json["target"]["stats"]["imported"], 2);
    assert_eq!(json["config"]["max_steps"], 3);
}

#[test]
fn state_root_mismatch() {
    let fixture = Fixture::new("root", true);
    let wrong = [0xee; 32];
    let mock = Mock::new(vec![
        Answer::Root(ROOT_1),
        Answer::Error("bad block"),
        Answer::Root(wrong),
    ]);
    let (report, received) = replay(&fixture, mock, fixture.options());
    assert_eq!(tags(&received), [0, 1, 3, 3, 3, 4]);
    // GetState names the header hash of block 3.
    assert_eq!(received[5].1, blake2b_256(&fixture.headers[3]));
    let Some(ReportError::StateDiff(diff)) = &report.error else {
        panic!("not a state diff: {:?}", report.error);
    };
    assert_eq!((diff.roots.exp, diff.roots.got), (ROOT_3, wrong));
    assert_eq!(diff.keyvals.len(), 1);
    assert_eq!(diff.keyvals[0].key, KEY_B);
    assert_eq!(
        (&diff.keyvals[0].diff.exp[..], &diff.keyvals[0].diff.got[..]),
        (&b"b3"[..], &b"bad"[..])
    );
    assert_eq!(steps(&report), (3, 2, 3, 2));
}

#[test]
fn rejects_a_valid_block() {
    let fixture = Fixture::new("reject", true);
    let mock = Mock::new(vec![Answer::Error("bad seal")]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let expected = ImportDiff {
        exp: "ok".into(),
        got: "bad seal".into(),
    };
    assert_eq!(report.error, Some(ReportError::ImportResultDiff(expected)));
    assert_eq!(steps(&report), (1, 1, 1, 0));
}

#[test]
fn imports_an_invalid_block() {
    let fixture = Fixture::new("accept", true);
    let mock = Mock::new(vec![Answer::Root(ROOT_1), Answer::Root(ROOT_1)]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let expected = ImportDiff {
        exp: "error".into(),
        got: "ok".into(),
    };
    assert_eq!(report.error, Some(ReportError::ImportResultDiff(expected)));
    assert_eq!(steps(&report), (2, 1, 2, 2));
}

#[test]
fn connection_closed() {
    let fixture = Fixture::new("close", true);
    let mock = Mock::new(vec![Answer::Root(ROOT_1), Answer::Close]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let Some(ReportError::Communication(text)) = &report.error else {
        panic!("not a communication error: {:?}", report.error);
    };
    assert!(text.starts_with("IO error: "), "{text}");
    assert!(text.ends_with(" (potential target crash)"), "{text}");
    // The target statistics do not count the step without an answer.
    assert_eq!(steps(&report), (2, 1, 1, 1));
}

#[test]
fn timeout() {
    let fixture = Fixture::new("timeout", true);
    let mock = Mock::new(vec![Answer::Hang]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let text = "Timeout waiting for peer (potential target crash)".to_string();
    assert_eq!(report.error, Some(ReportError::Communication(text)));
}

#[test]
fn unexpected_message() {
    let fixture = Fixture::new("unexpected", true);
    let mock = Mock::new(vec![Answer::PeerInfo]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let text = "Unexpected response".to_string();
    assert_eq!(report.error, Some(ReportError::Communication(text)));
    assert_eq!(steps(&report), (1, 1, 0, 0));
}

#[test]
fn initialize_mismatch() {
    let fixture = Fixture::new("init", true);
    let mut mock = Mock::new(vec![]);
    mock.init_root = [0xee; 32];
    let (report, received) = replay(&fixture, mock, fixture.options());
    assert_eq!(tags(&received), [0, 1, 4]);
    assert_eq!(received[2].1, blake2b_256(&fixture.headers[0]));
    let Some(ReportError::StateDiff(diff)) = &report.error else {
        panic!("not a state diff: {:?}", report.error);
    };
    assert_eq!((diff.roots.exp, diff.roots.got), (GENESIS_ROOT, [0xee; 32]));
    // KEY_A differs (a0, a3), KEY_B is missing in the expected state.
    assert_eq!(diff.keyvals.len(), 2);
    assert_eq!(steps(&report), (0, 0, 0, 0));
}

#[test]
fn missing_feature() {
    let fixture = Fixture::new("feature", true);
    let mut mock = Mock::new(vec![]);
    mock.features = feature::ANCESTRY;
    let trace = load(&fixture.trace_dir(), JamSpec::Tiny).unwrap();
    let handle = spawn(&fixture.sock(), mock);
    let error = run(&trace, &fixture.options()).expect_err("the handshake fails");
    assert!(error.to_string().contains("0x00000002"), "{error}");
    assert_eq!(tags(&handle.join().unwrap()), [0]);
}

#[test]
fn warp_sync_without_genesis() {
    let fixture = Fixture::new("warp", false);
    let mut mock = Mock::new(vec![Answer::Error("bad block"), Answer::Root(ROOT_3)]);
    mock.init_root = ROOT_1;
    let (report, received) = replay(&fixture, mock, fixture.options());
    assert_eq!(report.error, None);
    // Initialize: the header of block 1 and its post-state.
    let kv1 = &state(ROOT_1, &[(KEY_A, b"a1")])[32..];
    assert_eq!(received[1].1, [&fixture.headers[1][..], kv1, &[0]].concat());
    assert_eq!(steps(&report), (2, 1, 2, 1));
}

#[test]
fn max_steps() {
    let fixture = Fixture::new("max", true);
    let mock = Mock::new(vec![Answer::Root(ROOT_1)]);
    let opts = Options {
        max_steps: Some(1),
        ..fixture.options()
    };
    let (report, received) = replay(&fixture, mock, opts);
    assert_eq!(report.error, None);
    assert_eq!(tags(&received), [0, 1, 3]);
    assert_eq!(report.config.max_steps, 1);
}

#[test]
fn report_encoding() {
    // Decode the fields of report.bin that a reader needs first, in the order of FuzzerReport.
    let fixture = Fixture::new("encoding", true);
    let mock = Mock::new(vec![
        Answer::Root(ROOT_1),
        Answer::Error("bad block"),
        Answer::Root(ROOT_3),
    ]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let data = report.encode();
    let mut r = Reader::new(&data);
    assert_eq!(r.string().unwrap(), ""); // seed
    assert_eq!(r.u8().unwrap(), 0); // jam_spec tiny
    assert_eq!(r.u32().unwrap(), 3); // max_steps
    r.skip(2).unwrap(); // safrole, disputes
    assert_eq!((r.u8().unwrap(), r.u8().unwrap()), (255, 255)); // profile, fuzzy_profile
    assert_eq!(r.u32().unwrap(), 5); // max_work_items
    assert_eq!(r.f64().unwrap(), 0.0); // mutation_ratio
    assert_eq!(r.u32().unwrap(), 0); // max_mutations
    assert_eq!(r.u8().unwrap(), 1); // source trace
    assert!(!r.bool().unwrap()); // skip_slots
    assert!(r.string().unwrap().starts_with("jam-replay ")); // version
    assert_eq!((r.u64().unwrap(), r.u64().unwrap()), (3, 2)); // stats steps, imported
    r.skip(8 + 8 * 8).unwrap();
    assert!(r.option().unwrap()); // target
    r.skip(1 + 4 + 6).unwrap();
    assert_eq!(r.string().unwrap(), "mock");
    assert_eq!((r.u64().unwrap(), r.u64().unwrap()), (3, 2)); // target steps, imported
    r.skip(8 + 8 * 8).unwrap();
    assert!(!r.option().unwrap()); // error
    assert!(!r.option().unwrap()); // mutant_of
    assert_eq!(r.natural().unwrap(), 0); // mutations
    assert!(r.is_empty());
}
