# P071 · Concurrent monitors produce indistinguishable history

[Tracker](../README.md) / [Open](README.md) · Diagnostics · Lab tools · Seen at `eadc5e7`

| Host evidence | Raspberry Pi 5 |
| --- | --- |
| Confirmed | Host only |

Each [monitor](../../../crates/tools-lab/src/monitor.rs) computes clock residency deltas from its own previous
sample. The shared [journal](../../../crates/tools-lab/src/logs.rs) records the host and time but has no
recording identifier. Two monitors can cover the same interval. A history consumer cannot reliably separate
their deltas by host, especially after a delay or when a query starts midway through a recording.

## Observation on December 27, 2026

Two concurrent five-second recordings of one Pi produced 25 events spanning 63.972 seconds. Summing the
residency deltas after the first event gave 120.0 seconds. This was a calculation over exported history.
Each live dashboard uses its own stream. The [history command](../../../crates/tools-lab/src/history.rs)
prints individual events. Neither was observed adding the two streams together.

The recording used the local monitor build during development. Source inspection at `eadc5e7` confirmed
that the published format still lacks a recording identifier.

## Next check

Feed overlapping recordings of one host through the journal, including a delayed event, and query from the
middle of the overlap. Verify that a consumer can recover each stream and its original totals independently.
Keep existing journal entries readable and avoid assigning them a guessed recording identity. Until then,
run one monitor per host and use `pctl logs --source metrics -f` for additional viewers.
