#!/usr/bin/env python3

# Automated Fuzzing workflow. This script supports running all stages of the workflow,
# including running a single target agains the fuzzer to generate interesting traces,
# or regenerating reports for a target for a group of existing traces.
# A new version of the target is downloaded by default, unless the --skip-get argument is provided.
# The fuzzing stage can be skipped by providing the --skip-run argument.
# A fuzzing session clears the traces directory before starting, so this always contains the
# result of the last fuzzing session.
# The script can analyse that last execution, and store the trace permanently in jam-conformance
# when the flag --report-publish is provided.
# This analysis is run and possibly stored with a new timestamp each time the script is executed.
#
# The script can run in two modes:
# - local mode, which runs a single target, and is meant to be used
#   in an exploratory session to generate new traces.
# - trace mode, which runs a group of existing traces against several targets,
#   and is meant to regenerate reports for existing traces.
#
# Data organization:
# - SESSION_DATA_PATH: /tmp/jam_fuzz/{SESSION_ID} (ephemeral, cleaned up after each run)
#   Contains socket and target runtime data passed to target.py via JAM_FUZZ_DATA_PATH
# - SESSION_DIR: sessions/{SESSION_ID} (persistent)
#   Contains traces, reports, logs from the fuzzing session
# - SESSION_TARGET_SOCK: SESSION_DATA_PATH/fuzz.sock
#   Unix domain socket for fuzzer-target communication
#
# Publish / source paths:
# - --base-dir sets the parent under which traces/ and reports/ live.
#   Defaults to <jam-conformance>/reports/<GP_VERSION>.
# In --source trace mode, source traces are read from <base-dir>/traces.
# With --publish, fresh traces are copied to <base-dir>/traces and
# reports are written under <base-dir>/reports.

import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

from jam_types import ScaleBytes
from jam_types import spec
from jam_types.fuzzer import Genesis, TraceStep, FuzzerReport

# The GP versions and their tooling are in registry/gp-versions.json.
GP_VERSIONS_FILE = os.path.join(
    os.path.dirname(os.path.abspath(__file__)), "..", "registry", "gp-versions.json"
)


def load_gp_versions():
    try:
        with open(GP_VERSIONS_FILE) as f:
            return json.load(f)
    except (OSError, json.JSONDecodeError) as e:
        print(f"Error: Unable to read {GP_VERSIONS_FILE}: {e}")
        exit(1)


GP_VERSIONS = load_gp_versions()

# The default GP version is the version with "status": "current".
_current = [v for v, e in GP_VERSIONS.items() if e.get("status") == "current"]
if len(_current) != 1:
    print(f"Error: {GP_VERSIONS_FILE} must have exactly one version with status current")
    exit(1)
DEFAULT_GP_VERSION = _current[0]


def gp_version_spec(gp_version):
    """Return the default spec of a GP version: the spec of its fuzzer and traces."""
    value = GP_VERSIONS.get(gp_version, {}).get("spec")
    if value is None:
        print(f"Warning: GP {gp_version} has no spec in {GP_VERSIONS_FILE}, using fuzz")
        return "fuzz"
    return value

# GP_VERSION will be determined from the --version of the fuzzer (or jam-replay), or command line
GP_VERSION = DEFAULT_GP_VERSION

CURRENT_DIR = os.getcwd()

# Set JAM_FUZZING_DIR (the entry point to the jam-fuzzing repo) relative to the script's actual location.
SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
JAM_FUZZING_DIR = os.path.abspath(os.path.join(SCRIPT_DIR, ".."))

TARGETS_DIR = os.environ.get("JAM_FUZZ_TARGETS_DIR", f"{CURRENT_DIR}/targets")

os.makedirs(TARGETS_DIR, exist_ok=True)

# Sessions run artifacts
SESSIONS_DIR = os.environ.get("JAM_FUZZ_SESSIONS_DIR", f"{CURRENT_DIR}/sessions")

# Fuzzing session id, defaults to unix timestamp
SESSION_ID = os.environ.get("JAM_FUZZ_SESSION_ID", str(int(time.time())))

# Session dir
SESSION_DIR = os.path.join(SESSIONS_DIR, SESSION_ID)
# The directory where we store the traces for one fuzzer session
SESSION_TRACE_DIR = os.path.join(SESSION_DIR, "trace")
# The directory where we store generated report for one fuzzer session
SESSION_REPORT_DIR = os.path.join(SESSION_DIR, "report")
# The directory where we store generated logs for one fuzzer session
SESSION_LOGS_DIR = os.path.join(SESSION_DIR, "logs")
# The directory where failed traces are stored
SESSION_FAILED_TRACES_DIR = os.path.join(SESSION_DIR, "failed_traces_reports")

# Per-session ephemeral fuzz data directory (socket, target data, etc.)
SESSION_DATA_PATH = os.path.join("/tmp/jam_fuzz", SESSION_ID)
# Target unix domain socket
SESSION_TARGET_SOCK = os.path.join(SESSION_DATA_PATH, "fuzz.sock")

FUZZER_LOG_TAIL_LENGTH = 100

# Defaults for fuzzer parameters. Resolution order is:
#   CLI flag > JAM_FUZZ_* env var > hardcoded default
# The env-var lookup happens here so argparse picks it up as the default,
# meaning any explicit CLI flag still wins.
def boolean(value):
    normalized = value.strip().lower()
    if normalized in ("1", "true", "yes", "on"):
        return True
    if normalized in ("0", "false", "no", "off"):
        return False
    raise ValueError(f"expected true or false, got {value!r}")


def _env_bool(name, default=False):
    val = os.environ.get(name)
    if val is None:
        return default
    return boolean(val)


DEFAULT_MAX_STEPS = os.environ.get("JAM_FUZZ_MAX_STEPS", "1000000")
DEFAULT_STEP_PERIOD = os.environ.get("JAM_FUZZ_STEP_PERIOD", "0")
DEFAULT_MAX_WORK_ITEMS = os.environ.get("JAM_FUZZ_MAX_WORK_ITEMS", "5")
DEFAULT_VERBOSITY = os.environ.get("JAM_FUZZ_VERBOSITY", "1")
DEFAULT_REMOTE_TIMEOUT = os.environ.get("JAM_FUZZ_REMOTE_TIMEOUT", "30")
DEFAULT_SEED = os.environ.get("JAM_FUZZ_SEED")
DEFAULT_SAFROLE = _env_bool("JAM_FUZZ_SAFROLE")
DEFAULT_SKIP_SLOTS = _env_bool("JAM_FUZZ_SKIP_SLOTS")
DEFAULT_SINGLE_STEP = _env_bool("JAM_FUZZ_SINGLE_STEP")


