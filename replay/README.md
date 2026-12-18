# jam-replay

`jam-replay` replays a JAM trace against a target of the [fuzzer protocol](../protocol/README.md).
It is the fuzzer side of the protocol, but it does not make blocks. It writes the same
`report.bin` and `report.json` as `polkajam-fuzz` in trace mode.

Use it to:

- Replay the published traces under `reports/<gp>/traces/`. See
  [With fuzz-workflow.py](#with-fuzz-workflowpy).
- Replay the jam-test-vectors traces and measure the import times. See
  [benchmarks/README.md](../benchmarks/README.md#make-the-reports).

## Build

The program needs stable Rust. From the repository root:

```sh
cargo build --release --manifest-path replay/Cargo.toml
```

The binary is `replay/target/release/jam-replay`. When you set `CARGO_TARGET_DIR`, it is in
`$CARGO_TARGET_DIR/release/`. `jam-replay --version` prints the GP version of the block format,
for example `jam-replay 0.1.0 (GP 0.8.1)`.

## Usage

```sh
jam-replay -d <trace folder> --spec <tiny|fuzz|full> --target-sock <socket> -o <report folder>
```

For example, a published trace:

```sh
jam-replay -d reports/0.8.1/traces/1796667738_3068 --spec fuzz \
    --target-sock /tmp/jam_fuzz/fuzz.sock -o /tmp/report
```

A trace folder has the step files `NNNNNNNN.bin` and can have `genesis.bin`. A step file is a
`TraceStep` (pre-state, block, post-state) or only a block. Without `genesis.bin`, the replay
starts from the post-state of the first step, as `polkajam-fuzz` does.

The jam-test-vectors traces use the `tiny` spec. The traces under `reports/<gp>/` use the `spec`
of the GP version in [registry/gp-versions.json](../registry/gp-versions.json).

| Option | Default | Content |
|---|---|---|
| `-d`, `--trace-dir` | | The trace folder |
| `-s`, `--spec` | | The spec of the trace: `tiny`, `fuzz` or `full` |
| `--target-sock` | `/tmp/jam_fuzz/fuzz.sock` | The Unix socket of the target |
| `-o`, `--report-dir` | `.` | The folder for `report.bin` and `report.json` |
| `--bench-out <file>` | | Also write the target info and statistics (a benchmark file) to this file, when the target passes the trace |
| `--timeout` | 30 | The timeout of each part of a target answer (the length prefix, then the payload), and of each write, in seconds. 1 or more |
| `--connect-timeout` | 60 | The time to wait for the socket of the target, in seconds. 1 or more |
| `--link-overhead` | 0 | The time to subtract from each import time, in microseconds. `polkajam-fuzz` uses 500 |
| `--step-period` | 0 | The minimum time between the start of two steps, in milliseconds. `polkajam-fuzz` uses 1000 |
| `--max-steps` | all steps | Replay only this number of steps |
| `--check` | | Load and check the trace, then stop. The program does not connect to a target |
| `-v`, `--verbose` | | Print the import time of each step |

| Exit status | Result |
|---|---|
| 0 | The target passes the trace |
| 1 | The report has an error |
| 2 | No report: the connection, the handshake or `Initialize` fails |
| 3 | No replay: an argument is wrong, or the trace does not load. The run tells nothing about the target |

A trace does not load when a file does not decode to its last byte, for example a file that is not
complete. A block of another GP version usually does not decode. The program also checks the spec:
the authorizer queue in the initial state has a fixed size for each spec.

## With fuzz-workflow.py

In trace mode, `--replayer jam-replay` replaces `polkajam-fuzz`. From `scripts/`:

```sh
./fuzz-workflow.py -t all --source trace --replayer jam-replay --skip-get --parallel
```

- The script builds the program with cargo, unless `JAM_REPLAY_BIN` gives a binary (a path, or a
  name in `PATH`).
- Without `--gp-version`, the script takes the GP version from `jam-replay --version`. When
  `--gp-version` gives a different version, the script stops before it starts a target.
- `--config` is a `polkajam-fuzz` file. The script refuses it with `--replayer jam-replay`.
- The exit status gives the summary symbol: 0 is 🟢, 1 is 🔴, 2 is 💀 and 3 is 👽. Thus a wrong
  `--spec` gives 👽, not 💀. The replayer log of the trace shows the load error.
- The program writes its report to `sessions/<id>/replay/<trace>/`. The script uses the report
  only for exit status 1.
- The script gives no step period and no link overhead, thus the steps follow each other with no
  pause. `polkajam-fuzz` waits 1000 ms between two steps.
- A target that closes the connection at `Initialize` gives 💀. With `polkajam-fuzz`, a trace
  with `genesis.bin` gives ⚪ in this case.

## Behavior

- The program announces the same features as `polkajam-fuzz` (`feature-fork`) and sends an empty
  ancestry. The handshake is strict: the target must announce each feature of the program.
- The trace gives the expected result of each step. When the pre-state root and the post-state
  root are equal, the import must fail. Else the target must give the post-state root.
- A step without states (only a block, or two null roots) has no expected result. The program
  accepts each answer of the target for such a step, and gives a warning at load.
- When the state root of the target is different, the program gets the target state with
  `GetState`. The report then has the state difference. Without the target state, the report has
  only the two roots.
- `polkajam-fuzz` compares the target with its own import of the block. `jam-replay` compares the
  target with the trace. For a valid trace with states in each step, the two give the same
  result.
- The decode of the target messages is as strict as in `polkajam-fuzz`. A message that does not
  decode stops the replay with the `communication` error of `polkajam-fuzz`. Examples: a string
  that is not UTF-8, a length prefix that is longer than necessary, or an unknown tag.
- When the trace expects an import failure and the target imports the block, the `exp` of
  `import_result_diff` is `error`. `polkajam-fuzz` writes the text of its own import error, but
  the trace does not keep this text.
- The import time starts before the send of `ImportBlock` and stops after the answer. The
  program makes all messages before the first step. Thus the time does not include the encode of
  the block. `polkajam-fuzz` encodes the block in the measured time, and it also imports the block
  itself at the same time.
- The statistics use the same computation as `polkajam-fuzz`.
- The `stats` field of the report is the trace side. It counts the steps and the imports that the
  trace expects. Its import times are 0, because the program imports no block.
- The `config` field has the source `trace`, no seed and no mutations. `max_steps` is the value of
  `--max-steps`, else 4294967295, as in `polkajam-fuzz`. The other fields have the default values
  of `polkajam-fuzz`. Its `version` is `jam-replay <version>`.

## GP Version

The block decoder follows the block format of one GP version: the `gp_version` macro in
[src/lib.rs](src/lib.rs). The decoder only finds the end of each part. The program sends the
bytes of the trace as they are.

For a new GP version:

1. Change the `gp_version` macro.
2. Copy the codec vectors of the new jam-test-vectors tag into `tests/data/`. See
   [tests/data/README.md](tests/data/README.md).
3. When the block format changes, update [src/block.rs](src/block.rs).
4. Run `cargo test`. Then run `jam-replay --check` on each category of the new jam-test-vectors
   traces and on the published traces of the version.

A trace of an archived GP version needs `polkajam-fuzz`.

## Checks

From `replay/`:

```sh
cargo test
cargo clippy --all-targets
```

The tests:

- Decode the codec blocks of jam-test-vectors. Each list of a block has at least one item in one
  of these blocks, and the tests check where the header stops.
- Replay a small synthetic trace against a mock target, one test for each outcome of the report
  and for each kind of malformed answer.
- Run the binary against the mock target and check each exit status.
