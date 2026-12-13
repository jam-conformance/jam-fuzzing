# JAM Conformance Tests

The fuzzing tools implemented elsewhere in
[polkajam-fuzz](https://github.com/paritytech/polkajam/) provide the means to test various
external implementations against the JAM protocol as described by the Graypaper.

This repository is meant to hold proof of the conformance, or lack thereof, of said
implementations. In order to do so, it is necessary to have an extensive and reliable battery of
tests we can submit these implementations to.

## Prerequisites

The following components are required to run the conformance test suite:

- **Python 3**: Runtime environment for the test scripts
- **[jam-types-py](https://github.com/davxy/jam-types-py)**: Python library providing JAM
  protocol support types and utilities. The installed release must match the Gray Paper
  version of the fuzzer, see [Gray Paper Version](#gray-paper-version)
- **[jam-conformance](https://github.com/davxy/jam-conformance)**: Repository containing the
  conformance testing infrastructure (scripts, reports, traces)
- **[polkajam-fuzz](https://github.com/paritytech/polkajam)**: Fuzzer based on the PolkaJam
  implementation

## Scripts Overview

### target.py

The `target.py` script is a target manager that handles downloading and running JAM implementation
targets. It provides the following capabilities:

- **Target Management**: Downloads JAM implementations from GitHub releases or Docker images
- **Execution**: Runs targets either directly on the host or within Docker containers
- **Configuration**: Targets are defined in `targets.json` with information about their source,
  execution command, platform support and the Gray Paper version they implement (`gp_version`)

Key commands:
```
./target.py get <target>     # Download a target implementation
./target.py run <target>     # Run a target implementation
./target.py list             # List all available targets
./target.py info <target>    # Show detailed information about a target
./target.py clean <target>   # Clean downloaded target files
```

Targets are downloaded to a directory (default: `./targets` or `TARGETS_DIR` if set) and can be
executed via Unix domain sockets for communication with the fuzzer. For details on the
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
folder and deletes `<folder>.tar.zst`. `compress` requires GNU tar and zstd.

```
./archive.sh compress ../reports/0.7.2/traces
./archive.sh compress ../reports/0.7.2/traces 20M
./archive.sh decompress ../reports/0.7.2/traces
```

The archive is deterministic. A decompress and a compress with no change give the same parts
(with the same zstd version), so git shows no change. New traces go to the end of the archive,
because their names are timestamps. They change only the last part, so git stores at most one
part again. Decompress a traces folder before you replay it in trace mode.

## Fuzzing and Conformance Tests

Conformance requires that the target implementation (i.e. the implementation being tested) pass a
battery of test-vectors. In order to produce these test-vectors, we can use the Fuzzing system,
which works by comparing the target implementation against PolkaJam when trying to import a
succession of JAM blocks. It is not a given that PolkaJam will be correct, but frequent
iteration of this process can, and already has, reveal bugs in several implementations.

The fuzzing process produces, among other artifacts, records of the Fuzzer's execution, which we
call `traces`, composed of a linear sequence of steps. For each step in a trace, the Fuzzer
produces a binary file (`<step_number>.bin`) and its textual representation
(`<step_number>.json`) which describe:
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

### Required Variables

- `POLKAJAM_FUZZ_BIN` - Path to the `polkajam-fuzz` binary. This must be set before running the
  fuzzing workflow.

### Directory Configuration

- `JAM_FUZZ_TARGETS_DIR` - Directory where target implementations are downloaded. Defaults to
  `./targets` in the current working directory. Override this to use a shared cache location across
  multiple projects.
- `JAM_FUZZ_SESSIONS_DIR` - Directory where session artifacts are stored. Defaults to `./sessions`
  in the current working directory.
- `JAM_FUZZ_TARGETS_FILE` - Path to the targets configuration JSON file. Defaults to
  `./scripts/targets.json`. Override this to use a custom targets configuration.

### Target Execution Configuration

- `JAM_FUZZ_TARGET_SOCK` - Unix domain socket path for communication between fuzzer and target.
  Defaults to `/tmp/jam_target.sock`. Each session can override this to run multiple targets
  concurrently.
- `JAM_FUZZ_RUN_DOCKER` - Whether to run targets in Docker containers (`1`) or directly on the host
  (`0`). Defaults to `1`. Can be overridden with `--docker` or `--no-docker` flags.
- `JAM_FUZZ_DOCKER_CPU_SET` - CPU cores allocated to Docker containers (e.g., `16-32`). Defaults to
  `16-32`. Useful for isolating fuzzing workloads on multi-core systems.

### Session Configuration

- `JAM_FUZZ_SESSION_ID` - Custom session identifier. Defaults to the current Unix timestamp. Use
  this to create named sessions or overwrite existing session data.
- `JAM_FUZZ_STEP_PERIOD` - Minimum time (in milliseconds) to wait between successive steps.
  Defaults to `0` (no delay). Useful for rate-limiting or debugging. Default for `--step-period`.
- `JAM_FUZZ_VERBOSITY` - Log verbosity level for the Fuzzer. Defaults to `1`. Higher values
  produce more detailed logging output. Default for `--verbosity`.

### Fuzzing Behavior (Local Mode Only)

These variables control how blocks are generated and imported during local mode fuzzing. They are
ignored in trace mode since blocks are read from existing traces. They are also ignored when
`--config` is set, see [Fuzzer Config Files](#fuzzer-config-files).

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
   `polkajam-fuzz 0.1.27-29b5e524f165 (GP 0.7.2)`. The value in parentheses is used.
3. `DEFAULT_GP_VERSION` in the script, when the detection fails.

The version has these effects:
- **Target filter**: each entry in `targets.json` has a `gp_version` field. Only targets whose
  field equals the resolved version are available. Any other target is skipped with the warning
  `'<target>' is not available for the selected GP version and will be skipped`. Use
  `--list-targets` to print the available targets, or `./target.py list` to print all targets
  grouped by version.
- **Report directory**: traces are read from, and published to,
  `<jam-conformance>/reports/<gp_version>/{traces,reports,summaries}`. The `--base-dir`
  flag overrides the parent directory.
- **Trace decoding**: the script decodes `.bin` traces and reports with jam-types-py. The
  installed jam-types-py release must match the GP version, for example `v0.7.2` for GP 0.7.2.
  With a different release the `.json` files are wrong or the decoding fails.

The tooling accepted for each GP version is listed in the
[conformance matrix](../criteria/conformance-matrix.md#versions).

### New Gray Paper Version Checklist

Steps to move the workflow to a new GP version `X.Y.Z`:

1. Build or download a `polkajam-fuzz` for the version. `polkajam-fuzz --version` must print
   `(GP X.Y.Z)`. Point `POLKAJAM_FUZZ_BIN` to it.
2. Install the jam-types-py release for the version.
3. In `targets.json`, set `"gp_version": "X.Y.Z"` for each target that has migrated. Leave the
   other targets on their current version.
4. Update `DEFAULT_GP_VERSION` in `fuzz-workflow.py` and the base directories in the `justfile`
   recipes.
5. Run the workflow in local mode with `--report-publish`. The first publish creates
   `reports/X.Y.Z/`. Trace mode needs traces already present in that directory.
6. Add the team list for the version to `reports/README.md`, the tooling row to
   `criteria/conformance-matrix.md`, and an entry to `NEWS.md`.

## Spec

`fuzz-workflow.py` and `generate-report.py` use the `fuzz` spec by default (see
[Protocol Parameters](../protocol/README.md#protocol-parameters)). With `--config`, the spec
comes from the config file. A trace folder does not record its spec, but its report does:
`jam_spec` in `reports/<target>/<trace>/report.json`. Replay or decode a `tiny` trace with
`--spec tiny`. All traces published before the current `fuzz` spec are `tiny` traces.

## Fuzzer Config Files

The `--config <file>` flag passes a polkajam-fuzz TOML config file to the fuzzer. The configs
used for the conformance lanes are in
[criteria/fuzzer_configs](../criteria/fuzzer_configs), one per lane
(`l0_fuzz.toml`, `l1_fuzz.toml`, `l1_full.toml`, ...).

When `--config` is set:
- All lane-defining fields come from the file: spec, profiles, steps, Safrole, mutations, work
  items, verbosity and timeouts. The command-line flags and `JAM_FUZZ_*` variables for these
  fields are ignored.
- The script still passes the per-session values `--seed`, `--trace-dir` and `--target-sock`.
  `--seed` and `JAM_FUZZ_SEED` still apply.
- The file must set `jam_spec`. `--spec` may be omitted. When given, it must equal `jam_spec`.
  The value is also used to start the target and to decode the traces.
- In trace mode (`--source trace`) the script adds `--max-mutations 0` and `--trace-traces`.

Run one conformance lane against a target and publish the result:
```
./fuzz-workflow.py --targets jamduna --config ../criteria/fuzzer_configs/l0_fuzz.toml --skip-get --report-publish
```
This is what the `conformance` recipe in the `justfile` does.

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
- `traces`: a sequence of binary (`.bin`) files for each of the executed steps, a block and the
  pre- and post-state. This also includes a corresponding file for the genesis state, and a
  report with the difference in the last step between the two implementations.
- `report`: this includes a textual (`.json`) representation of (at least) the last two steps
  of the trace, together with their binary files. It also includes the same binary report of
  the `traces` folder, and its textual (`.json`) representation.

    Note that this directory can include more steps. This is tied to the reason why we need two
    steps in any case. Although strictly we only need the last step to see the different results
    in both implementations, we may want to reproduce the error for debugging and correction.
    This may require importing the parent block of the one we attempted to import in the last
    step, and so we need to provide the step that produced said block. In the simplest cases,
    this is just the previous step. However, when using "Mutations" (see below) we may have
    several intervening steps which proposed blocks that could not successfully be imported,
    which means the parent block was produced further behind the previous step.

It is useful to run these workflows several times by varying the fuzzing parameters. Where there
are mismatches, the resulting trace is a potential test-case. The result should be analysed and
if it reveals a unique scenario, it should be added to the test battery by copying the important
part of the trace to `reports` on the Jam-conformance repo.

Running the same command again, with the same parameters and the same seed, should produce
essentially the same execution.

### Starting the Fuzzer in Local Mode

The basic command syntax is:
```
./fuzz-workflow.py --target [[<count>]<target>[,...] | all]
```

where:
- `<count>` is an optional integer specifying the number of parallel instances (defaults to 1)
- `<target>` is the target name
- Multiple targets are comma-separated
- `all` runs all available targets

#### Basic Examples

Run a single target:
```
./fuzz-workflow.py --target jamduna
```

Run multiple instances of the same target (e.g., 3 instances):
```
./fuzz-workflow.py --target 3jamduna
```
This downloads the target once and executes three parallel fuzzing sessions, storing logs, traces,
and reports in separate session directories (one per instance).

Run multiple different targets:
```
./fuzz-workflow.py --target jamduna,gossamer,fastroll
```

Run multiple targets with different instance counts:
```
./fuzz-workflow.py --target 3jamduna,2gossamer,fastroll
```

Run all available targets:
```
./fuzz-workflow.py --target all
```

#### Controlling Randomness

By default, each run uses a random seed. To reproduce a run, pass the seed that the fuzzer prints
at the top of its log:
```
./fuzz-workflow.py --target <target> --seed <seed>
```

The seed is either `0x` followed by 64 hex characters, or any passphrase. The `JAM_FUZZ_SEED`
environment variable sets the same value, and `--seed` takes precedence over it.

When several targets run together, all of them use the given seed. Without a seed, each target
gets its own random seed.

#### Publishing Reports

To copy the session's report to `reports`, add the `--report-publish` flag (alias `--publish`):
```
./fuzz-workflow.py --target <target> --report-publish
```

The script publishes only a session that the target fails, that is, a session with an `error` in
its `report.json`. When the target passes, the script publishes nothing.

#### Optimizing Workflow

It is usually more convenient to download the target only once and then use it for successive
exploratory runs. This can be done by skipping all the main processing:
```
./fuzz-workflow.py --target <target> --skip-run --skip-report
```

To re-use the same target without downloading:
```
./fuzz-workflow.py --target <target> --skip-get [--report-publish]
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
  by the *Fuzzy* service during block authoring. Only active if `--profile` is set to `fuzzy`.

#### Mutation Testing
- `--max-mutations <n>` - Maximum number of mutations per block. Mutations are variations of known
  good blocks used to test fork handling and invalid block rejection.
- `--mutation-ratio <ratio>` - Probability of generating mutations. Only active if
  `--max-mutations > 0`.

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
- `--verbosity <n>` - Fuzzer log verbosity, `0` to `3`. Defaults to `1`. Also used in trace mode.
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
./fuzz-workflow.py --target [[<count>]<target>[,...] | all] --source trace [--skip-get] [--report-publish]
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
- `--omit-log-tail` - Suppress log excerpts at the end of each target/trace run

#### Basic Examples

Run a single target against all traces:
```
./fuzz-workflow.py --target jamduna --source trace --skip-get --report-publish
```

Run multiple targets against all traces:
```
./fuzz-workflow.py --target jamduna,gossamer,fastroll --source trace --skip-get --report-publish
```

Run all available targets:
```
./fuzz-workflow.py --target all --source trace --skip-get --report-publish
```

Suppress log output for cleaner reports:
```
./fuzz-workflow.py --target jamduna,gossamer,fastroll --source trace --skip-get --report-publish --omit-log-tail
```

### Generated Artifacts

Running the Fuzzer in trace mode also creates a `<session_directory>` with path
`<current_directory>/sessions/<session_id>`. It contains:
- Fuzzer and target logs in `<session_directory>/logs`
- A directory `sessions/failed_traces_reports/<session_id>` that contains the reports for each
  session that did not finish successfully.

  Each element in this directory corresponds to a combination target/trace that did not succeed.
  For each such case, a pair of binary (`report.bin`) and textual (`report.json`) files is
  created inside `<session_id>/<target>/<trace_id>`.

The above organization ensures that all the failing test cases can be found inside
`failed_traces_reports`, even across several testing sessions; and that for each particular
testing session, all the failing reports can be found easily under one root directory.

These reports are freshly generated by this session, and should be similar, but not necessarily
equal, to a report generated for the same target/trace combination in local mode.

### Trace Mode Parameters

The parameters that affect block production (profiles, mutations, service settings) are ignored in
trace mode since blocks are read from existing traces rather than generated. However, several
parameters are available to control trace execution and filtering:

#### Trace Selection
- `--first-trace <id>` - Only process traces equal to or later than this trace ID
- `--trace-count <n>` - Process this many traces (0 means all, default: all)
- `--ignore-traces <id1,id2,...>` - Skip specific traces by ID (e.g., "1234567890,1234567891")
- `--delete-bad-traces` - Remove invalid traces (fewer than two steps) from the battery

#### Output Control
- `--discard-logs` - Remove target and fuzzer logs to save space (retained if errors occur)
- `--omit-log-tail` - Suppress log excerpts in output for cleaner reports

#### Examples

Process only traces after a specific ID:
```
./fuzz-workflow.py --target all --source trace --first-trace 1234567890
```

Process only the first 10 traces:
```
./fuzz-workflow.py --target all --source trace --trace-count 10
```

Skip specific problematic traces:
```
./fuzz-workflow.py --target all --source trace --ignore-traces 1234567890,1234567891
```

Save disk space by discarding logs:
```
./fuzz-workflow.py --target all --source trace --discard-logs --omit-log-tail
```

# A Note on Fuzzer Mutations

The concept of mutation was referred above. We give a brief explanation of what that means.

In the base case, there are no mutations and the Fuzzer proceeds linearly: each step produces a
new block, using as parent the one produced and imported (and finalized) in the previous step.

Mutations introduce the possibility of generating forks in the testing procedure, and checking
how the node behaves when dealing with potentially unsound blocks.

We can allow up to a certain number (parameter specified) of mutations per block. Mutations are
generated probabilistically, depending ultimately on the parameter `--mutation-ratio`, and are
siblings of the original block they mutate from, that is, they have the same chain parent. It is
guaranteed that the original block is processed after all its mutations, and only the original
block is finalized. This means that when we finish dealing with a block and its mutations and
advance to another block, it will be built on top of the previous original block.

Each mutation is handled in a different step, which means that the parent of an imported block
was not always produced in the previous step.
