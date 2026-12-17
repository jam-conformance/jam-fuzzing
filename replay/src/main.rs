use clap::Parser;
use jam_replay::{
    block::{JamSpec, GP_VERSION},
    replay::{self, Options},
    report::Report,
    trace::{self, Expect},
    Error,
};
use std::{path::PathBuf, process::ExitCode, time::Duration};

/// Replays a JAM trace against a fuzzer protocol target. Writes the same report as polkajam-fuzz
/// in trace mode.
///
/// Exit status: 0 when the target passes the trace, 1 when the report has an error, 2 when the
/// run makes no report.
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

    /// Timeout of a target answer, in seconds
    #[arg(long, default_value_t = 30)]
    timeout: u64,

    /// Time to wait for the target socket, in seconds
    #[arg(long, default_value_t = 60)]
    connect_timeout: u64,

    /// Time to subtract from each import time, in microseconds (polkajam-fuzz uses 500)
    #[arg(long, default_value_t = 0)]
    link_overhead: u64,

    /// Minimum time between the start of two steps, in milliseconds (polkajam-fuzz uses 1000)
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

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, Error> {
    let trace = trace::load(&cli.trace_dir, cli.spec)?;
    for warning in &trace.warnings {
        eprintln!("Warning: {warning}");
    }
    let failures = trace
        .steps
        .iter()
        .filter(|s| s.expect == Expect::Failure)
        .count();
    println!(
        "Trace {}: start {}, {} steps ({failures} with an import failure), spec {}, GP {GP_VERSION}",
        cli.trace_dir.display(),
        trace.init.path.file_name().unwrap_or_default().to_string_lossy(),
        trace.steps.len(),
        cli.spec.name(),
    );
    if cli.check {
        return Ok(ExitCode::SUCCESS);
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

    std::fs::create_dir_all(&cli.report_dir)
        .map_err(|e| format!("Unable to create {}: {e}", cli.report_dir.display()))?;
    for (name, data) in [
        ("report.bin", report.encode()),
        ("report.json", report.to_json().into()),
    ] {
        let path = cli.report_dir.join(name);
        std::fs::write(&path, data)
            .map_err(|e| format!("Unable to write {}: {e}", path.display()))?;
    }
    print_report(&report);

    if report.error.is_some() {
        return Ok(ExitCode::from(1));
    }
    if let (Some(path), Some(target)) = (&cli.bench_out, &report.target) {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("Unable to create {}: {e}", dir.display()))?;
        }
        std::fs::write(path, target.to_json())
            .map_err(|e| format!("Unable to write {}: {e}", path.display()))?;
        println!("Benchmark: {}", path.display());
    }
    Ok(ExitCode::SUCCESS)
}

fn print_report(report: &Report) {
    if let Some(target) = &report.target {
        println!("\nTarget: {}", target.info);
        println!("\n{}", target.stats);
    }
    match &report.error {
        None => println!("\nResult: pass"),
        Some(error) => {
            let json = serde_json::to_string_pretty(error).unwrap_or_default();
            let mut lines: Vec<&str> = json.lines().collect();
            // A state difference can be long: the report has it all.
            if lines.len() > 20 {
                lines.truncate(20);
                lines.push("...");
            }
            println!("\nResult: fail ({})\n{}", error.kind(), lines.join("\n"));
        }
    }
}
