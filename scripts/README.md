# JAM Conformance Tests

The fuzzing tools implemented elsewhere in
[polkajam-fuzz](https://github.com/paritytech/polkajam/) provide the means to test various
external implementations against the JAM protocol as described by the Graypaper.

This repository is meant to hold proof of the conformance, or lack thereof, of said
implementations. In order to do so, it is necessary to have an extensive and reliable battery of
tests we can submit these implementations to.

## Prerequisites

The following components are required to run the conformance test suite:

- **Python 3.11 or later**: Runtime environment for the test scripts. `fuzz-workflow.py` uses
  `tomllib`.
- **[jam-types-py](https://github.com/jam-conformance/jam-types-py)**: Python library providing JAM
  protocol support types and utilities. The installed release must match the Gray Paper
  version of the fuzzer, see [Gray Paper Version](#gray-paper-version)
- **[jam-fuzzing](https://github.com/jam-conformance/jam-fuzzing)**: Repository containing the
  conformance testing infrastructure (scripts, reports, traces)
- **[polkajam-fuzz](https://github.com/paritytech/polkajam)**: Fuzzer based on the PolkaJam
  implementation. Trace mode with `--replayer jam-replay` does not need it
- **Stable Rust**: For [jam-replay](../replay/README.md) (`--replayer jam-replay` and
  `just bench`, without `JAM_REPLAY_BIN`)
- **Docker**: All targets run in Docker containers

## Scripts Overview

### target.py

The `target.py` script is a target manager that handles downloading and running JAM implementation
targets. It provides the following capabilities:

- **Target Management**: Downloads JAM implementations from GitHub releases or Docker images
- **Execution**: Runs all targets in Docker containers. A target with a Docker image runs in that
  image. A repo target (a release file from GitHub) runs in a `debian:stable-slim` container.
- **Configuration**: Targets are defined in
  [`registry/targets.json`](../registry/targets.json). See
  [registry/README.md](../registry/README.md) for the fields and the rules.

Key commands:
```
./target.py get <target>     # Download a target implementation
./target.py run <target>     # Run a target implementation
./target.py list             # List all available targets
./target.py info <target>    # Show detailed information about a target
./target.py clean <target>   # Clean downloaded target files
```

Targets are downloaded to a directory (default: `./targets` or `JAM_FUZZ_TARGETS_DIR` if set)
and can be executed via Unix domain sockets for communication with the fuzzer. For details on the
communication protocol between the fuzzer and targets, see the [fuzzer protocol
documentation](../protocol/README.md).

### fuzz-workflow.py

The `fuzz-workflow.py` script orchestrates the complete fuzzing workflow by coordinating both the
target implementation (via `target.py`) and the fuzzer binary pointed to by `POLKAJAM_FUZZ_BIN`.
It automates:

- **Target Setup**: Downloads and prepares target implementations using `target.py`
- **Fuzzer Execution**: Runs the `polkajam-fuzz` binary specified by `POLKAJAM_FUZZ_BIN`
- **Session Management**: Creates session directories with logs, traces, and reports
- **Report Generation**: Converts binary traces to JSON format and publishes results

The script operates in two primary modes:
- **Local Mode**: Generates new traces by running a target against the fuzzer with block generation
- **Trace Mode**: Replays existing traces against one or more targets to verify conformance

In practice, `fuzz-workflow.py`:
1. Uses `target.py` to download and launch the target implementation
2. Runs the fuzzer binary specified by `POLKAJAM_FUZZ_BIN`
3. Coordinates communication between them through Unix domain sockets
4. Collects and processes the results into session directories
5. Optionally publishes reports to the `reports` directory

### archive.sh

`archive.sh compress <folder> [part-size]` compresses a folder into the parts
`<folder>.tar.zst/000`, `001`, ... and deletes the folder. Each part is at most `part-size`
(default `10M`), below the GitHub file size limit. `archive.sh decompress <folder>` restores the
folder and deletes `<folder>.tar.zst`. The script needs `tar` and `zstd`. `compress` also needs
GNU tar and GNU coreutils.

The archive is for one full GP version folder:
```
./archive.sh compress ../reports/0.7.2
./archive.sh compress ../reports/0.7.2 20M
./archive.sh decompress ../reports/0.7.2
```

The archive is deterministic. A decompress and a compress with no change give the same parts
(with the same zstd version), so git shows no change. New traces go to the end of the archive,
because their names are timestamps. They change only the last part, so git stores at most one
part again. Decompress a version folder before you replay its traces in trace mode.

### bench-env.sh

`bench-env.sh` writes the environment of the benchmark machine to a markdown file. The file has
the CPU, the frequency settings, the kernel, the memory, Docker and the digests of the target
images. Run it on the benchmark machine after `just bench`, before you download a target again:

```
./bench-env.sh [output]
```

The default output is `bench-env.md` in the current directory. Fill in the last section of the
file by hand: the date of the run, the CPUs of the run, the tuning, and the other work on the
machine.

### generate-report.py

`generate-report.py` decodes the last steps of a trace folder again, without a fuzzer run. It is
the report step of `fuzz-workflow.py`.

```
./generate-report.py <traces-dir> --spec fuzz [--depth 2] [--prune] [--overwrite]
```

- `<traces-dir>` holds the step files `NNNNNNNN.bin`, and can hold `genesis.bin` and
  `report.bin`.
- `--spec` is `tiny`, `fuzz` or `full`. The default is `fuzz`. Use the spec of the trace.
- `--depth` and `--prune` work as `--report-depth` and `--report-prune` of `fuzz-workflow.py`.
- The output goes to `./report/` in the current directory. `--overwrite` replaces an existing
  `./report/`.

The installed jam-types-py release must match the GP version of the trace.

### generate-summary-table.py

`generate-summary-table.py` reads the files `<target>.txt` of a summaries folder and writes
`summary-table.md` in the same folder. It has one row for each trace, with the number of
failures and one column for each target.

```
./generate-summary-table.py ../reports/0.8.1/summaries
```

Run it after each change in a `<target>.txt` file. Do not edit `summary-table.md` by hand. In the
table, 💀 becomes 🔴, and ⚪ marks a trace with no result for the target. 👽 stays 👽, and the
"failures" column does not count it.

### justfile

The `justfile` has these recipes. Run them from `scripts/`:

| Recipe | Command |
|--------|---------|
| `just download [target]` | Download the targets (`--skip-run --skip-report --parallel`) |
| `just explore [target] [spec]` | Local mode with mutations, `--parallel` and `--publish` |
| `just replay [target] [spec] [replayer]` | Trace mode with `--parallel` and `--publish`. The replayer is `polkajam-fuzz` (default) or `jam-replay` |
| `just conformance [target] [config]` | One conformance lane with `--config`, `--parallel` and `--publish` |
| `just bench <target> <traces> <gp>` | Benchmark of one target with `jam-replay`, one run for each category folder of `<traces>`. See [benchmarks/README.md](../benchmarks/README.md#make-the-reports) |

The default target is `all`. Without a spec, the scripts use the spec of the GP version. The
default config is
`../criteria/fuzzer_configs/l0_fuzz.toml`.

## Fuzzing and Conformance Tests

Conformance requires that the target implementation (i.e. the implementation being tested) pass a
battery of test-vectors. In order to produce these test-vectors, we can use the Fuzzing system,
which works by comparing the target implementation against PolkaJam when trying to import a
succession of JAM blocks. It is not a given that PolkaJam will be correct, but frequent
iteration of this process can, and already has, reveal bugs in several implementations.

The fuzzing process produces, among other artifacts, records of the Fuzzer's execution, which we
call `traces`, composed of a linear sequence of steps. For each step in a trace, the Fuzzer
produces a binary file (`<step_number>.bin`). The script decodes a textual representation
(`<step_number>.json`) only for the steps of the report. A step describes:
- the block that the node tried to import at that step
- the exhaustive representation of the state, and its root hash, _before_ the block was imported
- the exhaustive representation of the state, and its root hash, _after_ the block was imported

When Fuzzing, our goal is to compare the responses of two implementations to the same trace, and
find where they differ. It is expected that, when using the exact same randomness, two
conformant implementations will produce the exact same output.

For conformance tests, we want to specify a given test-vector, composed of a trace and the
expected response. Then, once we have a well-defined test-vector, we can feed it to all
candidate implementations and record their results.

We can use the Fuzzer for both these phases, by essentially running it in two different modes.
We describe these below.

## Environment Variables

Several environment variables control the behavior of the fuzzing workflow. Some are required,
while others provide optional configuration.

### Fuzzer Binary

- `POLKAJAM_FUZZ_BIN` - Path to the `polkajam-fuzz` binary. If it is not set, the script uses
  `polkajam-fuzz` from `PATH`.
- `JAM_REPLAY_BIN` - Path to the `jam-replay` binary, for `--replayer jam-replay` and
  `just bench`. A name without a path is resolved via `PATH`. If it is not set, the script and the
  recipe build and run [replay/](../replay/README.md) with cargo.

### Directory Configuration

- `JAM_FUZZ_TARGETS_DIR` - Directory where target implementations are downloaded. Defaults to
  `./targets` in the current working directory. Override this to use a shared cache location across
  multiple projects.
- `JAM_FUZZ_SESSIONS_DIR` - Directory where session artifacts are stored. Defaults to `./sessions`
  in the current working directory.
- `JAM_FUZZ_TARGETS_FILE` - Path to the targets configuration JSON file. Defaults to
  `registry/targets.json` in the repository. Override this to use a custom targets
  configuration. `target.py --targets-file` also sets it.

### Target Execution Configuration

- `JAM_FUZZ_DOCKER_CPU_SET` - CPU cores allocated to Docker containers (e.g., `2-5,8-11`).
  Defaults to all cores. Useful for isolating fuzzing workloads on multi-core systems.

There is no variable for the socket. The socket of a session is
`/tmp/jam_fuzz/<session_id>/fuzz.sock`, so several sessions can run at the same time.

### Session Configuration

- `JAM_FUZZ_SESSION_ID` - Custom session identifier. Defaults to the current Unix timestamp. Use
  this to create named sessions or overwrite existing session data. With more than one target,
  each instance gets the session id `<unix time>_<4 digits>`, and this variable has no effect.
- `JAM_FUZZ_STEP_PERIOD` - Minimum time (in milliseconds) to wait between successive steps.
  Defaults to `0` (no delay). Useful for rate-limiting or debugging. Default for `--step-period`.
- `JAM_FUZZ_VERBOSITY` - Log verbosity level for the Fuzzer. Defaults to `1`. Higher values
  produce more detailed logging output. Default for `--verbosity`.

### Fuzzing Behavior (Local Mode Only)

These variables control how blocks are generated and imported during local mode fuzzing. They are
ignored in trace mode since blocks are read from existing traces. They are also ignored when
`--config` is set, except `JAM_FUZZ_SEED`, see [Fuzzer Config Files](#fuzzer-config-files).

- `JAM_FUZZ_MAX_STEPS` - Maximum number of steps to execute in a fuzzing session. Controls how
  long the fuzzer runs before terminating. Default for `--max-steps`.
- `JAM_FUZZ_SEED` - Seed for all randomness used in the session. Using the same seed with the same
  parameters ensures reproducible execution. The seed can be found in session reports to reproduce
  specific runs. Default for `--seed`.
- `JAM_FUZZ_SAFROLE` - Whether to use Safrole to produce tickets for determining the next block
  author. Affects consensus behavior during fuzzing. Default for `--safrole`.
- `JAM_FUZZ_MAX_WORK_ITEMS` - Maximum number of work items in work packages. Affects the data
  volume of various instructions executed by services. Default for `--max-work-items`.
- `JAM_FUZZ_SKIP_SLOTS`, `JAM_FUZZ_SINGLE_STEP`, `JAM_FUZZ_REMOTE_TIMEOUT` - Defaults for
  `--skip-slots`, `--single-step` and `--remote-timeout`.

## Gray Paper Version

`fuzz-workflow.py` works on one Gray Paper (GP) version per run. The version selects the
targets and the report directory.

The version is resolved in this order:
1. The `--gp-version` flag, when given.
2. The output of `polkajam-fuzz --version`, for example
   `polkajam-fuzz 0.2.0-dcea8a264b4f (GP 0.8.1)`. The value in parentheses is used.
3. The version with `"status": "current"` in
   [`registry/gp-versions.json`](../registry/gp-versions.json), when `polkajam-fuzz --version`
   gives no GP version.

Without `--gp-version`, the script stops when it does not find the `polkajam-fuzz` binary.

With `--replayer jam-replay`, the script does not use `polkajam-fuzz`. The version is the version
of `jam-replay --version`, and there is no fallback. When `--gp-version` gives a different version,
the script stops: `jam-replay` reads only the traces of its own GP version.

The version has these effects:
- **Target filter**: each entry in `registry/targets.json` has a `gp_version` field. Only
  targets whose field equals the resolved version are available. Any other target is skipped
  with the warning `'<target>' is not available for the selected GP version and will be
  skipped`. Use `--list-targets` to print the available targets, or `./target.py list` to print
  all targets grouped by version.
- **Report directory**: traces are read from, and published to,
  `<jam-conformance>/reports/<gp_version>/{traces,reports,summaries}`. The `--base-dir`
  flag overrides the parent directory.
- **Trace decoding**: the script decodes `.bin` traces and reports with jam-types-py. The
  installed jam-types-py release must match the GP version, for example `v0.8.1` for GP 0.8.1.
  With a different release the `.json` files are wrong or the decoding fails.
- **Default spec**: without `--spec` and `--config`, the script uses the `spec` of the version
  in `registry/gp-versions.json`, for example `tiny` for GP 0.8.0.

The tooling of each GP version is in [`registry/gp-versions.json`](../registry/gp-versions.json).

### New Gray Paper Version Checklist

Steps to move the workflow to a new GP version `X.Y.Z`:

1. Build or download a `polkajam-fuzz` for the version. `polkajam-fuzz --version` must print
   `(GP X.Y.Z)`. Point `POLKAJAM_FUZZ_BIN` to it.
2. Install the jam-types-py release for the version. Change the pin in
   `webapp/requirements.txt` to the same tag.
3. In `registry/targets.json`, set `"gp_version": "X.Y.Z"` for each target that has migrated.
   Leave the other targets on their current version.
4. In `registry/gp-versions.json`, add an entry for `X.Y.Z` with `"status": "current"`, its
   spec and its tooling. Set the previous version to `archived`.
   The tooling includes the jam-test-vectors tag (`test_vectors`).
5. Run the workflow in local mode with `--report-publish`. The first publish creates
   `reports/X.Y.Z/`. Trace mode needs traces already present in that directory.
6. In the results table of `reports/README.md`, add a row for the version. After step 7, change
   the row of the previous version to "in the archive".
7. Archive the previous version: `./archive.sh compress ../reports/<previous>`. See
   [archive.sh](#archivesh).
8. Move `jam-replay` to the version. See [replay/README.md](../replay/README.md#gp-version).

## Spec

`fuzz-workflow.py` uses the spec of the GP version by default: the `spec` field of
[`registry/gp-versions.json`](../registry/gp-versions.json). From GP 0.8.1 this is `fuzz` (see
[Protocol Parameters](../protocol/README.md#protocol-parameters)). Earlier versions use `tiny`.
With `--config`, the spec comes from the config file. `generate-report.py` uses `fuzz` by
default. A trace folder does not record its spec, but its report does: `jam_spec` in
`reports/<target>/<trace>/report.json`. Decode a `tiny` trace with `--spec tiny`.

## Fuzzer Config Files

The `--config <file>` flag passes a polkajam-fuzz TOML config file to the fuzzer. The configs
used for the conformance lanes are in
[criteria/fuzzer_configs](../criteria/fuzzer_configs), one per lane
(`l0_fuzz.toml`, `l1_fuzz.toml`, `l1_full.toml`, ...). The `l*_tiny.toml` configs are for
GP 0.8.0 and earlier: jam-types-py v0.8.0 cannot decode the `fuzz` spec, and the GP 0.7.2
fuzzer does not know it.

When `--config` is set:
- All lane-defining fields come from the file: spec, profiles, steps, Safrole, mutations, work
  items, verbosity and timeouts. The command-line flags and `JAM_FUZZ_*` variables for these
  fields are ignored.
- The script still passes the per-session values `--seed`, `--trace-dir` and `--target-sock`.
  `--seed` and `JAM_FUZZ_SEED` still apply.
- The file must set `jam_spec`. `--spec` may be omitted. When given, it must equal `jam_spec`.
  The value is also used to start the target and to decode the traces.
- In trace mode (`--source trace`) the script adds `--max-mutations 0` and `--trace-traces`.

Run one conformance lane against a target and publish the result (see
[Publishing Reports](#publishing-reports)):
```
./fuzz-workflow.py --targets jamduna --config ../criteria/fuzzer_configs/l0_fuzz.toml --skip-get --report-publish
```
The `conformance` recipe in the `justfile` does the same, with `--parallel`.

## Creating a Test Vector

This is done by running the Fuzzer in an **exploratory** manner. This amounts to running the Fuzzer
in "local mode" against a target. This means the Fuzzer will produce a new block at each
step and try to import it. It will also send the same block to the target, and receive its
response. This process terminates either when the prescribed number of steps is reached, or the
two implementations differ in their results.

In either case, the Fuzzer outputs a series of artifacts. All of these are grouped inside a
"session" directory. Sessions are identified by a timestamp, corresponding to the Unix time the
Fuzzer was started, and stored inside `sessions` in the current working directory. The following
are included in a session:
- `logs`: two log files with the Fuzzer's and the target's output
- `trace`: a sequence of binary (`.bin`) files for each of the executed steps, a block and the
  pre- and post-state. This also includes a corresponding file for the genesis state, and a
  report with the difference in the last step between the two implementations.
- `report`: this includes a textual (`.json`) representation of (at least) the last two steps
  of the trace, together with their binary files. It also includes the same binary report of
  the `trace` folder, and its textual (`.json`) representation.

    Note that this directory can include more steps. This is tied to the reason why we need two
    steps in any case. Although strictly we only need the last step to see the different results
    in both implementations, we may want to reproduce the error for debugging and correction.
    This may require importing the parent block of the one we attempted to import in the last
    step, and so we need to provide the step that produced said block. In the simplest cases,
    this is just the previous step. However, when using "Mutations" (see below) we may have
    several intervening steps which proposed blocks that could not successfully be imported,
    which means the parent block was produced further behind the previous step.

    Two flags control the steps of the report:
    - `--report-depth <n>` - number of ancestor blocks to keep, from the last step back.
      Defaults to `2`.
    - `--report-prune` - keep only the chain of ancestors. Without this flag, the report also
      keeps the sibling steps (mutants) between two ancestors.

It is useful to run these workflows several times by varying the fuzzing parameters. Where there
are mismatches, the resulting trace is a potential test-case. The result should be analysed and
if it reveals a unique scenario, it should be added to the test battery by copying the important
part of the trace to `reports` on the Jam-conformance repo.

Running the same command again, with the same parameters and the same seed, should produce
essentially the same execution.

### Starting the Fuzzer in Local Mode

The basic command syntax is:
```
./fuzz-workflow.py --targets [[<count>]<target>[,...] | all] [--parallel]
```

where:
- `<count>` is an optional integer specifying the number of parallel instances (defaults to 1)
- `<target>` is the target name
- Multiple targets are comma-separated
- `all` runs all available targets
- `--parallel` runs the instances at the same time. Without it, the instances run one after the
  other.

Each instance is a separate run of the script, with its own session directory. Without
`--skip-get`, each instance downloads the target. To download only once, use `--skip-get` after a
download (see [Optimizing Workflow](#optimizing-workflow)).

#### Basic Examples

Run a single target:
```
./fuzz-workflow.py --targets jamduna
```

Run multiple instances of the same target (e.g., 3 instances) at the same time:
```
./fuzz-workflow.py --targets 3jamduna --skip-get --parallel
```
This executes three fuzzing sessions, storing logs, traces, and reports in separate session
directories (one per instance).

Run multiple different targets:
```
./fuzz-workflow.py --targets jamduna,jampy,fastroll
```

Run multiple targets with different instance counts:
```
./fuzz-workflow.py --targets 3jamduna,2jampy,fastroll --skip-get --parallel
```

Run all available targets:
```
./fuzz-workflow.py --targets all
```

#### Controlling Randomness

By default, each run uses a random seed. To reproduce a run, pass the seed that the fuzzer prints
at the top of its log:
```
./fuzz-workflow.py --targets <target> --seed <seed>
```

The seed is either `0x` followed by 64 hex characters, or any passphrase. The `JAM_FUZZ_SEED`
environment variable sets the same value, and `--seed` takes precedence over it.

When several targets run together, all of them use the given seed. Without a seed, each target
gets its own random seed.

#### Publishing Reports

To copy the session's report to `reports`, add the `--report-publish` flag (alias `--publish`):
```
./fuzz-workflow.py --targets <target> --report-publish
```

The script publishes the traces and the report only of a session that the target fails, that
is, a session with an `error` in its `report.json`.

A session passes when its `report.json` has no `error` and `stats.steps` reaches
`config.max_steps`. A session that stops early, for example on SIGINT, also has no `error`. The
script gives it no result and publishes nothing.

With `--config`, the script also appends the lane result to
`reports/<gp_version>/lanes/<target>.txt`: 🟢 pass, 🔴 fail or 💀 no `report.json`. Each line has
the lane (the config file name), the session id, the seed and the steps. Thus a lane pass is
recorded too, although it has no report folder. The script also writes 💀 when the run stops
before it has a report, for example when the target does not make its socket. A stop request
(SIGINT) gives no result.

#### Optimizing Workflow

It is usually more convenient to download the target only once and then use it for successive
exploratory runs. This can be done by skipping all the main processing:
```
./fuzz-workflow.py --targets <target> --skip-run --skip-report
```

To re-use the same target without downloading:
```
./fuzz-workflow.py --targets <target> --skip-get [--report-publish]
```

### Generated Artifacts

These are the potential outputs of a fuzzing session:
A session directory, in `<current_directory>/sessions/<session_id>`. The session identifier is a
Unix timestamp.
- Fuzzer and target logs in `<session_directory>/logs`
- Full execution trace in `<session_directory>/trace`
- Execution report in `<session_directory>/report`

Published trace for use in a test battery, places in
`jam-conformance:reports/<gp_version>` where `gp_version` represents the version of the
Graypaper that the implementations are meant to conform to.
- `traces/<session_id>` - includes only the binary and textual steps corresponding to the steps
  in the session's `report`.
- `reports/<target>/<session_id>` - includes only the binary and textual report from the
  session's `report` directory.

### Local Mode Parameters

Several command-line parameters control block generation behavior during local mode fuzzing. These
parameters are ignored in trace mode since blocks are read from existing traces, and when
`--config` is set (see [Fuzzer Config Files](#fuzzer-config-files)).

#### Block Generation Profiles
- `--profile <name>` - Defines the possible operations to include in work packages executed by
  the *Bootstrap* service during block authoring. One of the possible instructions is the creation
  of instances of the *Fuzzy* service.
- `--fuzzy-profile <name>` - Defines the possible operations to include in work packages executed
  by the *Fuzzy* service during block authoring. Only active if `--profile` is set to `fuzzy` or
  `full` (the default).

#### Mutation Testing
- `--max-mutations <n>` - Maximum number of mutations per block. Defaults to `5`. Mutations are
  variations of known good blocks used to test fork handling and invalid block rejection. The
  number of mutants of a block is random, from `0` to `n`.
- `--mutation-ratio <ratio>` - How much each mutant differs from its block. Defaults to `0.1`. It
  is not a probability. Only active if `--max-mutations > 0`.

The fuzzer makes mutants only when the target announces the fork feature in its `PeerInfo`
message.

#### Fuzzer Run Parameters
- `--max-steps <n>` - Maximum number of fuzzer steps. Defaults to `1000000`.
- `--step-period <ms>` - Minimum time between successive steps. Defaults to `0`.
- `--max-work-items <n>` - Maximum number of work items in work packages. Defaults to `5`.
- `--safrole [true|false]` - Use Safrole to produce tickets for block authoring. Defaults to
  `false`. The bare flag means `true`.
- `--skip-slots [true|false]` - Randomly skip slots during block authoring. Defaults to `false`.
  The bare flag means `true`.
- `--single-step [true|false]` - Pause after each step and wait for user input. Defaults to
  `false`. The bare flag means `true`.
- `--remote-timeout <s>` - Timeout in seconds when waiting for the target. Defaults to `30`.
- `--verbosity <n>` - Fuzzer log verbosity: `0`, `1`, `2` or `4`. Defaults to `1`. Also used in
  trace mode. With more than one target, each instance runs with `--verbosity 0`.
- `--seed <seed>` - See [Controlling Randomness](#controlling-randomness).

Each of these flags reads its default from the `JAM_FUZZ_*` environment variable with the same
name; see [Environment Variables](#environment-variables). With `--config`, the config file
defines these values and the flags are ignored, except `--seed`.

## Running a Test Battery

This can be done by running the Fuzzer in "trace mode". The Fuzzer reads all the traces in the
`reports` directory specified in the previous section. It is possible to select some subset
of the traces only. The battery can be run for a single target or for a list of them. Each
target is run from scratch for each of the available traces, and a visual report is produced at
the end of which target/trace combinations were successful or not. In this mode, the Fuzzer does
not produce any blocks. They are all described in the trace steps. Therefore, this mode does not
use any options that modify or control how blocks are generated, which includes the profiles,
the mutation or the service settings.

### Starting the Fuzzer in Trace Mode

The basic command syntax is:
```
./fuzz-workflow.py --targets [[<count>]<target>[,...] | all] --source trace [--skip-get] [--report-publish] [--parallel]
```

where the target specification follows the same format as local mode:
- `<count>` is an optional integer specifying the number of parallel instances (defaults to 1)
- `<target>` is the target name
- Multiple targets are comma-separated
- `all` runs all available targets

Common flags for trace mode:
- `--source trace` - Required to enable trace mode
- `--skip-get` - Skip downloading targets (use cached versions)
- `--report-publish` - Publish results to `reports`
- `--parallel` - Run the targets at the same time

#### Basic Examples

Run a single target against all traces:
```
./fuzz-workflow.py --targets jamduna --source trace --skip-get --report-publish
```

Run multiple targets against all traces:
```
./fuzz-workflow.py --targets jamduna,jampy,fastroll --source trace --skip-get --report-publish
```

Run all available targets at the same time:
```
./fuzz-workflow.py --targets all --source trace --skip-get --report-publish --parallel
```

### Generated Artifacts

Running the Fuzzer in trace mode also creates a `<session_directory>` with path
`<current_directory>/sessions/<session_id>`. It contains:
- Fuzzer and target logs in `<session_directory>/logs`, one pair for each trace
  (`fuzzer_<target>_<trace>.log`, `target_<target>_<trace>.log`).
- `<session_directory>/<target>.txt`: the summary, one line for each trace. The symbols are
  🟢 pass, 🔴 fail, 💀 the target or the fuzzer stopped with no report, ⚪ no result, and 👽 no
  replay. ⚪ marks an invalid trace directory or an error of the workflow script. The console
  output gives the cause. 👽 marks a trace that `jam-replay` did not replay: an argument is wrong,
  or the trace does not load. The replayer log gives the cause. A 👽 trace counts for
  `--trace-count`. With `--delete-bad-traces`, an invalid trace is deleted and gets no line.
- `<session_directory>/failed_traces_reports/<target>/<trace_id>/`: for each trace that the
  target fails, the binary (`report.bin`) and textual (`report.json`) report.

Each session has its own `failed_traces_reports` directory.

With `--report-publish`, the script also:
- copies `failed_traces_reports/` to `reports/<gp_version>/reports/`. A new report overwrites
  the old report of the same target and trace. The script does not delete a report. When a
  target passes a trace again, delete `reports/<target>/<trace>/` by hand.
- copies `<target>.txt` to `reports/<gp_version>/summaries/`. After that, run
  [generate-summary-table.py](#generate-summary-tablepy).

These reports are freshly generated by this session, and should be similar, but not necessarily
equal, to a report generated for the same target/trace combination in local mode.

### Trace Mode Parameters

The parameters that affect block production (profiles, mutations, service settings) are ignored in
trace mode since blocks are read from existing traces rather than generated. However, several
parameters are available to control trace execution and filtering:

#### Replayer
- `--replayer <polkajam-fuzz|jam-replay>` - The program that replays the traces (default:
  `polkajam-fuzz`). `jam-replay` does not need `polkajam-fuzz`, and it does not accept `--config`.
  It reads only the traces of its own GP version: the script stops when `--gp-version` is
  different. A trace that `jam-replay` cannot load gives 👽. See
  [replay/README.md](../replay/README.md#with-fuzz-workflowpy).

#### Trace Selection
- `--first-trace <id>` - Only process traces equal to or later than this trace ID
- `--trace-count <n>` - Process this many traces (0 means all, default: all). The script sorts
  the traces by ID and takes the first `n`.
- `--ignore-traces <id1,id2,...>` - Skip specific traces by ID (e.g., "1234567890,1234567891")
- `--delete-bad-traces` - Remove invalid traces (fewer than two step files, where `genesis.bin`
  counts as a step file) from the battery

#### Output Control
- `--discard-logs` - Remove target and fuzzer logs to save space. The script removes the logs also
  when the target fails the trace. It keeps them only after a Python exception.

`--omit-log-tail` applies only to local mode.

#### Examples

Process only traces after a specific ID:
```
./fuzz-workflow.py --targets all --source trace --first-trace 1234567890
```

Process only the first 10 traces:
```
./fuzz-workflow.py --targets all --source trace --trace-count 10
```

Skip specific problematic traces:
```
./fuzz-workflow.py --targets all --source trace --ignore-traces 1234567890,1234567891
```

Save disk space by discarding logs:
```
./fuzz-workflow.py --targets all --source trace --discard-logs
```

# A Note on Fuzzer Mutations

The concept of mutation was referred above. We give a brief explanation of what that means.

In the base case, there are no mutations and the Fuzzer proceeds linearly: each step produces a
new block, using as parent the one produced and imported (and finalized) in the previous step.

Mutations introduce the possibility of generating forks in the testing procedure, and checking
how the node behaves when dealing with potentially unsound blocks.

We can allow up to a certain number (`--max-mutations`) of mutations per block. The number of
mutations of a block is random, from `0` to `--max-mutations`. `--mutation-ratio` sets how much
each mutation differs from its block. Mutations are siblings of the original block they mutate
from, that is, they have the same chain parent. It is
guaranteed that the original block is processed after all its mutations, and only the original
block is finalized. This means that when we finish dealing with a block and its mutations and
advance to another block, it will be built on top of the previous original block.

Each mutation is handled in a different step, which means that the parent of an imported block
was not always produced in the previous step.
