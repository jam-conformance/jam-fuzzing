# Fuzzer Performance Reports

Performance reports are available from protocol version 0.7.0 and provide
benchmarking data across some of the public JAM test vector traces.

Many teams are still providing non-optimized binaries, and the focus for M1 is
on conformance rather than performance. However, this is a good opportunity to
share some results and start looking into performance considerations. This is
especially important since the fuzzer will run for a significant number of steps
(currently exact number is undefined) and we cannot wait indefinitely for
targets to complete execution.

## Testing Environment

The reports of GP 0.8.1 come from a Scaleway Elastic Metal server:

- **CPU**: AMD Ryzen 5 PRO 3600, 6 cores and 12 threads, up to 4.2 GHz
- **Memory**: 16 GB
- **OS**: Debian GNU/Linux 13, Linux 6.12

The server has no benchmark tuning. It uses the default kernel parameters. Frequency boost is
on, and the `amd-pstate-epp` driver with the `powersave` governor changes the CPU frequency with
the load. SMT and the CPU vulnerability mitigations are on. [0.8.1/bench-env.md](0.8.1/bench-env.md)
has the full environment of the run. The reports of earlier GP versions come from a different
machine.

`target.py run` starts each target container with these Docker parameters:

- `--cpuset-cpus`: the CPU set of `JAM_FUZZ_DOCKER_CPU_SET` (default: all cores)
- `--cpu-shares 2048`: High CPU priority (default is 1024)
- `--cpu-quota -1`: No CPU time limits (unlimited CPU usage)
- `--memory 16g`: Set memory limit to 16GB
- `--memory-swap 16g`: Set swap limit equal to memory (no additional swap)
- `--shm-size 1g`: Shared memory size for IPC operations
- `--ulimit nofile=65536:65536`: Increase file descriptor limit
- `--ulimit nproc=32768:32768`: Increase process/thread limit
- `--sysctl net.core.somaxconn=65535`: Increase socket connection backlog
- `--sysctl net.ipv4.tcp_tw_reuse=1`: Enable TCP TIME_WAIT socket reuse
- `--security-opt seccomp=unconfined`: Disable seccomp filtering for performance
- `--security-opt apparmor=unconfined`: Disable AppArmor restrictions
- `--cap-add SYS_NICE`: Allow process priority changes
- `--cap-add SYS_RESOURCE`: Allow resource limit modifications
- `--cap-add IPC_LOCK`: Allow memory locking (prevents swapping)

## Report Categories

Performance testing is currently run on the public jam-test-vectors traces to
allow easy reproduction and optimization. We plan to provide test traces that
target more aggressively the PVM in future testing cycles.

