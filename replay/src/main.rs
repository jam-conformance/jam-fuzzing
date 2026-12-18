use clap::Parser;
use jam_replay::{
    block::{JamSpec, GP_VERSION},
    errln, outln,
    replay::{self, Options},
    report::Report,
    trace::{self, Expect, Trace},
    Error,
};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

/// Replays a JAM trace against a fuzzer protocol target. Writes a fuzzer report.
///
/// Exit status:
///   0  the target passes the trace
///   1  the report has an error
///   2  no report: the connection, the handshake or Initialize fails, or a report file cannot be
///      written
///   3  no replay: an argument is wrong, or the trace does not load
#[derive(Parser)]
#[command(
    version = concat!(env!("CARGO_PKG_VERSION"), " (GP ", jam_replay::gp_version!(), ")"),
    verbatim_doc_comment
)]
struct Cli {
    /// Trace folder: genesis.bin (optional) and the step files NNNNNNNN.bin
    #[arg(short = 'd', long)]
    trace_dir: PathBuf,

    /// Spec of the trace: tiny for the jam-test-vectors traces, the spec of the GP version for the
    /// traces under reports/
    #[arg(short, long, value_enum)]
    spec: JamSpec,

    /// Unix socket of the target
    #[arg(long, default_value = "/tmp/jam_fuzz/fuzz.sock")]
    target_sock: PathBuf,

    /// Folder for report.bin and report.json
    #[arg(short = 'o', long, default_value = ".")]
    report_dir: PathBuf,

    /// Also write the target info and statistics (a benchmark file) to this file, when the target
    /// passes the trace
    #[arg(long, value_name = "FILE")]
    bench_out: Option<PathBuf>,

    /// Timeout of the read of each part of a target answer (the length prefix, then the payload),
    /// in seconds
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u64).range(1..))]
    timeout: u64,

    /// Time to wait for the target socket, in seconds
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..))]
    connect_timeout: u64,

    /// Time to subtract from each import time, in microseconds
    #[arg(long, default_value_t = 0)]
    link_overhead: u64,

    /// Minimum time between the start of two steps, in milliseconds
    #[arg(long, default_value_t = 0)]
    step_period: u64,

    /// Replay only this number of steps
    #[arg(long)]
    max_steps: Option<usize>,

    /// Load and check the trace, then stop. Do not connect to a target.
    #[arg(long)]
    check: bool,

    /// Print the import time of each step
    #[arg(short, long)]
    verbose: bool,
}

/// The report has an error.
const EXIT_FAIL: u8 = 1;
/// The run makes no report.
const EXIT_NO_REPORT: u8 = 2;
/// The replay does not start. The run says nothing about the target.
const EXIT_NO_REPLAY: u8 = 3;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            // --help and --version are not errors.
            return if e.use_stderr() {
                ExitCode::from(EXIT_NO_REPLAY)
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    let trace = match trace::load(&cli.trace_dir, cli.spec) {
        Ok(trace) => trace,
        Err(e) => {
            errln!("Error: the trace does not load: {e}");
            return ExitCode::from(EXIT_NO_REPLAY);
        }
    };
    match run(cli, trace) {
        Ok(code) => code,
        Err(e) => {
            errln!("Error: {e}");
            ExitCode::from(EXIT_NO_REPORT)
        }
    }
}

fn run(cli: Cli, trace: Trace) -> Result<ExitCode, Error> {
    for warning in &trace.warnings {
        errln!("Warning: {warning}");
    }
    let failures = trace
        .steps
        .iter()
        .filter(|s| s.expect == Expect::Failure)
        .count();
    outln!(
        "Trace {}: start {}, {} steps ({failures} with an import failure), spec {}, GP {GP_VERSION}",
        cli.trace_dir.display(),
        trace.init.path.file_name().unwrap_or_default().to_string_lossy(),
        trace.steps.len(),
        cli.spec.name(),
    );
    if cli.check {
        return Ok(ExitCode::SUCCESS);
    }
    // A folder for the output that cannot exist is a wrong argument: find it before the replay.
    let bench_dir = cli.bench_out.as_deref().and_then(Path::parent);
    for dir in std::iter::once(cli.report_dir.as_path()).chain(bench_dir) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        if let Err(e) = std::fs::create_dir_all(dir) {
            errln!("Error: unable to create {}: {e}", dir.display());
            return Ok(ExitCode::from(EXIT_NO_REPLAY));
        }
    }

    let opts = Options {
        target_sock: cli.target_sock,
        spec: cli.spec,
        timeout: Duration::from_secs(cli.timeout),
        connect_timeout: Duration::from_secs(cli.connect_timeout),
        link_overhead: Duration::from_micros(cli.link_overhead),
        step_period: Duration::from_millis(cli.step_period),
        max_steps: cli.max_steps,
        verbose: cli.verbose,
    };
    let report = replay::run(&trace, &opts)?;

    // Write the benchmark file first: after a report file exists, the exit status must come from
    // the report.
    if let (None, Some(path), Some(target)) = (&report.error, &cli.bench_out, &report.target) {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("Unable to create {}: {e}", dir.display()))?;
        }
        std::fs::write(path, target.to_json())
            .map_err(|e| format!("Unable to write {}: {e}", path.display()))?;
        outln!("Benchmark: {}", path.display());
    }
    write_report(&report, &cli.report_dir)?;
    print_report(&report);

    if report.error.is_some() {
        return Ok(ExitCode::from(EXIT_FAIL));
    }
    Ok(ExitCode::SUCCESS)
}

/// Writes report.bin and report.json. When a write fails, removes both files: the run then has
/// no report.
fn write_report(report: &Report, dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Unable to create {}: {e}", dir.display()))?;
    let files = [
        (dir.join("report.bin"), report.encode()),
        (dir.join("report.json"), report.to_json().into_bytes()),
    ];
    for (path, data) in &files {
        if let Err(e) = std::fs::write(path, data) {
            for (path, _) in &files {
                let _ = std::fs::remove_file(path);
            }
            return Err(format!("Unable to write {}: {e}", path.display()).into());
        }
    }
    Ok(())
}

fn print_report(report: &Report) {
    if let Some(target) = &report.target {
        outln!("\nTarget: {}", target.info);
        outln!("\n{}", target.stats);
    }
    match &report.error {
        None => outln!("\nResult: pass"),
        Some(error) => {
            let json = serde_json::to_string_pretty(error).unwrap_or_default();
            let mut lines: Vec<&str> = json.lines().collect();
            // A state difference can be long: the report has it all.
            if lines.len() > 20 {
                lines.truncate(20);
                lines.push("...");
            }
            outln!("\nResult: fail ({})\n{}", error.kind(), lines.join("\n"));
        }
    }
}
