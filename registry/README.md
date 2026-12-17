# Registry

The registry holds the reference data of the conformance programme. The scripts, the webapp and
other tools (for example dashboards) read it. Each fact is in one place only.

| File | Content |
|---|---|
| [`targets.json`](targets.json) | The targets, their run configuration and their team metadata |
| [`gp-versions.json`](gp-versions.json) | The GP versions and their tooling |

## targets.json

One entry for each target. The key is the target name. An entry has these fields:

| Field | Required | Content |
|---|---|---|
| `image` | One of `image` and `repo` | Docker image of the target |
| `repo`, `file`, `cmd`, `args`, `env` | No | Run configuration of a release file from GitHub |
| `gp_version` | Yes | The GP version that the target implements |
| `language` | Yes | The implementation language, in lowercase, for example `rust` or `ts` |
| `variant_of` | No | The main target of the same team, for a second target such as an interpreter build |
| `formerly` | No | The old names of the target. Old reports, summaries and benchmarks keep the old name |
| `homepage` | No | The URL of the project |
| `removed` | No | `true` for a target that has published results, but does not run anymore |

A removed entry has no run configuration. Its `gp_version` is the last version with results.
`target.py` and the webapp ignore it.

Rules:

- To add a target, add an entry with `image`, `gp_version` and `language`.
- To move a target to a new GP version, change its `gp_version`. A run uses only the targets
  with its GP version.
- To rename a target, rename the entry and add the old name to `formerly`.
- To remove a target that has published results, keep the entry. Delete the run configuration
  and set `"removed": true`.

`target.py` reads `JAM_FUZZ_TARGETS_FILE` or `--targets-file` in place of this file, when you set
one of them. The webapp reads `JAM_FUZZ_TARGETS_FILE`.

## gp-versions.json

One entry for each GP version that has published results. The key is the GP version. An entry
has these fields:

| Field | Content |
|---|---|
| `status` | `current` for the version of the current campaign, `archived` for the other versions. Exactly one version is `current` |
| `spec` | The default spec of the version: the spec of its traces and of its small spec lanes, `tiny` or `fuzz` |
| `conformance` | `true` when the conformance programme accepts the version |
| `fuzzer` | The `polkajam-fuzz` release of the version, or `null` when it is not known |
| `jam_types_py` | The [jam-types-py](https://github.com/jam-conformance/jam-types-py) tag of the version, or `null` when there is none |
| `test_vectors` | The [jam-test-vectors](https://github.com/jam-conformance/jam-test-vectors) tag of the version. The benchmarks use its traces |

`fuzz-workflow.py` uses this file:

- The `current` version is the default GP version, when `polkajam-fuzz --version` gives none.
- Without `--spec` and `--config`, the spec of the GP version is the default spec. Thus a replay
  of the traces of an old version uses the correct spec.

For a new GP version, add an entry, set its `status` to `current` and set the previous version to
`archived`. See the checklist in [scripts/README.md](../scripts/README.md#new-gray-paper-version-checklist).
