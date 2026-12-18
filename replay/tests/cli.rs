//! Exit status of the jam-replay binary.

mod common;

use common::*;
use std::{
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Command, Output},
    thread::JoinHandle,
};

const HEADER_1: &[u8] = include_bytes!("data/codec/tiny/header_1.bin");
const BLOCK: &[u8] = include_bytes!("data/codec/tiny/block.bin");

/// A state with no key-values: the root and an empty list.
fn empty_state(root: u8) -> Vec<u8> {
    [&[root; 32][..], &[0]].concat()
}

/// A temporary trace folder with genesis.bin and one step file.
struct TempTrace(PathBuf);

impl TempTrace {
    fn new(name: &str, genesis: &[u8], step: &[u8]) -> Self {
        let dir =
            std::env::temp_dir().join(format!("jam-replay-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("genesis.bin"), genesis).unwrap();
        std::fs::write(dir.join("00000001.bin"), step).unwrap();
        Self(dir)
    }

    /// The tiny codec header (with a tickets mark) and block.
    fn valid(name: &str) -> Self {
        let genesis = [HEADER_1, &empty_state(1)].concat();
        Self::new(
            name,
            &genesis,
            &[&empty_state(1)[..], BLOCK, &empty_state(2)].concat(),
        )
    }

    /// A trace with an authorizer queue of `len` bytes in its states, and no part of a block
    /// that depends on the spec.
    fn with_authorizer_queue(name: &str, len: usize) -> Self {
        let mut key = [0; 31];
        key[0] = 2;
        let queue = vec![0; len];
        let kv: &[([u8; 31], &[u8])] = &[(key, &queue)];
        let genesis = header([0; 32], 0);
        let block = [
            &header(jam_replay::trace::blake2b_256(&genesis), 1)[..],
            EMPTY_EXTRINSIC,
        ]
        .concat();
        let step = [state(GENESIS_ROOT, kv), block, state(ROOT_1, kv)].concat();
        Self::new(name, &[genesis, state(GENESIS_ROOT, kv)].concat(), &step)
    }
}

impl Drop for TempTrace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Waits for the end of the mock target. When the binary stops before it connects, the mock
/// still waits for a connection: this connection ends the wait.
fn join(handle: JoinHandle<Vec<(u8, Vec<u8>)>>, sock: &Path) {
    let _ = UnixStream::connect(sock);
    handle.join().unwrap();
}

fn run(args: &[&str], trace: Option<&Path>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jam-replay"));
    if let Some(dir) = trace {
        cmd.arg("-d").arg(dir);
    }
    cmd.args(args).output().unwrap()
}

fn status(args: &[&str], trace: Option<&Path>) -> i32 {
    run(args, trace).status.code().expect("an exit status")
}

#[test]
fn version_has_the_gp_version() {
    let out = run(&["--version"], None);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains(concat!("(GP ", jam_replay::gp_version!(), ")")),
        "{text}"
    );
}

#[test]
fn check_passes() {
    let trace = TempTrace::valid("check");
    assert_eq!(status(&["--spec", "tiny", "--check"], Some(&trace.0)), 0);
}

#[test]
fn wrong_argument_gives_no_replay() {
    let trace = TempTrace::valid("args");
    let dir = Some(trace.0.as_path());
    assert_eq!(status(&["--check"], dir), 3, "no --spec");
    assert_eq!(status(&["--spec", "big", "--check"], dir), 3);
    assert_eq!(status(&["--spec", "tiny", "--timeout", "0"], dir), 3);
    assert_eq!(
        status(&["--spec", "tiny", "--connect-timeout", "0"], dir),
        3
    );
}

#[test]
fn wrong_spec_gives_no_replay() {
    let trace = TempTrace::valid("spec");
    assert_eq!(status(&["--spec", "full", "--check"], Some(&trace.0)), 3);
    assert_eq!(status(&["--spec", "full"], Some(&trace.0)), 3);
}

#[test]
fn spec_check_with_the_authorizer_queue() {
    // 2 cores of 80 hashes: a tiny state.
    let trace = TempTrace::with_authorizer_queue("queue", 2 * 80 * 32);
    let dir = Some(trace.0.as_path());
    assert_eq!(status(&["--spec", "tiny", "--check"], dir), 0);
    for spec in ["fuzz", "full"] {
        let out = run(&["--spec", spec, "--check"], dir);
        assert_eq!(out.status.code(), Some(3), "{spec}");
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(text.contains("authorizer queue has 5120 bytes"), "{text}");
    }
}

#[test]
fn bad_trace_gives_no_replay() {
    let genesis = [HEADER_1, &empty_state(1)].concat();
    let trace = TempTrace::new("bad", &genesis, &[0xff; 40]);
    let out = run(&["--spec", "tiny"], Some(&trace.0));
    assert_eq!(out.status.code(), Some(3));
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(text.contains("00000001.bin"), "{text}");
    assert_eq!(
        status(&["--spec", "tiny"], Some(Path::new("/nonexistent"))),
        3
    );
}

#[test]
fn step_without_states_gives_a_warning() {
    let genesis = [HEADER_1, &empty_state(1)].concat();
    let block = [&header([0; 32], 1)[..], EMPTY_EXTRINSIC].concat();
    let trace = TempTrace::new("unchecked", &genesis, &block);
    let out = run(&["--spec", "tiny", "--check"], Some(&trace.0));
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(text.contains("steps without state roots: 1"), "{text}");
}

#[test]
fn output_folder_that_cannot_exist_gives_no_replay() {
    // A file in the place of a folder. The check comes before the connection: no target here.
    let trace = TempTrace::valid("output");
    let file = trace.0.join("00000001.bin");
    let sub = file.join("sub");
    let sock = trace.0.join("none.sock");
    let base = ["--spec", "tiny", "--target-sock", sock.to_str().unwrap()];
    let report = [&base[..], &["-o", sub.to_str().unwrap()]].concat();
    assert_eq!(status(&report, Some(&trace.0)), 3);
    let bench = sub.join("storage.json");
    let bench = [&base[..], &["--bench-out", bench.to_str().unwrap()]].concat();
    assert_eq!(status(&bench, Some(&trace.0)), 3);
}

#[test]
fn closed_stdout_does_not_stop_the_replay() {
    let fixture = Fixture::new("cli-stdout", true);
    let sock = fixture.sock();
    let report = fixture.dir.join("report");
    let handle = spawn(
        &sock,
        Mock::new(vec![
            Answer::Root(ROOT_1),
            Answer::Error("bad block"),
            Answer::Root(ROOT_3),
        ]),
    );
    // A pipe without a reader: each write to stdout fails.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let code = Command::new(env!("CARGO_BIN_EXE_jam-replay"))
        .args([
            "-d",
            fixture.trace_dir().to_str().unwrap(),
            "--spec",
            "tiny",
            "-v",
        ])
        .args([
            "--target-sock",
            sock.to_str().unwrap(),
            "-o",
            report.to_str().unwrap(),
        ])
        .stdout(writer)
        .status()
        .unwrap()
        .code();
    assert_eq!(code, Some(0));
    join(handle, &sock);
    assert!(report.join("report.json").exists());
}

#[test]
fn no_target_gives_no_report() {
    let trace = TempTrace::valid("target");
    let sock = trace.0.join("none.sock");
    let report = trace.0.join("report");
    let args = [
        "--spec",
        "tiny",
        "--connect-timeout",
        "1",
        "--target-sock",
        sock.to_str().unwrap(),
        "-o",
        report.to_str().unwrap(),
    ];
    assert_eq!(status(&args, Some(&trace.0)), 2);
    assert!(!report.join("report.bin").exists());
}

/// Replays the fixture against a mock target. Gives the exit status, and whether the report
/// files and the benchmark file exist.
fn replay_binary(name: &str, answers: Vec<Answer>) -> (i32, bool, bool) {
    let fixture = Fixture::new(name, true);
    let report = fixture.dir.join("report");
    let bench = fixture.dir.join("bench").join("storage.json");
    let sock = fixture.sock();
    let handle = spawn(&sock, Mock::new(answers));
    let args = [
        "--spec",
        "tiny",
        "--target-sock",
        sock.to_str().unwrap(),
        "-o",
        report.to_str().unwrap(),
        "--bench-out",
        bench.to_str().unwrap(),
    ];
    let code = status(&args, Some(&fixture.trace_dir()));
    join(handle, &sock);
    let reports = report.join("report.bin").exists() && report.join("report.json").exists();
    (code, reports, bench.exists())
}

#[test]
fn pass_gives_exit_0() {
    let answers = vec![
        Answer::Root(ROOT_1),
        Answer::Error("bad block"),
        Answer::Root(ROOT_3),
    ];
    assert_eq!(replay_binary("cli-pass", answers), (0, true, true));
}

#[test]
fn failure_gives_exit_1() {
    // A wrong root at step 1: a state difference. No benchmark file.
    let answers = vec![Answer::Root([0xee; 32])];
    assert_eq!(replay_binary("cli-fail", answers), (1, true, false));
}
