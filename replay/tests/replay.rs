//! Replays of a small synthetic trace against a mock target, one test for each outcome.

mod common;

use common::*;
use jam_replay::{
    block::JamSpec,
    codec::Reader,
    protocol::{feature, tag},
    replay::{run, Options},
    report::{ImportDiff, ReportError},
    trace::{blake2b_256, load},
};
use std::time::Duration;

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
    // No limit: u32::MAX.
    assert_eq!(report.config.max_steps, u32::MAX);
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
    assert_eq!(json["config"]["max_steps"], u32::MAX);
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
    // The end-of-file text of `read_exact` in tokio.
    let text = "IO error: early eof (potential target crash)".to_string();
    assert_eq!(report.error, Some(ReportError::Communication(text)));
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
fn slow_answer() {
    // The timeout limits the read of the whole payload, not each read: 33 bytes at 50 ms are
    // more than the timeout of 1 s.
    let fixture = Fixture::new("slow", true);
    let slow = Answer::Drip(Box::new(Answer::Root(ROOT_1)), Duration::from_millis(50));
    let (report, _) = replay(&fixture, Mock::new(vec![slow]), fixture.options());
    let text = "Timeout waiting for peer (potential target crash)".to_string();
    assert_eq!(report.error, Some(ReportError::Communication(text)));

    // 37 bytes at 5 ms come in time.
    let fixture = Fixture::new("slow-ok", true);
    let answers = vec![
        Answer::Drip(Box::new(Answer::Root(ROOT_1)), Duration::from_millis(5)),
        Answer::Error("bad block"),
        Answer::Root(ROOT_3),
    ];
    let (report, _) = replay(&fixture, Mock::new(answers), fixture.options());
    assert_eq!(report.error, None);
}

#[test]
fn unexpected_message() {
    let fixture = Fixture::new("unexpected", true);
    let mock = Mock::new(vec![Answer::PeerInfo]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let text = "Unexpected response".to_string();
    assert_eq!(report.error, Some(ReportError::Communication(text)));
    assert_eq!(steps(&report), (1, 1, 0, 0));

    // A message that only the fuzzer sends.
    let fixture = Fixture::new("unexpected-get-state", true);
    let get_state = [&[tag::GET_STATE][..], &[0; 32]].concat();
    let mock = Mock::new(vec![Answer::Raw(get_state)]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    let text = "Unexpected response".to_string();
    assert_eq!(report.error, Some(ReportError::Communication(text)));
}

/// Replays the fixture with an answer to step 2, where the trace expects an import failure.
/// Gives the report error.
fn answer_to_failure_step(name: &str, answer: Answer) -> Option<ReportError> {
    let fixture = Fixture::new(name, true);
    let mock = Mock::new(vec![Answer::Root(ROOT_1), answer, Answer::Root(ROOT_3)]);
    let (report, _) = replay(&fixture, mock, fixture.options());
    report.error
}

#[test]
fn malformed_messages() {
    // A message that does not decode ends the replay, also where an `Error` is the right
    // answer.
    let failure = Some(ReportError::Communication(
        "IO error: Failed to decode message (potential target crash)".into(),
    ));
    let cases = [
        // An error text that is not UTF-8.
        ("utf8", vec![tag::ERROR, 0x02, 0xff, 0xfe]),
        // A length prefix that is longer than necessary: 0x80 0x03 for 3.
        ("canonical", vec![tag::ERROR, 0x80, 0x03, b'b', b'a', b'd']),
        // An unknown tag.
        ("tag", vec![6]),
        // A state root that is too short.
        ("short", vec![tag::STATE_ROOT, 0x11]),
    ];
    for (name, msg) in cases {
        assert_eq!(
            answer_to_failure_step(name, Answer::Raw(msg)),
            failure,
            "{name}"
        );
    }
    // The same error text, well formed, passes.
    let ok = [&[tag::ERROR, 0x03][..], b"bad"].concat();
    assert_eq!(answer_to_failure_step("well-formed", Answer::Raw(ok)), None);
}

#[test]
fn state_diff_without_target_state() {
    // The target closes the connection at GetState: the report has only the roots.
    let fixture = Fixture::new("no-state", true);
    let wrong = [0xee; 32];
    let mock = Mock {
        state: None,
        ..Mock::new(vec![Answer::Root(wrong)])
    };
    let (report, received) = replay(&fixture, mock, fixture.options());
    assert_eq!(tags(&received), [0, 1, 3, 4]);
    let Some(ReportError::StateDiff(diff)) = &report.error else {
        panic!("not a state diff: {:?}", report.error);
    };
    assert_eq!((diff.roots.exp, diff.roots.got), (ROOT_1, wrong));
    assert!(diff.keyvals.is_empty());
}

#[test]
fn unreadable_expected_state() {
    // The step file changes after the load, so the replay cannot read the expected state. The
    // report keeps the fault that it knows: the two roots.
    let fixture = Fixture::new("unreadable", true);
    let trace = load(&fixture.trace_dir(), JamSpec::Tiny).unwrap();
    let step = fixture.trace_dir().join("00000001.bin");
    std::fs::write(&step, [0xff; 8]).unwrap();
    let wrong = [0xee; 32];
    let handle = spawn(&fixture.sock(), Mock::new(vec![Answer::Root(wrong)]));
    let report = run(&trace, &fixture.options()).unwrap();
    // No GetState: the replay has no expected state to compare.
    assert_eq!(tags(&handle.join().unwrap()), [0, 1, 3]);
    assert_eq!(report.error, Some(ReportError::root_diff(ROOT_1, wrong)));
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
    assert_eq!(r.u32().unwrap(), u32::MAX); // max_steps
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
