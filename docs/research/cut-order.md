# Can voters publish a verified cut without decoding commands again?

**Yes, while they still hold the private draft and its frame witnesses.**
The [matched comparison](../verification.md#verified-cut-publication--2026-12-17)
separates that saving from storing the payload earlier. Both layouts
can use the witness. Neither can publish a digest without checking
the surviving content. See
[D046](../architecture.md#d046--publish-a-checked-cut-over-bound-frames).

## Reproduce

Use a new directory on sync-honoring local storage. The recorded trial
occupied about 1.1 GiB including private stores and traces. These are
generated histories, not an upgrade procedure for a live authority.
Commands are identical in Nushell and Bash:

```sh
cargo build --locked --release -p qoredb-reference --bin qoredb-reference -p qoredb-goals --bin qoredb-goals
target/release/qoredb-reference cut-order --generated ./cut-order
```

Keep the printed `sha256` separately, along with the exact reference
binary. Replace `REPORT_SHA256` below. The checker reads the executable
for identity, `report.json` and `wire-NNN.json`, not the live stores.
It does not launch the binary or repeat the measurements.

```sh
target/release/qoredb-goals verify-cut --bin target/release/qoredb-reference --work ./cut-order --sha256 REPORT_SHA256 --json
cargo test --locked -p qoredb --features quorum --lib -- commit::witness quorum::replica::cut quorum::tests::cut
cargo test --locked -p qoredb-reference --test late_order vote_order::cut
```

The last command aborts child processes and removes a member directory
in each disposable test store. It is separate from the timed service.

## What is held fixed?

Restore one sealed genesis, with two active members in term 2 and
the third unavailable. All eight transactions have been invoked and
completed at cut zero. Use the [four D045 workloads](incremental-order.md#four-workloads)
plus a 32-byte blind-write control. Run ten repetitions, rotating the
five arms and reversing halfway. Every pair has five runs in each
execution order for each workload.

| Arm | Preliminary call | Durable acceptance | Application after majority acceptance |
|---|---|---|---|
| Delta | D045 observation precheck | Full commands, original chain | Resolve the original commands |
| Inline | Offer completed inputs | Full commands, digest chain | Resolve the full commands |
| InlineSeal | Same | Identical to Inline | Verify one stored frame per voter |
| Reference | Offer and durably store inputs | Addresses and verdicts, digest chain | Resolve references and input bodies |
| ReferenceSeal | Same | Identical to Reference | Verify both stored frames per voter |

All arms update observations from intervening committed effects and
build a private serving suffix during acceptance. A competing writer,
where present, wins key 41 and installs on both voters before final
dispatch. No extra unresolved positions are allowed. Each voter must
activate the correct suffix before it can return applied receipts.
Inspect the installation debt, flush both voters, then reopen in term 3.
Retry all eight transactions in groups of four. Check the feed at
every prefix on both sides of restart, including a subscriber resuming
from a saved cursor.

The four linked arms send one preliminary message per member, including
the unanswered third. Only responders receive the final publication
request. Its two calls plus two learning calls carry no input payload.
Delta sends the full inputs again, including to the unavailable member.
Count all request and response bytes plus four bytes per frame. These
are serialized message sizes, not measured network transfers.

## Read the evidence

* `precheck_ns` includes any durable input deposit and its verification.
  `order_ns` starts after any rival and before final dispatch. `ack_ns`
  starts before the preliminary call. `drained_ns` also pays for debt
  inspection and installation. `reopen_ns` is a clean reopen, not a
  crash recovery time. The byte rate charges the rival's time but
  excludes its payload.
* `vote_path.frames` reports stored growth for preparation, the
  competing writer, acceptance and final proof flush, summed across
  both voters. This is separate from the independently reconstructed
  **uncompressed** ledger request charge. The verifier checks that
  matching layouts pay identical storage costs with or without witnesses.
* `bound_bytes` counts bytes bound when capturing witnesses.
  `witness_check_bytes` counts the encoded frame bytes rehashed during
  verification, not disk traffic. A reference deposit is checked at
  preparation and again before voting. ReferenceSeal additionally
  checks it with the vote at activation. `activation_resolutions` counts
  whole reconstructed commands; zero does not mean zero reads.
* `application_wins` compares the round from first learning call to
  last reply within each matched pair. The [D044 sensitivity](vote-order.md#what-time-is-removable)
  gives away exclusive ledger call time, including any capture inside
  that interval, without subtracting concurrent draft work. The more
  optimistic `outside_both_rounds` removes both entire final rounds.
  It still charges dispatch, leader confirmation and exit. Neither
  experiment changes the actual protocol or omits a sync.

The [independent checker](../../crates/goals/src/order_check/wire/cut.rs)
reconstructs each binding, ordered chain, decision, feed, peer exchange
and expected frame checks. The original Delta chain differs by design;
compare its logical answers, not its root bytes, to the linked arms.
All four linked arms must agree on their chain and projection growth.
Pins detect evidence changes, not dishonest clocks or fabricated
measurements. No independent sites or sustained service are demonstrated.