def config_jam_spec(config_path):
    try:
        with open(config_path, "rb") as f:
            cfg = tomllib.load(f)
    except FileNotFoundError:
        print(f"Error: Fuzzer config not found: {config_path}")
        exit(1)
    except OSError as e:
        print(f"Error: Unable to read fuzzer config {config_path}: {e}")
        exit(1)
    except tomllib.TOMLDecodeError as e:
        print(f"Error: Invalid TOML in fuzzer config {config_path}: {e}")
        exit(1)

    value = cfg.get("jam_spec")
    if value is None:
        return None
    if value not in ("tiny", "fuzz", "full"):
        print(
            f"Error: Invalid jam_spec={value!r} in {config_path} (must be 'tiny', 'fuzz' or 'full')"
        )
        exit(1)
    return value


def make_dir(path, remove=True):
    """Helper function that optionally removes directory if it exists, then creates it"""
    if remove and os.path.exists(path):
        print(f"Warning: Removing existing directory: {path}")
        shutil.rmtree(path)
    # If this fails, something went wrong about the previous removal.
    os.makedirs(path)


def parse_command_line_args():
    import argparse

    parser = argparse.ArgumentParser(description="Fuzzing workflow script")
    parser.add_argument(
        "-t",
        "--targets",
        type=str,
        help="Comma separated list of targets to fuzz.",
    )
    parser.add_argument(
        "-p", "--profile", type=str, default="full", help="Fuzzing profile to use"
    )
    parser.add_argument(
        "--config",
        type=str,
        default=None,
        help="Path to polkajam-fuzz TOML config. When set, lane-defining fields come from this file and only per-session overrides are passed on the CLI.",
    )
    parser.add_argument(
        "--fuzzy-profile", type=str, default="full", help="Fuzzy service profile to use"
    )
    parser.add_argument(
        "-m",
        "--max-mutations",
        type=int,
        default=5,
        help="Maximum number of mutations to apply",
    )
    parser.add_argument(
        "-r", "--mutation-ratio", type=float, default=0.1, help="Mutation ratio to use"
    )
    parser.add_argument(
        "--skip-get", action="store_true", help="Skip the GET target phase"
    )
    parser.add_argument(
        "--skip-run",
        action="store_true",
        help="Skip the RUN target phase, which also skips fuzzing",
    )
    parser.add_argument(
        "--skip-report",
        action="store_true",
        help="Skip the REPORT phase",
    )
    parser.add_argument(
        "-s",
        "--report-depth",
        type=int,
        default=2,
        help="Report chain depth",
    )
    parser.add_argument(
        "--report-prune",
        action="store_true",
        help="Exclude stale siblings from report chain",
    )
    parser.add_argument(
        "--report-publish",
        "--publish",
        action="store_true",
        help="Publish report. Traces and reports are written under <base-dir>/{traces,reports} (default base: <jam-conformance>/reports/<GP_VERSION>). In local mode, only a session that the target fails is published.",
    )
    parser.add_argument(
        "--base-dir",
        type=str,
        default=None,
        help="Base directory under which traces/ and reports/ live. Used both to read source traces (--source trace) and to publish (--publish). Defaults to <jam-conformance>/reports/<GP_VERSION>.",
    )
    parser.add_argument(
        "-D",
        "--delete-bad-traces",
        action="store_true",
        help="Delete traces with fewer than two steps",
    )

    # Specification to use: tiny, fuzz (default) or full
    # Note: at present, 'full' may lead to errors in decoding .bin files to .json.
    parser.add_argument(
        "--spec",
        default=None,
        choices=["tiny", "fuzz", "full"],
        help="Specification to use. When --config is set, this must match jam_spec in the config file; when omitted, jam_spec is inferred from the config or defaults to the spec of the GP version in registry/gp-versions.json.",
    )

    parser.add_argument(
        "--source",
        default="local",
        choices=["local", "trace"],
        help="Source to use (default=local)",
    )

    parser.add_argument(
        "--replayer",
        default="polkajam-fuzz",
        choices=["polkajam-fuzz", "jam-replay"],
        help="Program that replays the traces in trace mode (default=polkajam-fuzz). jam-replay "
        "is the program in replay/ of this repository. It uses JAM_REPLAY_BIN when set.",
    )

    parser.add_argument(
        "--omit-log-tail",
        action="store_true",
        help="Don't print the last lines of the fuzzer log at the end",
    )

    parser.add_argument(
        "--discard-logs",
        action="store_true",
        help="Discard target and fuzzer logs in trace mode, to save space, unless an error occurs.",
    )

    parser.add_argument(
        "--first-trace",
        type=str,
        default="",
        help="In trace mode, only process this trace and others coming after it (with greater timestamp)",
    )

    parser.add_argument(
        "--trace-count",
        type=int,
        default=0,
        help="In trace mode, only process this many traces (0 means all)",
    )

    parser.add_argument(
        "--ignore-traces",
        type=str,
        default="",
        help='In trace mode, ignore these traces. Specified as a list of ids, without spaces, e.g. "1234567890,1234567891"',
    )

    parser.add_argument(
        "--parallel",
        action="store_true",
        help="Run multiple targets in parallel by launching separate processes",
    )

    parser.add_argument(
        "--seed",
        type=str,
        default=DEFAULT_SEED,
        help="Fuzzer seed: 0x followed by 64 hex characters, or any passphrase. If not specified (and JAM_FUZZ_SEED is unset), a random seed is generated.",
    )

    parser.add_argument(
        "--safrole",
        type=boolean,
        nargs="?",
        const=True,
        default=DEFAULT_SAFROLE,
        help="Enable safrole (optional value: true or false).",
    )

    parser.add_argument(
        "--skip-slots",
        type=boolean,
        nargs="?",
        const=True,
        default=DEFAULT_SKIP_SLOTS,
        help="Enable skip-slots (optional value: true or false).",
    )

    parser.add_argument(
        "--single-step",
        type=boolean,
        nargs="?",
        const=True,
        default=DEFAULT_SINGLE_STEP,
        help="Enable single-step (optional value: true or false).",
    )

    parser.add_argument(
        "--max-steps",
        type=str,
        default=DEFAULT_MAX_STEPS,
        help=f"Max fuzzer steps (default {DEFAULT_MAX_STEPS}).",
    )

    parser.add_argument(
        "--step-period",
        type=str,
        default=DEFAULT_STEP_PERIOD,
        help=f"Step period (default {DEFAULT_STEP_PERIOD}).",
    )

    parser.add_argument(
        "--max-work-items",
        type=str,
        default=DEFAULT_MAX_WORK_ITEMS,
        help=f"Max work items (default {DEFAULT_MAX_WORK_ITEMS}).",
    )

    parser.add_argument(
        "--verbosity",
        type=str,
        default=DEFAULT_VERBOSITY,
        help=f"Fuzzer verbosity (default {DEFAULT_VERBOSITY}).",
    )

    parser.add_argument(
        "--remote-timeout",
        type=str,
        default=DEFAULT_REMOTE_TIMEOUT,
        help=f"Remote timeout in seconds (default {DEFAULT_REMOTE_TIMEOUT}).",
    )

    parser.add_argument(
        "--list-targets",
        action="store_true",
        help="List all available targets and exit",
    )

    parser.add_argument(
        "--gp-version",
        type=str,
        default=None,
        help=f"Gray Paper version to use (default: auto-detect from polkajam-fuzz, fallback to {DEFAULT_GP_VERSION}; with --replayer jam-replay, the version of jam-replay, with no fallback)",
    )

    args = parser.parse_args()
    if args.replayer == "jam-replay":
        # --list-targets replays nothing: it only needs the GP version of jam-replay.
        if args.source != "trace" and not args.list_targets:
            print("Error: --replayer jam-replay works only with --source trace")
            exit(1)
        if args.config:
            print("Error: --config is a polkajam-fuzz file; jam-replay does not read it")
            exit(1)
    if not args.seed:
        args.seed = format(random.randint(0, 2**64 - 1), 'x')
    if args.config:
        config_spec = config_jam_spec(args.config)
        if config_spec is None:
            print(
                f"Error: --config {args.config} has no jam_spec; required so target.py --spec matches polkajam-fuzz config"
            )
            exit(1)
        if args.spec is None:
            args.spec = config_spec
        elif args.spec != config_spec:
            print(
                f"Error: --spec {args.spec} disagrees with jam_spec={config_spec} in {args.config}"
            )
            exit(1)
    # Without --spec and --config, main() takes the spec of the GP version.
    return args


