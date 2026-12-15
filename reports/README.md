# Fuzzer Reports

## Organization

- Reports are stored **per team** in the `./<jam-version>/reports` subfolder.
- Traces are stored in the `./<jam-version>/traces` subfolder.
- Summaries are stored in the `./<jam-version>/summaries` subfolder.
- Conformance lane results are stored in the `./<jam-version>/lanes` subfolder, one
  `<target>.txt` for each team. Each line is one lane run: result, lane, session id, seed and
  steps.
- Each report is named after the **trace involved**.
- **Disputed traces** are preserved permanently, even after the dispute has been resolved for all teams.
- A large folder can be in compressed parts in `<folder>.tar.zst/`, because GitHub limits the
  file size. To restore it, run `scripts/archive.sh decompress <folder>` from the repository
  root, for example `scripts/archive.sh decompress reports/0.7.2`. The archive is for one full
  GP version. See
  [scripts](../scripts/README.md).

## Teams

### GP 0.8.1

* fastroll (rust)
* jam-lean (lean)
* jam-rs-verified (rust)
* jamduna (go)
* jamforge (scala)
* jamixir (elixir)
* jampy (python)
* javajam (java)
* pbnjam (ts)
* pyjamaz (python)

[Summary](./0.8.1/summaries/summary-table.md)

### GP 0.8.0

* jamduna (go)
* jamforge (scala)
* jampy (python)
* javajam (java)
* lasair (ocaml)
* pbnjam (ts)
* pyjamaz (python)
* turbojam (c++)
* vinwolf (rust)

Summary: `0.8.0/summaries/summary-table.md`, in the archive. Decompress `reports/0.8.0` first.

### GP 0.7.2

* boka (swift)
* fastroll (rust)
* gossamer (go)
* graymatter (elixir)
* jam4s (scala)
* jambda (rust)
* jamixir (elixir)
* jamzig (zig)
* jamzilla (go)
* jotl (lisp)
* new-jamneration (go)
* polkajam (rust)
* spacejam (rust)
* strawberry (go)
* tessera (python)
* tsjam (ts)
* typeberry (ts)

Summary: `0.7.2/summaries/summary-table.md`, in the archive. Decompress `reports/0.7.2` first.
