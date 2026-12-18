//! The replay of a trace against a target.
//!
//! The trace gives the expected result of each step, and the tool compares the target with it.

use crate::{
    block::JamSpec,
    protocol::{
        get_state_frame, peer_info_frame, CommError, Connection, Message, PeerInfo, FUZZ_VERSION,
    },
    report::{ImportDiff, Report, ReportConfig, ReportError, TargetInfo},
    stats::Statistics,
    trace::{post_state_keyvals, Expect, Hash, Trace},
    Error,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub struct Options {
    pub target_sock: PathBuf,
    pub spec: JamSpec,
    /// The limit of each read of a part of an answer (the length prefix, then the payload). A
    /// write fails only when the target reads no data for this time.
    pub timeout: Duration,
    /// The time to wait for the socket of the target.
    pub connect_timeout: Duration,
    /// The time to subtract from each import time.
    pub link_overhead: Duration,
    /// The minimum time between the start of two steps.
    pub step_period: Duration,
    /// The maximum number of steps. `None` replays all steps.
    pub max_steps: Option<usize>,
    /// Print the import time of each step.
    pub verbose: bool,
}

/// Replays the trace. Returns the report, or an error when the run cannot make a report: the
/// connection, the handshake or `Initialize` failed.
pub fn run(trace: &Trace, opts: &Options) -> Result<Report, Error> {
    let mut conn = Connection::connect(&opts.target_sock, opts.connect_timeout, opts.timeout)
        .map_err(|e| format!("Unable to connect to {}: {e}", opts.target_sock.display()))?;

    let local_info = PeerInfo::local();
    let target_info = match conn.request(&peer_info_frame(&local_info)) {
        Ok(Message::PeerInfo(info)) => info,
        Ok(_) => return Err(format!("PeerInfo: {}", CommError::Unexpected).into()),
        Err(e) => return Err(format!("PeerInfo: {e}").into()),
    };
    handshake(&local_info, &target_info)?;

    let steps = &trace.steps[..opts.max_steps.unwrap_or(usize::MAX).min(trace.steps.len())];
    // The limit of the run in the report: u32::MAX without a limit.
    let max_steps = opts
        .max_steps
        .map_or(u32::MAX, |n| n.try_into().unwrap_or(u32::MAX));
    let config = ReportConfig::new(opts.spec, max_steps);

    let init = &trace.init;
    match conn.request(&init.frame) {
        Ok(Message::StateRoot(root)) if root == init.root => {}
        Ok(Message::StateRoot(root)) => {
            let error = state_diff(
                &mut conn,
                &init.header_hash,
                init.root,
                init.keyvals(),
                root,
            );
            let target = TargetInfo {
                info: target_info,
                stats: Statistics::default(),
            };
            return Ok(Report::new(
                config,
                Statistics::default(),
                Some(target),
                Some(error),
            ));
        }
        Ok(_) => return Err(format!("Initialize: {}", CommError::Unexpected).into()),
        Err(e) => return Err(format!("Initialize: {e}").into()),
    }

    let mut local = Statistics::default();
    let mut target = Statistics::default();
    let mut error = None;
    let mut last_start: Option<Instant> = None;
    for step in steps {
        if let Some(last_start) = last_start {
            let elapsed = last_start.elapsed();
            if elapsed < opts.step_period {
                std::thread::sleep(opts.step_period - elapsed);
            }
        }
        last_start = Some(Instant::now());

        let result = conn.timed_request(&step.frame);
        // The trace side: the trace expects an import, or, for a step without states, the
        // target imports.
        let imported = match step.expect {
            Expect::Root(_) => true,
            Expect::Failure => false,
            Expect::Unknown => matches!(result, Ok((Message::StateRoot(_), _))),
        };
        local.count(imported);
        let step_name = step.path.file_name().unwrap_or_default().to_string_lossy();

        match result {
            Ok((Message::StateRoot(root), elapsed)) => {
                let duration = elapsed.saturating_sub(opts.link_overhead);
                target.update(Some(duration));
                if opts.verbose {
                    outln!(
                        "{step_name}: imported in {:.3} ms",
                        duration.as_secs_f64() * 1e3
                    );
                }
                match step.expect {
                    Expect::Root(exp) if exp != root => {
                        error = Some(match post_state_keyvals(&step.path, opts.spec) {
                            Ok(keyvals) => {
                                state_diff(&mut conn, &step.header_hash, exp, &keyvals, root)
                            }
                            // The roots already show the fault of the target.
                            Err(e) => {
                                errln!("Warning: {e}. The report has only the state roots");
                                ReportError::root_diff(exp, root)
                            }
                        });
                    }
                    Expect::Failure => {
                        error = Some(ReportError::ImportResultDiff(ImportDiff {
                            exp: "error".into(),
                            got: "ok".into(),
                        }));
                    }
                    Expect::Root(_) | Expect::Unknown => {}
                }
            }
            Ok((Message::Error(text), _)) => {
                target.update(None);
                if opts.verbose {
                    outln!("{step_name}: rejected: {text}");
                }
                if let Expect::Root(_) = step.expect {
                    error = Some(ReportError::ImportResultDiff(ImportDiff {
                        exp: "ok".into(),
                        got: text,
                    }));
                }
            }
            Ok(_) => {
                error = Some(ReportError::Communication(
                    CommError::Unexpected.report_text(),
                ))
            }
            Err(e) => error = Some(ReportError::Communication(e.report_text())),
        }
        if error.is_some() {
            break;
        }
    }

    let target = TargetInfo {
        info: target_info,
        stats: target,
    };
    Ok(Report::new(config, local, Some(target), error))
}

/// Checks the peer info of the target, with a strict handshake: the protocol versions must be
/// equal, and the target must announce each feature of the tool.
fn handshake(local: &PeerInfo, target: &PeerInfo) -> Result<(), Error> {
    if target.fuzz_version != FUZZ_VERSION {
        return Err(format!(
            "Fuzzer protocol version mismatch: local {}, target {}",
            local.fuzz_version, target.fuzz_version
        )
        .into());
    }
    if target.jam_version != local.jam_version {
        errln!(
            "Warning: JAM version mismatch: local {}, target {}",
            local.jam_version,
            target.jam_version
        );
    }
    let missing = local.fuzz_features & !target.fuzz_features;
    if missing != 0 {
        return Err(format!(
            "The target does not announce the features 0x{missing:08x} (local 0x{:08x}, target \
             0x{:08x})",
            local.fuzz_features, target.fuzz_features
        )
        .into());
    }
    Ok(())
}

/// Gets the target state and compares it with the expected state. Without the target state, the
/// difference has only the roots.
fn state_diff(
    conn: &mut Connection,
    header_hash: &Hash,
    exp_root: Hash,
    exp_keyvals: &[u8],
    got_root: Hash,
) -> ReportError {
    match conn.request(&get_state_frame(header_hash)) {
        Ok(Message::State(got_keyvals)) => {
            ReportError::state_diff(exp_root, exp_keyvals, got_root, &got_keyvals)
                .unwrap_or_else(|_| ReportError::root_diff(exp_root, got_root))
        }
        Ok(_) | Err(_) => {
            errln!("Warning: unable to get the target state");
            ReportError::root_diff(exp_root, got_root)
        }
    }
}