def polkajam_fuzz_bin():
    bin_path = os.environ.get("POLKAJAM_FUZZ_BIN", "polkajam-fuzz")
    # If it's not a path (no separators), resolve it via PATH
    if os.sep not in bin_path:
        resolved = shutil.which(bin_path)
        if resolved is None:
            print(f"Error: POLKAJAM_FUZZ_BIN '{bin_path}' not found in PATH.")
            exit(1)
        return resolved
    if not os.path.isfile(bin_path):
        print(f"Error: POLKAJAM_FUZZ_BIN '{bin_path}' is not a valid file.")
        exit(1)
    if not os.access(bin_path, os.X_OK):
        print(f"Error: POLKAJAM_FUZZ_BIN '{bin_path}' is not executable.")
        exit(1)
    return bin_path


# The jam-replay crate of this repository.
JAM_REPLAY_MANIFEST = os.path.join(JAM_FUZZING_DIR, "replay", "Cargo.toml")

# The exit status of jam-replay when the report has an error.
JAM_REPLAY_FAIL = 1
# The exit status of jam-replay when the replay does not start: an argument is wrong, or the
# trace does not load (for example, a trace of another GP version or spec).
JAM_REPLAY_NO_REPLAY = 3


class TraceNotReplayed(Exception):
    """jam-replay did not replay the trace. The run says nothing about the target."""


def jam_replay_cmd():
    """The command that runs jam-replay: JAM_REPLAY_BIN, or `cargo run` on replay/."""
    bin_path = os.environ.get("JAM_REPLAY_BIN")
    if bin_path:
        # As POLKAJAM_FUZZ_BIN: a name without a separator is resolved via PATH.
        if os.sep not in bin_path:
            resolved = shutil.which(bin_path)
            if resolved is None:
                print(f"Error: JAM_REPLAY_BIN '{bin_path}' not found in PATH.")
                exit(1)
            return [resolved]
        if not (os.path.isfile(bin_path) and os.access(bin_path, os.X_OK)):
            print(f"Error: JAM_REPLAY_BIN '{bin_path}' is not an executable file.")
            exit(1)
        return [bin_path]
    if shutil.which("cargo") is None:
        print("Error: cargo not found. Install Rust, or set JAM_REPLAY_BIN to a jam-replay binary.")
        exit(1)
    return ["cargo", "run", "--release", "--quiet", "--manifest-path", JAM_REPLAY_MANIFEST, "--"]


def build_jam_replay():
    """Build jam-replay before the first trace, unless JAM_REPLAY_BIN is set."""
    if os.environ.get("JAM_REPLAY_BIN"):
        jam_replay_cmd()  # Check the binary.
        return
    if shutil.which("cargo") is None:
        print("Error: cargo not found. Install Rust, or set JAM_REPLAY_BIN to a jam-replay binary.")
        exit(1)
    print("Building jam-replay")
    cmd = ["cargo", "build", "--release", "--quiet", "--manifest-path", JAM_REPLAY_MANIFEST]
    if subprocess.run(cmd, check=False).returncode != 0:
        print("Error: Unable to build jam-replay")
        exit(1)


def replayer_cmd(replayer):
    """The command of the program that replays traces."""
    return jam_replay_cmd() if replayer == "jam-replay" else [polkajam_fuzz_bin()]


def replayer_gp_version(replayer):
    """Get GP version from the --version output of polkajam-fuzz or jam-replay.
    Expected format: 'polkajam-fuzz 0.1.26 (GP 0.7.1)'
    Returns the GP version, or None if parsing fails."""
    try:
        print(f"Getting GP version from {replayer}")
        result = subprocess.run(
            replayer_cmd(replayer) + ["--version"],
            text=True,
            capture_output=True,
            check=False,
        )
        if result.returncode == 0:
            # Try to extract GP version from output like "polkajam-fuzz 0.1.26 (GP 0.7.1)"
            match = re.search(r'\(GP\s+([\d.]+)\)', result.stdout)
            if match:
                gp_version = match.group(1)
                print(f"Detected GP version from {replayer}: {gp_version}")
                return gp_version
        print(f"Warning: Could not parse GP version from {replayer} --version output")
    except Exception as e:
        print(f"Warning: Failed to get GP version from {replayer}: {e}")
    return None


