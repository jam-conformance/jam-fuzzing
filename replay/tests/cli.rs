//! Exit status of the jam-replay binary.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

const HEADER_1: &[u8] = include_bytes!("data/codec/tiny/header_1.bin");
const BLOCK: &[u8] = include_bytes!("data/codec/tiny/block.bin");

/// A state with no key-values: the root and an empty list.
fn state(root: u8) -> Vec<u8> {
    [&[root; 32][..], &[0]].concat()
}

/// A temporary trace folder: genesis.bin and one step, with the tiny codec header and block.
struct TempTrace(PathBuf);

impl TempTrace {
    fn new(name: &str, step: &[u8]) -> Self {
        let dir =
            std::env::temp_dir().join(format!("jam-replay-cli-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("genesis.bin"), [HEADER_1, &state(1)].concat()).unwrap();
        std::fs::write(dir.join("00000001.bin"), step).unwrap();
        Self(dir)
    }

    fn valid(name: &str) -> Self {
        Self::new(name, &[&state(1)[..], BLOCK, &state(2)].concat())
    }
}

impl Drop for TempTrace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn status(args: &[&str], trace: Option<&Path>) -> i32 {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jam-replay"));
    if let Some(dir) = trace {
        cmd.arg("-d").arg(dir);
    }
    let out = cmd.args(args).output().unwrap();
    out.status.code().expect("an exit status")
}

#[test]
fn version_has_the_gp_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_jam-replay"))
        .arg("--version")
        .output()
        .unwrap();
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
    assert_eq!(status(&["--check"], Some(&trace.0)), 3, "no --spec");
    assert_eq!(status(&["--spec", "big", "--check"], Some(&trace.0)), 3);
}

#[test]
fn wrong_spec_gives_no_replay() {
    let trace = TempTrace::valid("spec");
    assert_eq!(status(&["--spec", "full", "--check"], Some(&trace.0)), 3);
    assert_eq!(status(&["--spec", "full"], Some(&trace.0)), 3);
}

#[test]
fn bad_trace_gives_no_replay() {
    let trace = TempTrace::new("bad", &[0xff; 40]);
    assert_eq!(status(&["--spec", "tiny"], Some(&trace.0)), 3);
    assert_eq!(
        status(&["--spec", "tiny"], Some(Path::new("/nonexistent"))),
        3
    );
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
