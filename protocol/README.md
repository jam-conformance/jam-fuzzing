# JAM Conformance Testing Protocol

The fuzzer is a JAM protocol conformance test tool. It validates third-party
implementations (the "target") against the expected behavior.

Through targeted testing, the fuzzer exercises the target implementation,
verifying its conformance with the protocol by comparing key elements
(state root, key-value storage, etc.) against locally computed results.

In this case, the testing approach is strictly **black-box**, with no knowledge
of or access to the internal structure of the system under test.

## Workflow

The conformance testing process follows these steps:

1. Select a **run seed** for deterministic and reproducible execution.  
2. Generate a block using the internal authoring engine (or also a precomputed
   trace for a different reference).
3. Optionally mutate the block before processing (e.g. fault injection).
4. Locally import the block.  
5. Forward the block to the target implementation endpoint for processing.  
6. Retrieve the **posterior state root** from the target and compare it with the
   locally computed one: If the roots match, move on to the next iteration (step 2).  
7. Attempt to read the target's full **key/value storage**.
8. Terminate the execution and produce an execution **report** containing:  
   - **Seed**: The used seed value for deterministic reproduction.  
   - **Inputs and Results**: Prior state, block, and the locally computed
     posterior state.
   - **Target Comparison**: If the target's posterior state is available,
     a _diff_ relative to the expected posterior state.  

The resulting report can be used to construct a precise, specialized test
vector designed to immediately reproduce the discrepancy observed in the target
implementation.

## No Reference Implementation

As there will never be a reference implementation, and the Graypaper is the only
authoritative specification, treating the local fuzzer engine as a reference is
thus inaccurate.

A mismatch between the fuzzer expectation and the target does not automatically
imply an issue with the target. In case of discrepancy, the resulting test
vector should be reviewed, and the expected behavior verified against the
Graypaper to resolve the inconsistency.

## Protocol

The fuzzer communicates with target implementations using a synchronous
**request-response** protocol over Unix domain sockets.

### Protocol Messages

Schema file: [fuzz-v1](./fuzz-v1.asn)

**Note**: The `Header` included in the `Initialize` message may be eventually
used - via its hash - to reference the associated state. It is conceptually
similar to the genesis header: like the genesis header, its contents do not
fully determine the state. In other words, the state must be accepted and
stored exactly as provided, regardless of the header's content.

### Messages Codec

All messages are encoded according to the **JAM codec** format. Prior to
transmission, each encoded message is prefixed with its length, represented as a
32-bit little-endian integer.

#### Encoding Examples

These are two encoding examples.  
For a complete set of examples from an actual session, see the [examples](./examples) directory.

**PeerInfo**

```json
{
  "peer_info": {
      "fuzz_version": 1,
      "fuzz_features": 2,
      "jam_version": {
        "major": 0,
        "minor": 7,
        "patch": 0
      },
      "app_version": {
        "major": 0,
        "minor": 1,
        "patch": 25
      },
      "app_name": "fuzzer"
  }
}
```

Encoded:

```
0x0001020000000007000001190666757a7a6572
```

- `00`: message variant discriminant (`peer_info`)
- `01`: fuzzer version
- `02000000`: fuzzer features
- `000700`: jam version
- `000119`: application version
- `06`: application name length
- `66757a7a6572`: application name

**StateRoot**

```json
{
  "state_root": "0x4559342d3a32a8cbc3c46399a80753abff8bf785aa9d6f623e0de045ba6701fe"
}
```

Encoded:
```
0x024559342d3a32a8cbc3c46399a80753abff8bf785aa9d6f623e0de045ba6701fe
```

- `02`: message variant discriminant (`state_root`)
- `45..fe`: state root

**Error**

```json
{
    "error": "Chain error: block execution failure: preimages error: preimage not required"
}
```

Encoded:
```
0xff4c436861696e206572726f723a20626c6f636b20657865637574696f6e206661696c7572653a20707265696d61676573206572726f723a20707265696d616765206e6f74207265717569726564
```

- `ff`: message variant discriminant (`error`)
- `4c`: message length
- `43..64`: message

#### Connection Setup

1. **Target Setup**: The target implementation must bind to a named
  `SOCK_STREAM` Unix domain socket and listen for connections
   (e.g., `/tmp/jam_target.sock`).
2. **Fuzzer Connection**: The fuzzer connects to the target's socket to
   establish the communication channel.
3. **Handshake**: Both peers exchange `PeerInfo` messages to identify
   themselves and negotiate protocol versions and supported features.
   The target waits to receive the fuzzer's `PeerInfo` message before
   sending its own.

The fuzzer applies these rules to the `PeerInfo` of the target:

