# D078 · Can we detect an incomplete storage trace?

The first question after [D077](protection-077.md) is whether the
measurements would be comparable. A list of five device times cannot
account for a whole offered load. `verify-intervals` checks raw joint
timing and competing device occupation **before** any discussion of
physical admission. It never issues a storage command, opens a database
or grants permission to run a trial.

[Frozen test and stop rule](intervals-078-protocol.md) ·
[Window inventory](intervals-078-rows.json) ·
[Verifier](../../crates/goals/src/tournament/protection/intervals.rs)

## What changed the decision

**Verification result, not a device result.** Three synthetic variations
of one schedule each accounted for 235,548 offers. The first had 60 fitting
windows. In the second the device spans were identical, but the first
`Open:0` reply arrived at 120,833 ns instead of 3,007 ns. The model still
charged 48,098 ns. The observed deadline was 120,832 ns: **one window
failed by 1 ns**. A third sweep declared one refusal and one incomplete
offer. It accounted for 235,546 acknowledgements out of 235,548 and
returned `incomplete`, not a faster result on a smaller denominator.

The direct outcome clock crossed the D077 boundary independently of
that example. On `steady:0:1000`, scalar, late loss, the remaining
device allowance was 254,125,087 ns over 29,314 starts. Uniform service
of 8,669 ns per operation left 2,021 ns; 8,670 ns missed by 27,293 ns.
An additional shared busy interval that raised the busiest device from
800,000,000 to 800,000,001 ns also changed a fit to a failure. These
are deliberately generated boundary cases, **not** measured latencies.

The [independent generator](../../crates/goals/tests/intervals/support.rs)
recreates these inputs in private temporary files. The [cross-check](../../crates/goals/tests/portfolio/protection.rs)
rebuilds the underlying direct prices rather than trusting a copied list.
Repeat from the Labs root (Nushell and Bash):

```sh
cargo test --locked --offline --release -p qoredb-goals --lib protection::intervals
cargo test --locked --offline --release -p qoredb-goals --test intervals -- --nocapture
cargo test --locked --offline --release -p qoredb-goals --test portfolio protection
```

For `--json`, the **report** digest includes the CLI newline. The
inventory pin for the three fixtures is
`96c2e40848de6936f8b5a1c248d319f6359df3cea187a2517426335d29f9371a`.
Do not use these generated identities for a recorded capture.

| Synthetic case | Trace SHA-256 | Report SHA-256 |
|---|---|---|
| Timing fit only | `0967594bdd125bc314bf28ac5cf7cbcf560d7c0a373ae708b742bcbe7c5a284e` | `890374ec53ffa23fa992dfaba1e85e09e659013e3ea83b9e3aa0f1408e252250` |
| Late reply | `4cf7640522247f3be358e67ab074f5edacc94dfb9e3f68ecb015799b82abd9b2` | `a9a889d9c485c079eab1bacd5cdd74005570066a7bdfc5d163193f529c9219c1` |
| Censored work | `b1d70bce9a1f455df2b4ec82b668b57d5bf3215ab202adfc8705afa8f0830950` | `f30bf25832dff954378ddbb066b3d1c85c3b3739afd14defb9df9002e5511a74` |

## Replay

From the Labs root, in Nushell or Bash. Use the two independent pins
retained at setup review and trace collection, not digests discovered
in the directory being assessed.

```sh
cargo run --locked --offline --release -p qoredb-goals --bin qoredb-goals -- verify-intervals --inventory INVENTORY.json --inventory-sha256 INVENTORY_PIN --trace TRACE.ndjson --trace-sha256 TRACE_PIN --json
```

Both files must be regular, singly linked and stable. The inventory is
at most 64 KiB; the trace is at most 320 MiB. Use one JSON object per
trace line, beginning with `{` and ending with LF, at most 4,096 bytes
including the LF. There are no headers or blank lines. All listed fields
are required, including explicit nulls where allowed. Do not send a
summary, a percentile or a decision. Only the verifier computes those.
It hashes raw bytes while reading one window at a time.

| Exit | Interpretation |
|---|---|
| 0 | `timing_fit_only`: this one trace fits the arithmetic. Check `source`. |
| 3 | `timing_refuted` for a refusal or failed bound; `incomplete` if any position has an unresolved outcome. All windows and other reasons remain visible. |
| 1 | Invalid input, pin, schedule, command sequence or accounting. No successful report. |
| 2 | Command-line syntax error. |

