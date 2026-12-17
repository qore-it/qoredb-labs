# Can payload transfer precede the transaction order?

**Yes for these local histories; no throughput win.** Two private
groups can be deposited concurrently, an intervening writer can change
a witnessed value, and the same inputs can then be ordered without
resending their payload. The [measurements](../verification.md#late-ordering-and-recovery-reserves--2026-12-17)
include the private writes, extra reads, ordering and installation.

## Reproduce

Use the project environment and a new directory on a sync-honoring
local filesystem. The benchmark generates its own data and retains
private transcripts, the seed and the individual voter stores. The
measured run used about 683 MiB including logs and checks. Do not
point it at any existing authority or real data.

These commands work in Nushell and Bash:

```sh
cargo build --locked --release -p qoredb-reference --bin qoredb-reference -p qoredb-goals --bin qoredb-goals
target/release/qoredb-reference late-order --generated ./late-order
```

Keep the printed `sha256` separately. Substitute it for `REPORT_SHA256`
below. Retain the exact reference binary; rebuilding may change its
digest. The verifier reads the report and `wire-NNN.json` files, not
the active voter stores. It does not launch the supplied binary.

```sh
target/release/qoredb-goals verify-order --bin target/release/qoredb-reference --work ./late-order --sha256 REPORT_SHA256 --json
cargo test --locked -p qoredb-reference --test late_order
```

The second command separately kills child processes and removes voter
directories **inside private generated test directories**. It is not
part of the timed service.

## Comparison

Restore one sealed genesis per sample. Two voters operate in term 2;
the third is unavailable. Begin eight requests at cut zero. A fresh
transaction has four writes with either 32 or 472 bytes per value.
Ten repetitions rotate the five arms and reverse their order halfway
through. All use a checked, deferred serving suffix. Drain it before
reopening the two voters in term 3.

| Arm | Payload and verdict | Durable certificate timing |
|---|---|---|
| Direct | Send complete inputs to the planner and commands to the voters | Before reply |
| Carry | Same as Direct | Next acceptance or explicit flush |
| Log | Prepare ordered commands and owner objects at the final parent, then select the draft | Before reply |
| Late | Two concurrent four-input deposits; order the references at the current parent | Before reply |
| LateCarry | Same as Late | Next acceptance or explicit flush |

In the third workload, a competing transaction writes key 41 at time
2 after deposit but before ordering. It is installed on both voters.
The Log control prepares once at the new parent, not twice. Expect
the earlier empty `[40,42)` observation to conflict, a unique insert
to find an existing version, an unaffected read to remain read-only
and the effective-time-1 observation to remain valid. Five of eight
requests commit updates. Check every stream prefix before and after
restart, and retry all original transactions in groups of four.

The independent verifier uses a scalar key map, not the engine's
validator. It regenerates inputs from the fixed workload and domain,
recomputes the input digests and predecessor chain, checks the complete
logical feed at each position, and matches all outcomes and retries.
It checks packet membership and order, both accepted and applied
responses, input reads, ledger requests, positions, deferred proof
and installation. A failed check withholds the comparison. A digest
detects changes relative to the supplied pin; it does not attest
timestamps, storage allocation, a physical deployment or the reporter.

## Read the measurements

* `order_ns` starts **after** any competing writer, but before
  parent-dependent Log preparation. `selection_ns` excludes that
  preparation. `ack_ns` starts with completed inputs and includes
  deposits and any intervening writer. This is not client think time.
  `drained_ns` also includes observing debt and flushing both voters.
  `reopen_ns` is the subsequent clean open and election, not crash
  recovery. The p95 over ten samples is their maximum.
* `cohort_bps_through_drain` divides useful committed cohort bytes by
  the sum of measured service intervals through installation. It
  includes the rival's time but not its bytes. This is a short,
  closed-loop comparison, not sustained ingestion capacity.
* Wire fields count serialized peer requests and responses plus four
  framing bytes per message, including unsuccessful contact with the
  withheld voter. They are **not** measured network traffic. Input
  reads count canonical values, including deposit verification. Ledger
  request bytes are uncompressed serialized mutations. Ledger and
  projection growth are reported frame counts in bytes, not device I/O.
* `serial_budget_ns` allows 8 ns per useful byte at the illustrative
  100 MB/s with 20% reserve. `residual_ns` even removes the full
  intervals from the first call to the last response in the final vote
  and application rounds. It retains planning, other communications,
  thread coordination and instrumentation. This is a sensitivity of
  **this** serialized schedule, not a lower bound on pipelined protocols
  or an ACK deadline.

See [D043](../architecture.md#d043--stage-interactive-inputs-without-reserving-positions)
for the safety boundary. Compare with [Span](span-028.md) and
[Closure](closure-014.md), not with weaker snapshot or asynchronous
durability modes.