def get_gp_version_from_fuzzer():
    """Get GP version from polkajam-fuzz --version.
    Returns the GP version or DEFAULT_GP_VERSION if parsing fails."""
    gp_version = replayer_gp_version("polkajam-fuzz")
    if gp_version is None:
        print(f"Using default GP version: {DEFAULT_GP_VERSION}")
        return DEFAULT_GP_VERSION
    return gp_version


def fuzzer_run(args, log_file):
    return run_logged([polkajam_fuzz_bin()] + args, log_file)


def run_logged(cmd, log_file):
    """Run a fuzzer or replayer command, with its output in log_file."""
    print(f"Running command: {' '.join(cmd)}")
    print(f"Fuzzer output will be written to: {log_file}")

    log = open(log_file, "w")
    return subprocess.run(
        cmd,
        check=False,
        text=True,
        stdout=log,
        stderr=subprocess.STDOUT,
    )


def run_fuzzer_local_mode(args, log_file):
    """
    Run `polkajam-fuzz` with local source with the provided arguments.
    """
    fuzzer_args = [
        "--seed",
        args.seed,
        "--trace-dir",
        SESSION_TRACE_DIR,
        "--target-sock",
        SESSION_TARGET_SOCK,
    ]
    if args.config:
        print(f"Using polkajam-fuzz config: {args.config}")
        fuzzer_args += [
            "--config",
            args.config,
        ]
    else:
        fuzzer_args += [
            "--source",
            args.source,
            "--max-steps",
            args.max_steps,
            "--step-period",
            args.step_period,
            "--safrole",
            "true" if args.safrole else "false",
            "--skip-slots",
            "true" if args.skip_slots else "false",
            "--max-work-items",
            args.max_work_items,
            "--single-step",
            "true" if args.single_step else "false",
            "--profile",
            args.profile,
            "--fuzzy-profile",
            args.fuzzy_profile,
            "--mutation-ratio",
            str(args.mutation_ratio),
            "--max-mutations",
            str(args.max_mutations),
            "--verbosity",
            args.verbosity,
            "--remote-timeout",
            args.remote_timeout,
            "--jam-spec",
            args.spec,
            "--pvm-interpreter-backend",
        ]

    result = fuzzer_run(fuzzer_args, log_file)
    if result.returncode == 0:
        print("Fuzzer completed successfully.")
    else:
        print(f"Fuzzer completed with error code: {result.returncode}")
    print(f"Check {log_file} for detailed output.")


def run_fuzzer_trace_mode(args, target, trace_dir, log_file):
    """
    Replay one trace against the target, with polkajam-fuzz ('trace' source) or jam-replay.
    """
    # Grab the original trace session id
    original_session_id = os.path.basename(trace_dir)

    # Copy the original trace folder to the "session_dir/trace/original_session_id"
    input_trace_dir = os.path.join(SESSION_DIR, "trace", original_session_id)
    shutil.copytree(trace_dir, input_trace_dir)

    if args.replayer == "jam-replay":
        # The exit status of jam-replay is 0 for a pass, 1 for a report with an error, 2 for a
        # run without a report and 3 when the replay does not start. It writes its report to an
        # empty folder. Only a report with an error goes to the trace folder, where the failure
        # handling below looks for report.bin.
        report_dir = os.path.join(SESSION_DIR, "replay", original_session_id)
        shutil.rmtree(report_dir, ignore_errors=True)
        cmd = jam_replay_cmd() + [
            "--trace-dir",
            input_trace_dir,
            "--spec",
            args.spec,
            "--target-sock",
            SESSION_TARGET_SOCK,
            "--report-dir",
            report_dir,
        ]
        result = run_logged(cmd, log_file)
        if result.returncode == JAM_REPLAY_NO_REPLAY:
            raise TraceNotReplayed(f"jam-replay did not replay the trace. Check {log_file}.")
        # A report.bin of the source folder is not a result of this run.
        stale_report = os.path.join(input_trace_dir, "report.bin")
        if os.path.exists(stale_report):
            os.remove(stale_report)
        if result.returncode == JAM_REPLAY_FAIL:
            shutil.copy(os.path.join(report_dir, "report.bin"), input_trace_dir)
    else:
        result = run_polkajam_fuzz_trace_mode(args, input_trace_dir, log_file)

    report_missing = False
    if result.returncode == 0:
        print("Fuzzer completed successfully.")
    else:
        print(f"Fuzzer completed with error code: {result.returncode}")
        failed_trace_dir = os.path.join(
            SESSION_FAILED_TRACES_DIR, target, original_session_id
        )
        shutil.copytree(input_trace_dir, failed_trace_dir)

        # Remove all files except report.bin from this directory
        for f in os.listdir(failed_trace_dir):
            if f != "report.bin":
                os.remove(os.path.join(failed_trace_dir, f))

        # Processing report.bin if it exists
        report_missing = not process_report_file(failed_trace_dir, failed_trace_dir)

    print(f"Check {log_file} for detailed output.")
    return [result, report_missing]


def run_polkajam_fuzz_trace_mode(args, input_trace_dir, log_file):
    """Replay the trace in input_trace_dir with polkajam-fuzz. Its output replaces the folder."""
    fuzzer_args = [
        "--seed",
        args.seed,
        "--source",
        "trace",
        "--trace-dir",
        input_trace_dir,
        "--target-sock",
        SESSION_TARGET_SOCK,
        "--max-mutations",
        "0",
        "--trace-traces",
    ]
    if args.config:
        print(f"Using polkajam-fuzz config: {args.config}")
        fuzzer_args += [
            "--config",
            args.config,
        ]
    else:
        fuzzer_args += [
            "--verbosity",
            args.verbosity,
            "--jam-spec",
            args.spec,
            "--pvm-interpreter-backend",
        ]

    result = fuzzer_run(fuzzer_args, log_file)

    # This is the name assigned to output traces by polkajam-fuzz when using `trace-traces`
    # (I.e. the input_trace_dir name with `_new` suffix)
    output_trace_dir = f"{input_trace_dir}_new"

    # Rename output trace dir using input trace dir name
    shutil.rmtree(input_trace_dir)
    shutil.move(output_trace_dir, input_trace_dir)
    return result


