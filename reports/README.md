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

## Results

The teams of a GP version are the `<target>.txt` files in its `summaries/` folder, and the columns
of its summary table. The metadata of each team, for example its language, is in
[`registry/targets.json`](../registry/targets.json). The GP versions and their status are in
[`registry/gp-versions.json`](../registry/gp-versions.json).

| GP version | Summary table |
|---|---|
| 0.8.1 | [`0.8.1/summaries/summary-table.md`](./0.8.1/summaries/summary-table.md) |
| 0.8.0 | `0.8.0/summaries/summary-table.md`, in the archive |
| 0.7.2 | `0.7.2/summaries/summary-table.md`, in the archive |
| 0.7.1 | No summary table. The archive has `0.7.1/summaries/<target>.txt` |
| 0.7.0 | No summary table. The archive has `0.7.0/summaries/<target>.txt` |
| 0.6.7 | No summaries. The archive has only traces and reports |

Decompress an archived version before you read it, for example
`scripts/archive.sh decompress reports/0.8.0`.