Current categories (see the jam-test-vectors
[traces README](https://github.com/jam-conformance/jam-test-vectors/blob/master/traces/README.md)):
- `fallback`: No work reports. No safrole.
- `safrole`: No work reports. Safrole enabled.
- `storage`: At most 6 storage-related work items per report. No Safrole.
- `storage_light`: like `storage` but with at most 1 work item per report.
- `preimages`: At most 6 preimage-related work items per report. No Safrole.
- `preimages_light`: like `preimages` but with at most 1 work item per report.
- `fuzzy`: The fuzzy service with a random profile. At most 6 work items per report. No Safrole.
- `fuzzy_light`: The fuzzy service with an empty profile. At most 1 work item per report. No
  Safrole.

## Report Structure

Performance reports are stored as JSON files with the following structure:

- `info`: Implementation metadata
  - `fuzz_version`: Fuzzer protocol version
  - `fuzz_features`: Fuzzer protocol features
  - `jam_version`: JAM protocol version (major, minor, patch)
  - `app_version`: Application version (major, minor, patch)
  - `app_name`: Application name
- `stats`: Performance statistics
  - `steps`: Total number of fuzzer steps
  - `imported`: Number of successfully imported blocks
  - `import_max_step`: Trace step that generated the maximum execution time
  - `import_min`: Minimum import time (ms)
  - `import_max`: Maximum import time (ms)
  - `import_mean`: Mean import time (ms)
  - `import_p50`: 50th percentile import time (ms) (aka. median)
  - `import_p75`: 75th percentile import time (ms)
  - `import_p90`: 90th percentile import time (ms)
  - `import_p99`: 99th percentile import time (ms)
  - `import_std_dev`: Standard deviation of import times

Example report structure can be seen in [0.7.2/polkajam/storage.json](0.7.2/polkajam/storage.json).

## Make the Reports

[jam-replay](../replay/README.md) makes the reports. It replays one trace against one target and
measures the time of each `ImportBlock`. A benchmark file is the `target` field of its report.

Get the traces from the jam-test-vectors tag of the GP version: `test_vectors` in
[registry/gp-versions.json](../registry/gp-versions.json). Each folder of `traces/` is one
category:

```sh
git clone --depth 1 --branch <tag> https://github.com/jam-conformance/jam-test-vectors
```

The `bench` recipe of `scripts/justfile` replays each category folder for one Docker target. It
first downloads the latest image or release of the target with `target.py get`. Then it starts
the target with `target.py run` for each category. Remove the folders of the categories that you
do not want. From `scripts/`:

```sh
just bench <target> <jam-test-vectors>/traces 0.8.1
```

The recipe builds `jam-replay` from `replay/` with cargo. To use a binary, set `JAM_REPLAY_BIN` to
its path, or to a name in `PATH`.

The recipe writes `<gp>/<target>/<category>.json` for each category that the target passes. It
keeps the reports and the target logs in `scripts/sessions/bench-<target>/`.

- The recipe stops before the first category when `<gp>` is not the GP version of `jam-replay`.
- When the target fails a category, the recipe deletes the file of an earlier run.
- When `jam-replay` does not replay a category (exit status 3), the file of an earlier run does
  not change.

After the runs, record the environment of the machine with
[`scripts/bench-env.sh`](../scripts/README.md#bench-envsh). Run it before you download a target
again, because the file records the digests of the measured images.

To replay one category against a target that already listens on a Unix socket, from
`benchmarks/`:

```sh
cargo build --release --manifest-path ../replay/Cargo.toml
../replay/target/release/jam-replay -d <jam-test-vectors>/traces/storage --spec tiny \
    --target-sock /tmp/jam_fuzz/fuzz.sock -o ../scripts/sessions/bench-<target>/storage \
    --bench-out 0.8.1/<target>/storage.json
```

The recipe uses the default time values of `jam-replay`: no step period and no link overhead.

- The replay sends each block directly after the previous answer. In a pause, the core of the
  target can go into a deep sleep state, and the wake-up time adds to the import time. A pause
  also lets the target do deferred work, for example a database commit, outside the measured time.
- The import time is the full round trip of `ImportBlock`. `jam-replay` itself needs about 10 µs
  of it.

`polkajam-fuzz` uses `--step-period 1000` and `--link-overhead 500` by default. The reports of
earlier GP versions come from the fuzzer. Do not compare them directly with the reports of the
recipe.

Run `jam-replay` on a core that is not in the CPU set of the target. With SMT, also keep the
second CPU of that core out of the set. On the GP 0.8.1 server, CPU n and CPU n+6 share a core:

```sh
JAM_FUZZ_DOCKER_CPU_SET=2-5,8-11 taskset -c 1 just bench <target> <jam-test-vectors>/traces 0.8.1
```

## Summary Tables and Visualization

The reports of one GP version are in `<gp>/<team>/<category>.json`.

`summary.sh` writes one markdown table file for each category to `<gp>/summary/`. Each file has
one table for each statistic, with the teams from the fastest to the slowest. The script needs
`jq`. Run it from `benchmarks/`:

```sh
GP_VERSION=0.7.2 ./summary.sh
```

`visualize.py` prints the comparisons in the terminal. `--path` is the folder of one GP version:

```sh
./visualize.py --path 0.7.2 --overall        # average over all categories
./visualize.py --path 0.7.2 --test storage   # one category (default: safrole)
./visualize.py --path 0.7.2 --impl polkajam  # all statistics of one team
./visualize.py --path 0.7.2 --all            # all categories
```

## Performance Dashboard

This repository provides the benchmark artifacts used by the
[JAM Conformance Dashboard](https://paritytech.github.io/jam-conformance-dashboard/).
It contains latency and throughput metrics (p50, p90, p99, mean, stdev)
for multiple JAM implementations, updated automatically for visualization
and comparison on the dashboard.