- A different `fuzz_version` ends the session.
- A different `jam_version` gives only a warning. The session continues.
- If the target does not announce a feature that the fuzzer requires, the
  session ends (see [Features](#features)).
- The fuzzer ignores the feature bits of the target that it does not know.

### Message Types and Expected Responses

| Request        | Response     | Description |
|----------------|--------------|-------------|
| `PeerInfo`     | `PeerInfo`   | Handshake and versioning exchange |
| `Initialize`   | `StateRoot`  | Initialize or reset target state |
| `ImportBlock`  | `StateRoot`  | Import block and return resulting state root |
| `GetState`     | `State`      | Retrieve posterior state associated to given header hash |

The only exception is the `Error` message, which the target may return for
certain requests when a protocol-defined error condition occurs.
Any error condition not specified by the JAM protocol (e.g., out-of-consensus
internal errors) **must not** be signaled with an `Error` message.

The `Error` message may convey some extra information for debugging purposes.

If such an out-of-protocol error requires terminating the session, either the
fuzzer or the target should simply close the connection without sending an
`Error` message, as outlined in the **General Rules** section.

An `Error` message is only meaningful when the session continues, since it
triggers a specific reaction from the fuzzer.

| Request        | Response | Description |
|----------------|----------|-------------|
| `ImportBlock`  | `Error`  | Import block failure |

### General Rules

The protocol adheres to a strict **request–response** model with the following rules:

- **Request initiation**. Only the fuzzer sends requests; the target never
  initiates communication.
- **Sequential exchange**. The target must reply to each request before the next
  one is sent.
- **Response requirements**. Every response must match the expected message type
  for the corresponding request (or an Error message specified by the protocol).
- **Unexpected errors**. Receiving an unexpected or malformed message results in
  immediate session termination.
- **Timeouts**. The fuzzer imposes a time limit on each response of the target.
  The default is 30 s. A run can set a different value.
- **Message size**. The maximum size of a message is 256 MiB.
- **Session termination**. The fuzzing session ends when the fuzzer closes the
  connection; no explicit termination message is exchanged.

### Block Importing

- **Import success**. On success the posterior state root should be returned. 
- **Import failure**. On failure, the target must return an `Error` message
  and then wait for the next block from the fuzzer.
- **State verification:** After each block import, state roots are compared by
  the fuzzer to detect inconsistencies.
- **Full state retrieval:** When a state root mismatch is detected the fuzzer
  attempts to fetch the whole state from the target to produce a comprehensive
  fuzz report. This applies to the root of `Initialize` and to the root of
  each `ImportBlock`.
- **No wall clock.** The target must not compare the slot of a block with its
  wall clock: the GP rule that rejects a block from the future does not apply.
  The rule that the slot of a block is greater than the slot of its parent
  still applies. The reasons are:
  - The fuzzer imports blocks at a high rate, much faster than one slot every
    6 seconds. Thus the slots of a session do not follow real time.
  - The fuzzer can send any slot value, also a slot far in the future.
  - With this check, the result of a block depends on the time of the run. A
    replay of the same trace on a different day can give a different result.

### Protocol Session

**Typical Session Flow:**

```
              Fuzzer                    Target
                 |                         |
             +---+--- HANDSHAKE -----------+---+
             |   |      PeerInfo           |   |
             |   | ----------------------> |   |
             |   |      PeerInfo           |   |
             |   | <---------------------- |   |
             +---+-------------------------+---+
                 |                         |
             +---+--- INITIALIZATION ------+---+
             |   |       Initialize        |   |
             |   | ----------------------> |   | Initialize target
             |   |        StateRoot        |   |
  Check root |   | <---------------------- |   | Return head state root
             +---+-------------------------+---+
                 |                         |
             +---+--- BLOCK PROCESSING ----+---+
             |   |      ImportBlock        |   |
             |   | ----------------------> |   | Process block #1
             |   |   StateRoot (or Error)  |   |
  Check root |   | <---------------------- |   | Return head state root
             |   |          ...            |   |            
             |   |      ImportBlock        |   |
             |   | ----------------------> |   | Process block #n
             |   |   StateRoot (or Error)  |   |
             |   | <---------------------- |   | Return head state root
             |   |          ...            |   |
             +---+-------------------------+---+
                 |                         |
             +---+--- ON ROOT MISMATCH ----+---+
             |   |      GetState           |   |
             |   | ----------------------> |   | Request full state
             |   |       State             |   |
  Gen Report |   | <---------------------- |   | Return full state
             +---+-------------------------+---+
                 |                         |
```

The fuzzer sends `GetState` after a root mismatch on `Initialize` or on
`ImportBlock`.

## Protocol Parameters

The `JAM_FUZZ_SPEC` variable (see [Entry Point](#entry-point)) selects the
protocol parameters of the target: `tiny`, `fuzz` or `full`.

The `tiny` and `full` specs do not suit a fuzz session well:

- `tiny` has only 6 validators. The validator set cannot change size, and
  disputes can ban only one offender.
- `full` has the parameter values that the GP defines. It has the real sizes,
  but its periods are too long for a fuzz run. An epoch is 600 slots, a new
  validator set takes up to 1200 slots to come into effect, and a forgotten
  preimage stays for 19,200 slots. Each step is also several times slower.

The `fuzz` spec keeps a validator set that can change size and makes the
periods short. In 3000 slots a run crosses 100 epoch changes, resizes the
validator set many times and ejects services.

`tiny` and `fuzz` are `full` with these changes:

| Parameter                            |        `tiny` |        `fuzz` |         `full` |
|--------------------------------------|--------------:|--------------:|---------------:|
| Cores (C)                            |             2 |            17 |            341 |
| Epoch length in slots (E)            |            12 |            30 |            600 |
| Ticket contest length in slots (Y)   |            10 |            25 |            500 |
| Core rotation period in slots (R)    |             4 |             5 |             10 |
| Tickets per block (K)                |             3 |             4 |             16 |
| Preimage expunge period in slots (D) |            32 |            32 |         19,200 |
| Lookup anchor age in slots (L)       |            24 |            24 |         14,400 |
| Block gas limit (G_T)                |    20,000,000 |   800,000,000 | 16,450,000,000 |
| Refine gas limit (G_R)               | 1,000,000,000 | 5,875,000,000 | 23,500,000,000 |
| Accumulate gas limit (G_A)           |    10,000,000 |    47,000,000 |     47,000,000 |
| Is-Authorized gas limit (G_I)        |    50,000,000 |   235,000,000 |    235,000,000 |

All the other parameters keep their `full` values.

The `fuzz` genesis set has 51 validators (3C). Designates can resize it to any
size in {6, 9, ..., 51}, as the GP rule on the size of the validator set
allows.

## Features

Supported features are negotiated during the initial handshake via the `PeerInfo` message.

Session features are determined by the intersection (bitwise-and) of the features
listed in the `PeerInfo` message. If a party considers a specific feature mandatory
but finds it missing, it may choose to immediately terminate the session.

**Note:** During official M1 conformance testing, support for certain features is **mandatory**.  
Mandatory features are marked with the `[M1]` tag.

### Ancestry [M1]

When `feature-ancestry` is enabled, the fuzzer includes in the `Initialize`
message the list of ancestors for the block contained in the first step
(i.e., the first block sent via `ImportBlock`).

This feature is required to support a **GP-mandated check**:  
the lookup anchor of each report in the guarantees extrinsic  
must be included within the last $L$ imported headers in the chain  
(the lookup-anchor age check of guarantees).

According to the GP specification, $L = 14400$.
Assuming 6-second slots with no skipped slots, this corresponds to **24 hours**.  

However, when fuzzing with _tiny_ specs, we prefer a much smaller **L**.  
Using the same full/tiny ratio as the one used for preimage expunge period  
($19,200 / 32 = 600$), we scale $L$ accordingly: $L = 14,400 / 600 = 24$.

In short, the maximum ancestry length **A** is the $L$ of the session spec:
**24** for `tiny` and `fuzz`, and **14,400** for `full`
(see [Protocol Parameters](#protocol-parameters)).

**When this feature is disabled, the lookup-anchor age check of guarantees
should also be skipped.**

**Note:** `polkajam-fuzz` does not announce `feature-ancestry` now, and it sends an empty
ancestry in `Initialize`. Thus no fuzzer session tests this feature. A target must still support
it for M1.

### Forking [M1]

When `feature-fork` is enabled, the fuzzer may generate simple forks.  

#### Typical Workflow

1. The fuzzer produces a new block and prepares several mutations.
2. The fuzzer sends each mutation to the target in its own `ImportBlock` message.
3. The target rejects the invalid mutations.  
   Each valid mutation that the target imports makes a fork.

Importantly, the fuzzer does **not** require full arbitrary forking support.  
The chain always continues from the **original block**, i.e.
the fuzzer never uses a mutation as the parent of a subsequent block.

#### Example Session

1. Let $i = 0$  
2. Increment $i$ and construct block $B_i$ with parent $B_{i-1}$  
3. Mutate $B_i$ into several variants: $B_{i1}$, $B_{i2}$, $B_{i3}$  
4. Import these variants in order: $B_{i1}$, $B_{i2}$, $B_{i3}$, and finally the original $B_i$  
5. Repeat from step 2  

---

## Preliminary Self-Testing

Before you submit your target for official conformance testing, do a
preliminary self-test with the [`minifuzz`](minifuzz/minifuzz.py) tool.
This is **strongly recommended**.

### Testing Requirements

The sessions are in [`examples/<gp>/`](examples), one folder for each GP
version.

- **Targets that support forks**: Must pass all fuzzer traces in the
  `examples/<gp>/forks` folder
- **Targets that do not support forks**: Must at least pass all traces in the
  `examples/<gp>/no_forks` folder.

By default, the fuzzer requires every feature that it announces (strict handshake).
A target that does not announce one of these features fails the handshake (see
[Features](#features)). The `no_forks` sessions also announce the fork feature
(`fuzz_features` 2). Thus a target must announce this feature to replay them.

### Running Self-Tests

minifuzz decodes the traces with [jam-types-py](https://github.com/jam-conformance/jam-types-py).
The installed jam-types-py release must match the Gray Paper version of the traces
(tag `v<gp>` for `examples/<gp>`).

Start your target with the protocol parameters of the traces (see
[Protocol Parameters](#protocol-parameters)). The spec of each folder is in
[examples/README.md](examples/README.md). minifuzz uses `fuzz` by default; give
`--spec tiny` to replay the traces of a `tiny` folder.

Use the minifuzz tool to validate your implementation against the precomputed traces:

```bash
# For targets supporting forks
python minifuzz/minifuzz.py --spec fuzz -d examples/<gp>/forks --target-sock /tmp/jam_target.sock

# For targets not supporting forks  
python minifuzz/minifuzz.py --spec fuzz -d examples/<gp>/no_forks --target-sock /tmp/jam_target.sock
```

---

## Standard Target Packaging

### Docker Image

Targets MUST be distributed as Docker images compatible with the `linux/amd64`
platform. Ideally, images should be kept lightweight and minimal; avoid
inflating already large base images.

### Entry Point

The container's entry point requires the following environment variables
to be explicitly set before startup:

| Variable             | Description |
|----------------------|-------------|
| `JAM_FUZZ`           | Enable fuzz mode for the target image. |
| `JAM_FUZZ_SPEC`      | Protocol parameters set: `tiny`, `fuzz` or `full`. See [Protocol Parameters](#protocol-parameters). |
| `JAM_FUZZ_DATA_PATH` | Directory for target data persistence. |
| `JAM_FUZZ_SOCK_PATH` | Path to Unix domain socket for fuzzer communication. The target can assume that no file is present here. |
| `JAM_FUZZ_LOG_LEVEL` | Log verbosity: `error`, `warn`, `info`, `debug`, `trace`. Optional. |

When `JAM_FUZZ` is defined, the variables `JAM_FUZZ_SPEC`, `JAM_FUZZ_DATA_PATH` and `JAM_FUZZ_SOCK_PATH` 
MUST all be provided; targets MUST refuse to start if any are missing.
When `JAM_FUZZ` is not defined, the target operates in normal mode and these variables are ignored.

Environment variables are used in place of command line arguments to align
with the prevailing convention for service-style container images.
They integrate directly with `docker run -e` without requiring the entry point
to be overridden.

#### Examples

```bash
# Running in fuzz mode
docker run -e JAM_FUZZ=1 \
           -e JAM_FUZZ_SPEC=fuzz \
           -e JAM_FUZZ_DATA_PATH=/tmp/jam/data/ \
           -e JAM_FUZZ_SOCK_PATH=/tmp/jam/fuzz.sock \
           -e JAM_FUZZ_LOG_LEVEL=info \
           my-jam-target:latest
```

**Note on `JAM_FUZZ_DATA_PATH`**: This directory is mapped to a host folder.
Implementors are free to use it for caching (e.g. to improve start-up time
for performance-related testing). However, during official assessment this
folder will be cleaned up to ensure a fresh start.

The socket path can be in `JAM_FUZZ_DATA_PATH`. The scripts of this repository
use `JAM_FUZZ_DATA_PATH=/tmp/jam_fuzz` and `JAM_FUZZ_SOCK_PATH=/tmp/jam_fuzz/fuzz.sock`.
Thus the target must not clean this folder after it binds the socket.

### Session Lifetime

When the fuzzer disconnects, the target must remain active and listening on
its Unix domain socket, ready to accept a new fuzzer connection. Multiple
fuzzing sessions must be supported in sequence without restarting the
container.

Each session begins with a fresh handshake and exactly one `Initialize` message.
The target must not accept multiple `Initialize` messages within a single session;
if a second `Initialize` is received, the target should close the connection.

Upon receiving `Initialize`, the target should reset any per-session state.
