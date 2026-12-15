# Precomputed Session Messages

We provide the following predefined session message sets:

- **`forks`** - includes mutants, invalid blocks, and forks
- **`no_forks`** - contains no mutants, invalid blocks, or forks
- **`faulty`** - terminates with a target root mismatch (see warning below). Only in `0.7.0`.

These session messages can be used with the `minifuzz` application to exercise your target
before submission. **WARNING:** pay special attention when using the `faulty` session.

From GP 0.8.1 the fuzzer uses the `fuzz` spec by default, so the `0.8.1` sets use the `fuzz`
spec. The sets of earlier versions use the `tiny` spec. Run the target and `minifuzz` with the
spec of the set (see [Protocol Parameters](../README.md#protocol-parameters)).

| Folder | Sets |
|--------|------|
| `0.8.1` | `forks`, `no_forks` |
| `0.8.0` | `forks`, `no_forks` |
| `0.7.2` | `forks`, `no_forks` |
| `0.7.0` | `forks`, `no_forks`, `faulty` |

The spec and the jam-types-py tag of each folder are the `spec` and `jam_types_py` of its GP
version in [`registry/gp-versions.json`](../../registry/gp-versions.json).

Self-test command for the `0.8.1` sets, from `protocol/`:

```bash
python minifuzz/minifuzz.py --spec fuzz -d examples/0.8.1/forks --target-sock /tmp/jam_target.sock
python minifuzz/minifuzz.py --spec fuzz -d examples/0.8.1/no_forks --target-sock /tmp/jam_target.sock
```

The `no_forks` sets of all versions still announce the fork feature (`fuzz_features` 2). A target
that does not announce this feature fails their handshake. New `no_forks` sets will announce no
features.

## WARNING: Faulty Session

The `faulty` session set exists only in `0.7.0` (`tiny` spec, jam-types-py
`v0.7.0`). It intentionally simulates a buggy target by ending with an
incorrect state root.

Specifically:

**At step 29, the state root returned by the target is deliberately wrong.**

This is meant to trigger the fuzzer to send a `GetState` request, so that this
message type is covered by the examples.

According to the fuzzer protocol, a `GetState` message is sent only when
the target reports an unexpected state root, which usually indicates a state
inconsistency.

In this scenario, the target responds with its current state, which is
**expected not to match** a correctly computed state.

