# AGENTS.md

Instructions for the AI agents that work in this repository. Human contributors can use them
too.

## Purpose

This repository holds the material for the JAM conformance tests. It has the fuzzer protocol, the
conformance criteria, and the fuzz traces and reports of each Gray Paper (GP) version. It also has
the scripts that run the targets against the fuzzer. It is not the official audit process.

The fuzzer is `polkajam-fuzz`. Its source is in [polkajam](https://github.com/paritytech/polkajam),
not here. A target is a JAM implementation under test. It runs in Docker and talks to the fuzzer
over a Unix domain socket.

The fuzzer is not a reference implementation. The GP is the only authority. When the fuzzer and a
target disagree, either one can be wrong. Use the GP to find which one.

## Layout

| Path | Content |
|---|---|
| `protocol/` | Fuzzer protocol spec (`README.md`, `fuzz-v1.asn`), `minifuzz/` self-test tool, `examples/<gp>/` message sessions |
| `registry/` | Reference data: `targets.json` (the targets and their team metadata), `gp-versions.json` (the GP versions and their tooling) |
| `scripts/` | Workflow scripts, `justfile` recipes |
| `reports/<gp>/traces/<trace>/` | Published traces |
| `reports/<gp>/reports/<target>/<trace>/` | `report.bin` and `report.json` of a trace that the target fails |
| `reports/<gp>/summaries/` | `<target>.txt` (one result for each trace) and `summary-table.md` |
| `reports/<gp>/lanes/` | `<target>.txt` (one result for each conformance lane run with `--config`) |
| `reports/<gp>.tar.zst/` | Archive of an old GP version, in parts |
| `criteria/` | Conformance lanes (`conformance-matrix.md`) and their fuzzer configs (`fuzzer_configs/`) |
| `benchmarks/` | Performance data of the targets for the conformance dashboard |
| `webapp/` | Web UI that starts `fuzz-workflow.py` sessions |

`protocol/`, `scripts/`, `reports/`, `benchmarks/` and `webapp/` each have a `README.md` with the
full details. Read it before you change that directory.

## Setup

- Python 3.11 or later. `fuzz-workflow.py` uses `tomllib`.
- [jam-types-py](https://github.com/jam-conformance/jam-types-py), at the release of the GP
  version (tag `v<gp>`). The scripts decode `.bin` files with it. With a different release, the
  `.json` files are wrong or the decode fails.
- `POLKAJAM_FUZZ_BIN`: the path of the `polkajam-fuzz` binary. `polkajam-fuzz --version` prints
  the GP version, for example `(GP 0.8.1)`. The scripts use this version, unless `--gp-version`
  gives a different one.
- Docker, for the target images.

Run the scripts from `scripts/`. `fuzz-workflow.py` writes `targets/` and `sessions/` in the current
directory. Git ignores these two directories.

## Commands

From `scripts/`:

```sh
./target.py list --gp-version 0.8.1        # targets of one GP version
./target.py get <target>                   # download the target
./fuzz-workflow.py --list-targets --gp-version 0.8.1

# Local mode: the fuzzer makes new blocks until the target disagrees or max steps.
./fuzz-workflow.py -t <target> --skip-get
./fuzz-workflow.py -t <target> --skip-get --seed <seed>     # repeat a run
./fuzz-workflow.py -t <target> --skip-get --config ../criteria/fuzzer_configs/l0_fuzz.toml

# Trace mode: replay all published traces of the GP version.
./fuzz-workflow.py -t all --source trace --skip-get --report-publish --parallel

./generate-report.py <traces-dir> --spec fuzz              # decode the last steps again
./generate-summary-table.py ../reports/0.8.1/summaries     # write summary-table.md
./archive.sh decompress ../reports/0.8.0                   # restore an archived version
```

From `protocol/`, the self-test of a target against the example sessions:

```sh
python minifuzz/minifuzz.py --spec fuzz -d examples/0.8.1/forks --target-sock /tmp/jam_target.sock
```

The `justfile` has the recipes `download`, `explore`, `replay` and `conformance`.

- `--report-publish` (alias `--publish`) copies the traces and reports to `reports/<gp>/`. Without
  it, the results stay in `sessions/<id>/`. `--base-dir` sets a different directory.
- `--spec` is `tiny`, `fuzz` or `full`. The default is the `spec` of the GP version in
  `registry/gp-versions.json`.
- With `--config`, the TOML file sets the spec, the steps, the mutations and the other lane
  fields. The script ignores the command-line flags for these fields, except `--seed`.
- A session id is the Unix time, or `<Unix time>_<4 digits>` when more than one target runs.

## Data rules

- Do not edit a `.bin` file. The scripts decode the `.json` files from the `.bin` files. Do not
  edit them by hand. `generate-report.py` decodes the last steps of a trace again, into
  `./report/`.
- A trace folder has step files `NNNNNNNN.bin` and `NNNNNNNN.json`, and can have `genesis.bin`.
- A trace folder does not record its spec. Its report does: `jam_spec` in `report.json`. The traces
  from before the `fuzz` spec are `tiny` traces. `fuzz-workflow.py` takes the spec of the GP
  version, so give `--spec` only to override it. A replay with the wrong spec fails at
  `Initialize`.
- A local run (not a trace replay) passes only with no `error` and `stats.steps` equal to
  `config.max_steps`. A run that stops early has no `error` too, but it is not a pass.
- A report folder exists only for a trace that the target fails. `fuzz-workflow.py` does not
  delete reports. When a target passes a trace again, delete `reports/<target>/<trace>/`.
- After a change in `summaries/<target>.txt`, run `generate-summary-table.py`. Do not edit
  `summary-table.md` by hand.
- The summary symbols are: 🟢 pass, 🔴 fail, 💀 the target or the fuzzer stopped with no report,
  ⚪ no result.
- Keep disputed traces, also after all teams pass them.
- GitHub limits the file size, so `archive.sh` splits an archive in parts (default 10M). Decompress
  an archive before you use it. Compress it again with `archive.sh compress`. The archive is
  deterministic, so an unchanged folder gives no git change.
- The fuzzer makes the sessions in `protocol/examples/`. Do not edit them by hand.
- To add, move, rename or remove a target, edit `registry/targets.json`. Follow the rules in
  `registry/README.md`. A run uses only the targets with its GP version.
- Each fact of `registry/` is in one place only. Do not copy a target list, a language or the
  tooling of a GP version into a README. Link to the registry file.
- For a new GP version, follow the checklist in `scripts/README.md`.

## Triage of a mismatch

- Read the GP before you call a mismatch a target fault or a fuzzer fault.
- When many targets fail the same trace, the fuzzer can be wrong. When all other targets pass it,
  the fault is probably in the target. Check it in the GP.
- The PR of a fuzzer campaign (for example PR #212, `[0.8.0] Fuzzer Campaign`) can list
  deviations. A deviation is an open GP pull request that the fuzzer already applies.
- The targets must apply the listed deviations too. A fault from a listed deviation is a target
  fault.
- The session features are the bitwise AND of the two `PeerInfo` messages. A target can announce
  bits that the fuzzer does not know. A fault is only a bit that one party requires and the other
  does not announce.
- Without `feature-ancestry`, the target skips the lookup-anchor check. A target that then rejects
  a block because it does not know the lookup-anchor header has a fault.
- The text of an `Error` message is free. A target sends `Error` only for a protocol error, for
  example an import failure. An internal error that stops the session closes the connection.

## Writing rules

- Write the documentation in ASD-STE100 Simplified Technical English. Use the active voice and
  the simple tenses.
- Use a maximum of 20 words for an instruction and 25 words for other sentences.
- Do not use `-ing` forms, contractions, idioms or the em dash (U+2014).
- Do not use emoji. The status symbols of the summaries are data, not emoji.
- In a new markdown file, keep the lines at 100 characters or less. In a file that already
  exists, keep its line length. Do not break code, URLs or tables.
- The protocol spec (`protocol/README.md`, `protocol/fuzz-v1.asn`) does not name a GP version or
  a GP section number. Refer to a GP function or concept by its name.

## Checks

The repository has no test suite and no CI. Check a change yourself:

- Script change: `python3 -m py_compile scripts/*.py`, then
  `./fuzz-workflow.py --list-targets --gp-version <gp>`. When the fuzzer and Docker are available,
  also do a short run with `--config ../criteria/fuzzer_configs/l0_fuzz.toml`.
- Documentation change: make sure that each relative link and anchor resolves.

## Git

Start the commit subject with the area, for example `scripts: ...`, `registry: ...` or
`protocol: ...`. A campaign uses the GP version, for example `[0.8.1] Campaign`. A cross run of
the traces uses `cross: <gp>`.