def wait_for_target_sock(target_process):
    # Do not probe with connect()+close: polkajam-fuzz --source remote treats
    # a peer that disconnects before PeerInfo as fatal.
    socket_wait_timeout = 20
    socket_wait_start = time.time()
    while True:
        if target_process.poll() is not None:
            print("Error: Target process terminated before creating socket.")
            exit(1)
        if time.time() - socket_wait_start > socket_wait_timeout:
            print(
                f"Error: Target socket {SESSION_TARGET_SOCK} was not ready within {socket_wait_timeout} seconds."
            )
            exit(1)
        if os.access(SESSION_TARGET_SOCK, os.R_OK | os.W_OK):
            return
        time.sleep(0.1)


def run_target(target, log_file, target_spec):
    """Run the target"""
    print(f"* Running target: {target}")

    # Clean up ephemeral data directory from previous runs (target.py will also do this)
    # This ensures a fresh state even if target.py subprocess fails to clean up
    try:
        shutil.rmtree(SESSION_DATA_PATH)
        print(f"Cleaned up ephemeral data directory: {SESSION_DATA_PATH}")
    except FileNotFoundError:
        pass

    target_command = [
        os.path.join(JAM_FUZZING_DIR, "scripts/target.py"),
        "--spec",
        target_spec,
        "run",
        target,
        "--container-name",
        f"{target}-{SESSION_ID}"
    ]
    print(f"Starting target with command: {' '.join(target_command)}")

    # Redirect target output to a log file
    print(f"Target output will be written to: {log_file}")

    with open(log_file, "w") as target_log:
        # Set up environment variables for the subprocess
        env = os.environ.copy()
        env["JAM_FUZZ_TARGETS_DIR"] = TARGETS_DIR
        env["JAM_FUZZ_DATA_PATH"] = SESSION_DATA_PATH
        target_process = subprocess.Popen(
            target_command,
            stdin=subprocess.DEVNULL,
            stdout=target_log,
            stderr=subprocess.STDOUT,
            text=True,
            env=env,
        )
    target_pid = target_process.pid
    print(f"Target started with PID: {target_pid}")

    wait_for_target_sock(target_process)

    print(f"Target socket {SESSION_TARGET_SOCK} is ready.")
    return [target_process, target_pid if target_process else None]


def dump_logs(log_file, tail=None):
    """Dump the contents of a log file to the console"""
    print(f"Dumping contents of log file: {log_file}")
    if os.path.exists(log_file):
        with open(log_file, "r") as log:
            lines = log.readlines()
            if tail is not None:
                lines = lines[-tail:]
            for line in lines:
                print(line, end="")
    else:
        print(f"Log file {log_file} does not exist.")


def clean_up(target_process, target_pid):
    """Terminate the target process"""
    if target_process is not None:
        print(f"* Terminating target process with PID: {target_pid}")
        target_process.terminate()
        try:
            target_process.wait(timeout=5)
            print("Target process terminated successfully")
        except subprocess.TimeoutExpired:
            print("Target process did not terminate within timeout, killing it")
            target_process.kill()


def decode_file_to_json(input_file, type, output_file):
    if type == "Genesis":
        subsystem_type = Genesis
    elif type == "TraceStep":
        subsystem_type = TraceStep
    elif type == "FuzzerReport":
        subsystem_type = FuzzerReport
    else:
        raise ValueError(f"Unknown decoding type: {type}")

    with open(input_file, "rb") as file:
        blob = file.read()

    scale_bytes = ScaleBytes(blob)
    dump = subsystem_type(data=scale_bytes)
    decoded = dump.decode()
    with open(output_file, "w") as file:
        json.dump(decoded, file, indent=4)


def generate_report(report_depth, report_prune):
    """Generate a report from the traces collected"""

    if not os.path.exists(SESSION_TRACE_DIR):
        print(f"Error: Traces directory does not exist: {SESSION_TRACE_DIR}")
        print("You may want to run the session first")
        exit(1)

    print("-----------------------------------------------")
    print("Generating report from traces...")
    print(f"* Report dir: {SESSION_REPORT_DIR}")
    print(f"* Traces dir: {SESSION_TRACE_DIR}")
    print(f"  - depth {report_depth}")
    print(f"  - prune {report_prune}")
    print("-----------------------------------------------")
    print("")

    step_files = [
        f for f in os.listdir(SESSION_TRACE_DIR) if re.match(r"\d{8}\.bin$", f)
    ]
    step_files.sort(reverse=True)
    if "genesis.bin" in os.listdir(SESSION_TRACE_DIR):
        step_files.append("genesis.bin")

    head_ancestry_depth = 0
    parent_hash = ""

    tmp_file_obj = tempfile.NamedTemporaryFile(mode="w+b", delete=False)
    tmp_file = tmp_file_obj.name
    tmp_file_obj.close()

    # Traverse the files from the most recent to the oldest.
    for f in step_files:
        input_file = os.path.join(SESSION_TRACE_DIR, f)
        print(f"* Processing: {input_file}")

        if f == "genesis.bin":
            type = "Genesis"
        else:
            type = "TraceStep"

        try:
            decode_file_to_json(input_file, type, tmp_file)
        except Exception as e:
            print(f"Error converting {f} to JSON: {e}")
            continue

        # If `report-prune` option is enabled, we require the final output to
        # be a linear series of blocks, in which each step holds the parent
        # block of the following step.
        if type != "Genesis":
            with open(tmp_file, "r") as json_file:
                try:
                    data = json.load(json_file)
                except Exception as e:
                    print(f"Error loading JSON from {tmp_file}: {e}")
                    continue

            curr_parent_hash = data.get("block", {}).get("header", {}).get("parent", "")

            # For the first file, initialize parent_root
            if curr_parent_hash == parent_hash:
                if report_prune:
                    print(f"Skipping sibling {f}")
                    continue
            else:
                head_ancestry_depth += 1
                parent_hash = curr_parent_hash

        shutil.copy(input_file, SESSION_REPORT_DIR)
        output_file = os.path.join(SESSION_REPORT_DIR, f"{f[:-4]}.json")
        shutil.copy(tmp_file, output_file)

        if head_ancestry_depth >= report_depth:
            break

    if os.path.exists(tmp_file):
        os.remove(tmp_file)

    process_report_file(SESSION_TRACE_DIR, SESSION_REPORT_DIR)