Preserve invalid, failed and incomplete inputs separately. A trace with
a recorded refusal is different from a trace with a missing line.
The Rust entrypoint is `qoredb_goals::tournament::protection::intervals::verify`
with inventory bytes and pin, a buffered reader and trace pin. The CLI
adds file checks and the exit mapping.

## Independent inventory

The inventory is an externally reviewed description, not recorder output.
Use the following fields. Every hash is a nonzero 64-character lowercase
SHA-256 string. Retain the underlying evidence separately for inspection.

* `schema` = `qoredb-goals/interval-inventory/v1`; `source` =
  `synthetic` or `recorded`. Never relabel test data. `controls_sha256`
  = `ee482c7d4e071e5c18d238de55f64e4dd25665b15eaf6ed91a298dcf5790cd08`.
  The same old budgets apply to every setup.
* `capture`, `runner`, `binary`, `clock`, `command`, `routing`,
  `placement`, `fencing`, `retention`, `shared_load`, `budget` and
  `authorization`: hashes of the unique run description, audited
  recorder, subject executable, clock calibration, exact durable-command
  semantics and corresponding configuration or review records.
* `link_gbps` = 100. `queue_depth` = 1–4,096 outstanding measured
  commands per device. `devices` lists slots 0, 1 and 2, each with
  `id`, `hardware`, `firmware`, `power` and `controller` hashes. The
  same hardware model is allowed; duplicate device, controller or
  power-domain identities are not.
* `shared_intervals`: 60 triples of independently inventoried additional
  busy-interval counts, by window then device. Each count is 0–16,384;
  at most 250,000 extra intervals in total. Explicit zero means no
  competing service in that capture, not a waiver of background costs
  in the full system. Do not omit busy time already paid by another
  workload; simultaneous use is counted once per device.

## Trace in wire order

Process rows 0–55 of the window inventory in file order. Rows 56–59
have `label` = `occupancy`, 12,563 decisions each, `(pending, late)` =
`(false,false)`, `(false,true)`, `(true,false)`, `(true,true)`.
Each row has its own relative clock. Include exactly `count` offer
records, then the specified extra busy records, in device order. No
slot reuse, replacement trials, omitted attempts or suffixes.

Each **offer** has:

* `inventory_sha256` (the external inventory pin), `source`, `row`,
  `label`, `pending`, `late`, and zero-based `seq` within the window.
* `offered_ns` is the prescribed scheduled time, not dispatch time.
  `until_ns` is the timestamp of response, refusal or last observation.
  `cpu_ns` is aggregate CPU consumed for this offer, at most four times
  the observed duration and positive for a completed decision. Record
  integer nanoseconds; the last admissible timestamp is 10,000,000,000.
  Loaded work crossing the one-second boundary fails even if it finishes.
* `status` = `ack`, `refused` or `incomplete`. `missing` =
  `1 + ((row + seq) mod 2)`; `replies` is a bitmask by voter slot. An ACK
  requires both other replies. `late` distinguishes a submitted write
  whose reply is missing from early non-delivery.
* Every completed span is `[bytes, issue_ns, busy_start_ns, durable_end_ns]`.
  `predecessor` is a 30,720 B span on slot 0. `choice_ns` is the
  timestamp after installation and before voting. `votes` has three
  slots. Use 24,576 B for `steady:*`, `Guarded:1` and `Guarded:2`,
  28,672 B otherwise. On an ACK only the early missing slot is null.
  A late missing vote must have been issued by proof submission, but
  can remain busy beyond the reply.
* `terminal` is a 2,048 B span on slot 0 after the two responding votes
  on every third and the last offer (once if both), null otherwise.
  For unsuccessful offers keep all observed spans, null for absent
  stages or choice. Do not convert a pending command into a fabricated
  completion. An incomplete window cannot earn a device price.

Each **extra busy record** has `inventory_sha256`, `source`, `row`,
`device`, zero-based `seq` within that device's extras, `begin_ns`
and `end_ns`. These are measured intervals, not additional ACKs.

The [accounting rules](intervals-078-protocol.md#accounting) distinguish
busy time from queueing and model charges from measured wall time.
`windows` retains per-device busy totals, peak outstanding commands,
reasons and denominators. The p99 uses nearest rank over every observed
duration, including censored lower bounds, never just successful replies.

Hashes detect changed bytes, not forged statements. This verifier cannot
establish whether a recorder actually observed the declared device,
clock, power domains or missing responder. It neither witnesses real loss
nor proves availability, authorization, erasure, cost or independence.
One sweep cannot establish a tail distribution for production.
