# JAM Conformance Fuzzer Web App

Web UI for running fuzzing sessions against JAM implementations. The app wraps
`scripts/fuzz-workflow.py`, launching it as a subprocess per session and
streaming its output to the browser in real time via WebSocket.

Each session runs `fuzz-workflow.py` in local mode with the `fuzz` spec. The
script gets the GP version from `polkajam-fuzz --version`. The app does not
publish: no session writes to `reports/<gp>/`. The results stay in the session
directory (see [Session artifacts](#session-artifacts)).

## Prerequisites

- Python 3.11 or later (`fuzz-workflow.py` uses `tomllib`)
- The `polkajam-fuzz` binary (prebuilt or compiled from source)
- Docker. All targets run in Docker containers.

## Install

```bash
./install.sh
```

This creates a virtual environment at `~/.local/pip/fuzz-app` and installs
the dependencies (`fastapi`, `uvicorn[standard]`, `jam-types`).

`requirements.txt` pins the jam-types release to the GP version of the fuzzer
(tag `v<gp>`, for example `v0.8.1`). With a different release, the decode of
the traces fails. When the fuzzer moves to a new GP version, change the pin
and run `./install.sh` again.

## Configuration

The app reads defaults from `config.json` in the app directory. Environment
variables override config file values, which override hard-coded defaults.

```json
{
  "polkajam_fuzz_bin": "/path/to/polkajam-fuzz",
  "scripts_dir": "../scripts",
  "targets_dir": "../scripts/targets",
  "sessions_dir": "./sessions",
  "max_steps": 1000000,
  "max_mutations": 5,
  "mutation_ratio": 0.1,
  "profile": "full",
  "fuzzy_profile": "rand",
  "safrole": false,
  "skip_slots": false
}
```

`polkajam_fuzz_bin` and `scripts_dir` are required -- the app will refuse
to start if either is missing (empty or unset in both config and environment).
`scripts_dir` must point to the `scripts/` directory of the repository, which
contains `fuzz-workflow.py`. The app reads the targets from `registry/targets.json`
next to it, or from `JAM_FUZZ_TARGETS_FILE` when it is set.

The app resolves a relative path from the app directory, not from the current
directory.

`targets_dir` is the directory for the downloaded targets. If you do not set
it, `fuzz-workflow.py` uses `targets/` in the current directory of the server.
With `start.sh`, this is `webapp/targets`.

`sessions_dir` is the directory for the session artifacts. The default is
`sessions/` in the current directory of the server.

The other fields set the default values for the UI configuration panel.
They are served to the frontend via `GET /api/defaults` on page load.

### Environment variable overrides

Any config value can be overridden by setting the corresponding environment
variable. Environment variables take precedence over `config.json`.

| Config key | Environment variable | Description |
|------------|---------------------|-------------|
| `polkajam_fuzz_bin` | `POLKAJAM_FUZZ_BIN` | Path to the polkajam-fuzz binary |
| `scripts_dir` | `JAM_FUZZ_SCRIPTS_DIR` | Path to the scripts directory |
| `targets_dir` | `JAM_FUZZ_TARGETS_DIR` | Directory for the downloaded targets |
| `sessions_dir` | `JAM_FUZZ_SESSIONS_DIR` | Session artifacts directory (default: `./sessions`) |
| `max_steps` | `JAM_FUZZ_MAX_STEPS_DEFAULT` | Default max steps |
| `max_mutations` | `JAM_FUZZ_MAX_MUTATIONS_DEFAULT` | Default max mutations |
| `mutation_ratio` | `JAM_FUZZ_MUTATION_RATIO_DEFAULT` | Default mutation ratio |
| `profile` | `JAM_FUZZ_PROFILE_DEFAULT` | Default profile |
| `fuzzy_profile` | `JAM_FUZZ_FUZZY_PROFILE_DEFAULT` | Default fuzzy profile |
| `safrole` | `JAM_FUZZ_SAFROLE_DEFAULT` | Default safrole toggle |
| `skip_slots` | `JAM_FUZZ_SKIP_SLOTS_DEFAULT` | Default skip-slots toggle |
| -- | `GITHUB_TOKEN` | GitHub token; avoids API rate limits when downloading repo targets |

The app sets these variables for each `fuzz-workflow.py` subprocess:

- `JAM_FUZZ_SESSION_ID`, `JAM_FUZZ_MAX_STEPS` and `JAM_FUZZ_SEED`, from the
  request.
- `JAM_FUZZ_SESSIONS_DIR`, from `sessions_dir`.
- `JAM_FUZZ_REMOTE_TIMEOUT=120`: the fuzzer waits at most 120 s for a target
  response.
- `JAM_FUZZ_TARGETS_DIR`, from `targets_dir`, if it is set.
- `POLKAJAM_FUZZ_BIN`, from `polkajam_fuzz_bin`.
- `JAM_FUZZ_SAFROLE` and `JAM_FUZZ_SKIP_SLOTS`, if the request enables them.

## Start

```bash
./start.sh
```

If `polkajam_fuzz_bin` is set in `config.json`, no environment variable
is needed. Otherwise pass it on the command line:

```bash
POLKAJAM_FUZZ_BIN=/path/to/polkajam-fuzz ./start.sh
```

Then open `http://localhost:8000` in a browser.

**Security:** `start.sh` binds the server to `0.0.0.0`, so all hosts on the
network can open it. The app has no authentication, and it starts processes
and Docker containers. Use it only on a trusted network. To accept only local
connections, change `--host 0.0.0.0` to `--host 127.0.0.1` in `start.sh`.

## Interface

The UI is a single page with three areas: Configuration, Bulk Operations,
and the Sessions table. A collapsible log viewer appears below the table
when a session is selected.

### Configuration

The top panel contains all parameters for launching a fuzzing session:

- **Target** -- dropdown populated from `registry/targets.json`, sorted
  alphabetically. The list shows only the targets with the GP version of the
  fuzzer. An `-- all --` option launches one session per target in parallel.
- **Max Steps** -- number of fuzzing steps before the session ends.
- **Seed** -- RNG seed for reproducibility: `0x` followed by 64 hex
  characters, or any passphrase. You can paste the seed of a report. A reload
  button next to the field generates a new random value. The seed is
  preserved after starting a session so it can be reused.
- **Profile** -- the work-report profile passed to the fuzzer
  (`full`, `fuzzy`, `empty`, `preimages`, `storage`). Default: `full`.
- **Fuzzy Profile** -- sub-profile for the fuzzy service
  (`rand`, `full`, `empty`, `mem-check`, `storage`, `preimages`,
  `management`, `services`). Default: `rand`. Only meaningful when
  Profile is set to `fuzzy` or `full`.
- **Max Mutations** / **Mutation Ratio** -- control how aggressively the
  fuzzer mutates step blocks.
- **Safrole** -- enables safrole mode. When checked, Max Mutations and
  Mutation Ratio are forced to 0 and their inputs are disabled.
- **Skip Slots** -- enables slot skipping in the fuzzer.

Two buttons sit below the parameters:

- **Start** -- starts the target container and the fuzzer. Start does not
  download the target. Use Download first.
- **Download** -- pulls the Docker image of the target (or downloads the
  release of a repo target) and does not run a fuzzing session.

### Bulk Operations

A second panel with buttons that act on all sessions at once:

- **Stop** -- stops all running/downloading sessions.
- **Pause** -- pauses all running sessions (sends SIGSTOP to the process
  group and pauses the Docker container).
- **Resume** -- resumes all paused sessions.
- **Clean** -- removes all finished/stopped/failed sessions from the list.

### Sessions table

Each row represents one session. Columns: Session ID, Target, Started,
Status, and Actions. Click any column header to sort by that column; click
again to reverse the order. A small arrow indicates the active sort
direction. The table refreshes every second.

The Status column shows the current state (`running`, `downloading`,
`paused`, `stopping`, `completed`, `downloaded`, `failed`, `stopped`) and,
for running sessions, the current step count (e.g. `running step 1234 / 1000000`).

A session is `failed` when `fuzz-workflow.py` exits with a non-zero code, or
when one of the last 10 lines of the fuzzer log contains "error". A target
mismatch gives `failed`.

Clicking a session row does two things:

1. Populates the Configuration panel with the parameters that were used to
   start that session, so the same config can be reused or tweaked for a
   new run.
2. Toggles the log viewer for that session. Click the same row again to
   collapse it.

### Per-session actions

Each row has action buttons depending on the session state:

- **Pause / Resume** -- available for running sessions started with
  "Start" (not "Download"). Sends SIGSTOP/SIGCONT to the process group
  and pauses/unpauses the Docker container.
- **Stop** -- sends SIGTERM to the process group, waits 2 seconds, then
  SIGKILL if still alive. Works for both running and downloading sessions.
- **Report** -- appears when the session has a `report/` directory, also for
  a `failed` session. It downloads a zip archive of `report/`: the last steps
  of the trace, and `report.bin` and `report.json`.
- **Remove** -- removes a finished/failed session from the list (does not delete
  files on disk).

### Log viewer

When a session row is selected, a log panel appears below the table. Three
buttons switch between log streams:

- **workflow** -- output of `fuzz-workflow.py` itself (target download and
  container management).
- **fuzzer** -- output of the `polkajam-fuzz` binary (step-by-step
  fuzzing progress, errors, state transitions).
- **target** -- stdout/stderr of the target implementation.

For a Download session, only the **workflow** button shows.

Logs are streamed in real time over a WebSocket connection. The viewer
auto-scrolls to new content. When the session finishes, a status line
is appended. The WebSocket is disconnected when the log panel is collapsed,
so inactive sessions don't consume resources.

## HTTP API

The UI uses these endpoints:

| Method | Path | Description |
|--------|------|-------------|
| `GET` | `/` | The UI page |
| `GET` | `/api/defaults` | Default values of the configuration panel |
| `GET` | `/api/targets` | Targets with the GP version of the fuzzer |
| `POST` | `/api/fuzz` | Start a session (`mode` is `start` or `download`) |
| `GET` | `/api/sessions` | All sessions |
| `GET` | `/api/sessions/{session_id}` | One session |
| `DELETE` | `/api/sessions/{session_id}` | Remove a session that is not active |
| `GET` | `/api/sessions/{session_id}/report` | Zip archive of `report/` |
| `POST` | `/api/sessions/{session_id}/stop` | Stop a session |
| `POST` | `/api/sessions/{session_id}/pause` | Pause a running session, or resume a paused session |
| `WS` | `/ws/logs/{session_id}?log=<type>` | Log stream; `<type>` is `workflow`, `fuzzer` or `target` |

## Session artifacts

Each session creates a directory under the sessions base path:

```
sessions/<session_id>/
  workflow.log                       # stdout/stderr of fuzz-workflow.py
  logs/
    fuzzer_<target>.log              # polkajam-fuzz output
    target_<target>.log              # target implementation output
  trace/                             # collected traces (binary)
  report/                            # last trace steps and report (after each fuzzer run)
```

Sessions are tracked in memory only. Restarting the server loses the session
list, but the files on disk remain.

## Concurrency

Multiple sessions run in parallel without conflict. Each gets its own
session ID, directory under `sessions/`, and ephemeral data directory
(`/tmp/jam_fuzz/{session_id}/` with the unix socket at `fuzz.sock` inside).
Session IDs are unix timestamps with a `_N` suffix appended on collision, so
even simultaneous launches (e.g. the "all" target option) get unique IDs.

## Troubleshooting

**Server does not start**
The server prints the cause. The possible causes are:

- `POLKAJAM_FUZZ_BIN` is not set, is not a file, or is not executable. Set
  `polkajam_fuzz_bin` or `POLKAJAM_FUZZ_BIN`.
- `scripts_dir` is not set. Set `scripts_dir` or `JAM_FUZZ_SCRIPTS_DIR`.
- `fuzz-workflow.py` is not in `scripts_dir`, or `registry/targets.json` is not
  next to it (and `JAM_FUZZ_TARGETS_FILE` is not set).

**Session fails immediately**
Check the workflow log. Common causes:

- The target is not available. Use Download first.
- Docker is not running.
- The installed jam-types release is not the GP version of the fuzzer. The
  decode fails. See [Install](#install).
- The target is for a different GP version. The UI lists only the targets
  of the fuzzer GP version, and `POST /api/fuzz` refuses the other targets.
- The target is removed (`"removed": true` in `targets.json`). The UI does not
  list it, and `POST /api/fuzz` refuses it.

**HTTP 403 rate limit when downloading targets**
This applies only to repo targets (a `repo` entry in `targets.json`). The
download fetches release information from the GitHub API. Without
authentication, the limit is 60 requests/hour. Set `GITHUB_TOKEN` to a
personal access token (no scopes needed for public repos) to raise the
limit to 5,000/hour.

**Orphaned processes and containers after server crash**
If the server is killed without graceful shutdown, subprocess trees may
survive. Find them with `ps aux | grep fuzz-workflow` or
`ps aux | grep polkajam-fuzz` and kill manually. Target containers can also
stay. Their name is `<target>-<session_id>`. Find them with `docker ps` and
stop them with `docker stop <name>`.