def process_report_file(source_dir, dest_dir):
    """Process report.bin if it exists. Returns True if successful."""
    print("* Processing report.bin if it exists")
    if "report.bin" in os.listdir(source_dir):
        input_file = os.path.join(source_dir, "report.bin")

        try:
            print(f"Creating report.json file in {dest_dir}")
            decode_file_to_json(
                input_file, "FuzzerReport", os.path.join(dest_dir, "report.json")
            )
        except Exception as e:
            print(f"Error converting {input_file} to JSON: {e}")

        if source_dir != dest_dir:
            print(f"Copying {input_file} to {dest_dir}")
            shutil.copy(input_file, dest_dir)
        return True
    else:
        print(f"Warning: report.bin not found in {source_dir}, skipping decode")
        return False


def publish_report_traces(traces_dest):
    print("* Publish report traces")
    dest_dir = os.path.join(traces_dest, SESSION_ID)
    make_dir(dest_dir)
    for f in os.listdir(SESSION_REPORT_DIR):
        if not (
            re.match(r"\d{8}\.(bin|json)$", f) or re.match(r"genesis\.(bin|json)$", f)
        ):
            print(f"Skipping non-trace file {f}")
            continue
        print(f"Copying trace file {f} to {dest_dir}")
        shutil.copy(os.path.join(SESSION_REPORT_DIR, f), dest_dir)
    print(f"Traces copied to {dest_dir}")


def publish_report_report(reports_dest, target):
    print("* Publish report")
    dest_dir = os.path.join(reports_dest, target, SESSION_ID)
    make_dir(dest_dir)

    for f in os.listdir(SESSION_REPORT_DIR):
        if f not in ["report.bin", "report.json"]:
            continue
        print(f"Copying report file {f} to {dest_dir}")
        shutil.copy(os.path.join(SESSION_REPORT_DIR, f), dest_dir)
    print(f"Reports copied to {dest_dir}")


def session_report():
    """Return the decoded report.json of the session, or None if there is none."""
    report_file = os.path.join(SESSION_REPORT_DIR, "report.json")
    if not os.path.exists(report_file):
        return None
    with open(report_file) as f:
        return json.load(f)


def report_steps(report):
    """Return (steps, max_steps) of a session report."""
    steps = report.get("stats", {}).get("steps", 0)
    max_steps = report.get("config", {}).get("max_steps")
    return steps, max_steps


def session_result(report):
    """Classify a local session as "pass", "fail", "incomplete" or "missing".

    A session that stops early (for example on SIGINT) also has no error, so a
    pass also requires that the session reached its max_steps.
    """
    if report is None:
        return "missing"
    if report.get("error") is not None:
        return "fail"
    steps, max_steps = report_steps(report)
    if max_steps is None or steps < max_steps:
        return "incomplete"
    return "pass"


LANE_RESULT_SYMBOLS = {"pass": "🟢", "fail": "🔴", "missing": "💀"}


def record_lane_result(args, target, result, report):
    """Append the result of a --config run to <gp>/lanes/<target>.txt."""
    lanes_parent = os.path.dirname(args.report_dir.rstrip(os.sep)) or "."
    lanes_dir = os.path.join(lanes_parent, "lanes")
    os.makedirs(lanes_dir, exist_ok=True)
    lane_file = os.path.join(lanes_dir, f"{target}.txt")

    lane = os.path.splitext(os.path.basename(args.config))[0]
    line = f"{LANE_RESULT_SYMBOLS[result]} {lane} {SESSION_ID} seed={args.seed}"
    if report is not None:
        steps, max_steps = report_steps(report)
        line += f" steps={steps}/{max_steps}"

    new_file = not os.path.exists(lane_file)
    with open(lane_file, "a") as f:
        if new_file:
            f.write(f"Lane results for {target}\n")
            f.write("=" * 50 + "\n")
        f.write(line + "\n")
    print(f"* Lane result recorded in {lane_file}: {line}")


def publish_report(target, traces_dest, reports_dest):
    print("* Publishing report")
    if not os.path.exists(SESSION_REPORT_DIR):
        print(f"Error: Traces directory does not exist: {SESSION_REPORT_DIR}")
        print("You may want to run the session first")
        exit(1)
    print(f"* Traces destination: {traces_dest}")
    print(f"* Reports destination: {reports_dest}")
    publish_report_traces(traces_dest)
    publish_report_report(reports_dest, target)


def run_local_workflow(args, target):
    print("")
    print("==================================================")
    print(f"Running fuzzer local workflow for {target}")
    print("==================================================")
    print("")

    if target == "all":
        print("Error: Can only use target 'all' when source is 'trace'.")
        exit(1)

    make_dir(SESSION_TRACE_DIR, remove=True)
    make_dir(SESSION_LOGS_DIR)

    target_log_file = os.path.join(SESSION_LOGS_DIR, f"target_{target}.log")
    fuzzer_log_file = os.path.join(SESSION_LOGS_DIR, f"fuzzer_{target}.log")

    # A lane run (--config) records a result also when the run stops before it
    # has a report, for example when the target never makes its socket or the
    # fuzzer run raises. That result is "missing". A stop request (SIGINT)
    # gives no result.
    record_lane = args.config and args.report_publish and not args.skip_report
    result, report = "missing", None
    try:
        [target_process, target_pid] = run_target(target, target_log_file, args.spec)
        if target_process is None and target_pid == -1:
            print(f"Error: Unable to start target: {target}.")
            exit(1)
        try:
            run_fuzzer_local_mode(args, fuzzer_log_file)
            clean_up(target_process, target_pid)
        except Exception as e:
            print(f"Cleaning up after error in local mode {e}")
            clean_up(target_process, target_pid)
            dump_logs(target_log_file)
            dump_logs(fuzzer_log_file)
            exit(1)

        if not args.skip_report:
            make_dir(SESSION_REPORT_DIR)
            generate_report(args.report_depth, args.report_prune)
            report = session_report()
            result = session_result(report)
    except KeyboardInterrupt:
        result = "incomplete"
        raise
    finally:
        if record_lane and result != "incomplete":
            record_lane_result(args, target, result, report)

    if not args.skip_report:
        if result == "missing":
            print("* No report.json in the session")
        elif result == "fail":
            print("* The target failed the session")
        elif result == "pass":
            print("* The target passed the session")
        else:
            steps, max_steps = report_steps(report)
            print(
                f"* The session stopped at step {steps} of {max_steps} with no error: no result"
            )
        # Publish the traces only of a session that the target fails, so that
        # a report folder always holds a failure.
        if args.report_publish and result == "fail":
            publish_report(target, args.trace_dir, args.report_dir)
    else:
        print("Skipping report generation")


    if not args.omit_log_tail and not args.skip_run:
        print("")
        print("--------------------------------------------------")
        print(f"fuzzer_{target}.log tail")
        print("--------------------------------------------------")
        dump_logs(fuzzer_log_file, tail=FUZZER_LOG_TAIL_LENGTH)
        print("--------------------------------------------------\n")
      

def run_trace_workflow(args, target):
    if args.skip_report:
        print("Warning: Ignoring flag to skip report generation.")

    source_traces_dir = args.trace_dir
    if not os.path.exists(source_traces_dir):
        print(f"No traces available in {source_traces_dir}. Exiting.")
        exit(1)
        
    print(f"* Using source traces from: {source_traces_dir}")

    make_dir(SESSION_LOGS_DIR)
    make_dir(SESSION_FAILED_TRACES_DIR)

    print("")
    print("==================================================")
    print(f"Running fuzzer trace workflow for {target}")
    print("==================================================")

    trace_dirs = get_filtered_traces(source_traces_dir, args)

    results = run_trace_for_target(target, trace_dirs, source_traces_dir, args)

    print("")
    print("===================================================")
    print("Summary of results:")

    summary_file = os.path.join(SESSION_DIR, f"{target}.txt")
    with open(summary_file, 'w') as f:
        f.write(f"Summary of results for {target}\n")
        f.write("=" * 50 + "\n")
        for r in results:
            print(f"{target}: {r}")
            f.write(f"{r}" + "\n")

    print("===================================================")
    print(f"Summary saved to: {summary_file}")
    print("")

    # We can override the SESSION_ID, which means it is possible to run the script
    # for an earlier session. That means we may have reports on file ready to publish,
    # even if we did not run the fuzzing process in this execution.
    if args.report_publish:
        print(f"* Publishing reports to: {args.report_dir}")
        # Overwrite the previous report if any. This always keeps the last example
        # of a target failing a particular trace.
        shutil.copytree(
            SESSION_FAILED_TRACES_DIR,
            args.report_dir,
            dirs_exist_ok=True,
        )
        # Summaries live next to the reports directory so the default layout
        # (<...>/<GP_VERSION>/{reports,summaries}) is preserved.
        summaries_parent = os.path.dirname(args.report_dir.rstrip(os.sep)) or "."
        summaries_dir = os.path.join(summaries_parent, "summaries")
        os.makedirs(summaries_dir, exist_ok=True)
        shutil.copy(summary_file, summaries_dir)


def check_trace_is_valid(source_traces_dir, trace, args):
    full_trace_dir = os.path.join(source_traces_dir, trace)
    step_files = [f for f in os.listdir(full_trace_dir) if is_step_file(f)]
    if len(step_files) < 2:
        print(
            f"Invalid trace directory: {full_trace_dir} has {len(step_files)} step files"
        )
        if args.delete_bad_traces:
            shutil.rmtree(full_trace_dir)
        return None
    return full_trace_dir

  
def get_filtered_traces(traces_dir, args):
    traces = []
    ignored = {t.strip() for t in args.ignore_traces.split(",") if t.strip()}
    # Sort the traces, so that --first-trace and --trace-count select the same traces each time.
    files = sorted(os.listdir(traces_dir))
    for file in files:
        if not os.path.isdir(os.path.join(traces_dir, file)):
            continue
        if not re.match(r'^\d+', file):
            continue
        if args.first_trace and file < args.first_trace:
            continue
        if file in ignored:
            continue
        traces.append(file)
    return traces


def run_trace_for_target(target, trace_dirs, source_traces_dir, args):
    target_results = []
    count_traces = 0
    for trace in trace_dirs:
        full_trace_dir = check_trace_is_valid(source_traces_dir, trace, args)
        if full_trace_dir is None:
            # A deleted trace leaves the trace set, so it gets no summary line.
            # Otherwise mark it, so that the summary does not silently skip it.
            if not args.delete_bad_traces:
                print(f"* No result for trace {trace}: invalid trace directory")
                target_results.append(f"⚪ {trace}")
            continue

        print("")
        print("--------------------------------------------------")
        print(f"Importing trace {trace}")
        print("--------------------------------------------------")

        target_log_file = os.path.join(
            SESSION_LOGS_DIR, f"target_{target}_{trace}.log"
        )
        fuzzer_log_file = os.path.join(
            SESSION_LOGS_DIR, f"fuzzer_{target}_{trace}.log"
        )

        [target_process, target_pid] = run_target(target, target_log_file, args.spec)
        if target_process is None and target_pid == -1:
            print(f"Error: Unable to start target: {target}.")
            target_results.append(f"💀 {trace}")

        else:
            try:
                [trace_result, report_missing] = run_fuzzer_trace_mode(
                    args, target, full_trace_dir, fuzzer_log_file
                )
                if report_missing:
                    target_results.append(f"💀 {trace}")
                else:
                    if trace_result.returncode == 0:
                        target_results.append(f"🟢 {trace}")
                    else:
                        target_results.append(f"🔴 {trace}")

                clean_up(target_process, target_pid)
                if args.discard_logs:
                    os.remove(target_log_file)
                    os.remove(fuzzer_log_file)
            except TraceNotReplayed as e:
                # The trace counts for --trace-count: the replay was tried.
                clean_up(target_process, target_pid)
                dump_logs(fuzzer_log_file)
                print(f"* No replay of trace {trace}: {e}")
                target_results.append(f"👽 {trace}")
            except Exception as e:
                print(
                    f"Cleaning up after error in trace mode while running {target}: {e}"
                )
                clean_up(target_process, target_pid)
                dump_logs(target_log_file)
                dump_logs(fuzzer_log_file)
                print(f"* No result for trace {trace}: workflow error")
                target_results.append(f"⚪ {trace}")
                continue
        count_traces += 1
        if args.trace_count > 0 and count_traces == args.trace_count:
            break
    return target_results


def is_step_file(f):
    """Check if a file is a step file (8-digit .bin) or is genesis.bin"""
    return re.match(r"^\d{8}\.bin$", f) or f == "genesis.bin"


def get_full_target_list():
    """Get the list of available targets, optionally filtered by spec version"""
    cmd = [
        os.path.join(JAM_FUZZING_DIR, "scripts/target.py"),
        "list",
        "--gp-version",
        GP_VERSION
    ]

    list_targets = subprocess.run(
        cmd,
        capture_output=True,
        text=True,
    )
    if list_targets.returncode != 0:
        print(f"Error: Unable to list targets: {list_targets}")
        return []
    targets = list_targets.stdout.splitlines()
    return targets

def get_selected_target_list(targets):
    """Get the list of targets selected by the user, filtered by GP_VERSION"""
    available_targets = get_full_target_list()
    if targets == ["all"]:
        return available_targets
    valid_targets = []
    for target in targets:
        if target in available_targets:
            valid_targets.append(target)
        else:
            print(f"⚠️ '{target}' is not available for the selected GP version and will be skipped")
    return valid_targets


def run_targets_recursively(targets, parallel=False):
    """
    Run multiple targets by launching separate script processes for each target.
    Each target gets its own subprocess with a unique session ID.

    Args:
        targets: List of target names to run
        parallel: If True, run all targets in parallel; if False, run sequentially
    """
    mode = "parallel" if parallel else "sequential"
    print(f"Running workflow for {len(targets)} targets in {mode} mode...")

    # Set up environment
    env = os.environ.copy()
    env["JAM_FUZZ_SINGLE_TARGET"] = "1"  # Prevent recursive execution

    # Launch processes for all targets
    processes = []
    for target in targets:
        # Generate unique session ID for each target
        session_id = f"{int(time.time())}_{random.randint(1000, 9999)}"
        target_env = env.copy()
        target_env["JAM_FUZZ_SESSION_ID"] = session_id

        # argparse keeps the last value, so these override whatever the user
        # passed, in any spelling (-t, --target, --targets=...).
        child_args = ["--targets", target, "--gp-version", GP_VERSION, "--verbosity", "0"]
        cmd = [sys.executable, os.path.abspath(__file__)] + sys.argv[1:] + child_args
        print(f"{'Launching' if parallel else 'Running'} target {target} with session {session_id}")
        proc = subprocess.Popen(cmd, env=target_env)
        processes.append((target, proc, session_id))

        # In sequential mode, wait for each process to complete before launching the next
        if not parallel:
            proc.wait()

    # Collect results (in parallel mode, this waits for all; in sequential mode, processes already completed)
    results = []
    for target, proc, session_id in processes:
        retcode = proc.wait()  # Returns immediately if already completed
        result_string = "Success" if retcode == 0 else f"Failed (exit {retcode})"
        results.append((target, session_id, result_string))

    # Print summary
    print("\n" + "="*50)
    print("Summary:")
    for target, session_id, result in results:
        print(f"  {target}: {result} (sid={session_id})")
    print("="*50)
    

def get_target(target):
    """Download the target if needed"""
    print(f"* Downloading target: {target}")
    env = os.environ.copy()
    env["JAM_FUZZ_TARGETS_DIR"] = TARGETS_DIR

    target_command = [
        os.path.join(JAM_FUZZING_DIR, "scripts/target.py"),
        "get",
        target,
    ]
    target_process = subprocess.Popen(
        target_command,
        stdin=subprocess.DEVNULL,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
    )
    retcode = target_process.wait()
    if retcode != 0:
        exit(retcode)


def explode_target_args(targets):
    targets = targets.split(",")
    exploded = []
    for target in targets:
        target = target.strip()
        # Check if target matches pattern: number + separator + name (e.g., "2xboka", "2*boka", "2Xboka")
        import re
        match = re.match(r'^(\d+)(.+)$', target)
        if match:
            count = int(match.group(1))
            name = match.group(2)
            # Insert the target 'count' times
            exploded.extend([name] * count)
        else:
            exploded.append(target)
    print(exploded)
    return exploded
    

def main():
    global GP_VERSION
    args = parse_command_line_args()

    replay_gp_version = None
    if args.replayer == "jam-replay":
        build_jam_replay()
        # jam-replay decodes the blocks of one GP version only.
        replay_gp_version = replayer_gp_version("jam-replay")
        if replay_gp_version is None:
            print("Error: jam-replay --version gives no GP version")
            exit(1)
        if args.gp_version is not None and args.gp_version != replay_gp_version:
            print(
                f"Error: jam-replay reads only the traces of GP {replay_gp_version}, "
                f"not GP {args.gp_version}. Use --replayer polkajam-fuzz for GP {args.gp_version}."
            )
            exit(1)

    # Determine GP version: use command line if provided, otherwise detect from fuzzer
    if args.gp_version is not None:
        # User explicitly specified a version
        GP_VERSION = args.gp_version
    elif replay_gp_version is not None:
        GP_VERSION = replay_gp_version
    else:
        # Try to detect GP version from polkajam-fuzz
        GP_VERSION = get_gp_version_from_fuzzer()

    # Resolve trace/report directories from --base-dir (default:
    # <jam-conformance>/reports/<GP_VERSION>).
    base_dir = args.base_dir or os.path.join(
        JAM_FUZZING_DIR, "reports", GP_VERSION
    )
    args.trace_dir = os.path.join(base_dir, "traces")
    args.report_dir = os.path.join(base_dir, "reports")

    # Handle --list-targets command
    if args.list_targets:
        targets = get_full_target_list()
        print(f"Available targets for GP version {GP_VERSION}:")
        for target in targets:
            print(f"  {target}")
        return

    # Validate that targets are specified when not listing
    if not args.targets:
        print("Error: -t/--targets is required unless using --list-targets")
        exit(1)

    if args.spec is None:
        args.spec = gp_version_spec(GP_VERSION)
    print(f"Setting JAM spec: {args.spec}")
    spec.set_spec(args.spec)
    os.environ["JAM_FUZZ_SPEC"] = args.spec

    mode = args.source

    targets = explode_target_args(args.targets)
    targets = get_selected_target_list(targets)
    if len(targets) == 0:
        print("No targets to run")
        exit(0)

    # Handle multiple targets with recursive execution
    # (sequential by default, parallel if --parallel flag is set)
    if len(targets) > 1 and not os.environ.get("JAM_FUZZ_SINGLE_TARGET"):
        run_targets_recursively(targets, parallel=args.parallel)
        return

    target = targets[0]

    if not args.skip_get:
        get_target(target)
    else:
        print("Skipping get")

    if not args.skip_run:
        if mode == "local":
            run_local_workflow(args, target)
        elif mode == "trace":
            run_trace_workflow(args, target)
    else:
        print("Skipping run")


if __name__ == "__main__":
    main()
