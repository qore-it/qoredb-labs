# Demand before and after sealing: `bench-demand`

Which version should be independently readable? Compare five real
server runs on the same generated history. The first three are the
[compact-only, independent and greedy temporal controls](packing-benchmark.md).
`planned` maximizes stored frame savings. `adaptive` trades some of
that saving for fewer extra reads on recently requested versions.
Only requests made **before** sealing can influence the decision.
This control charges a separate proof visit per frame. Use
[bench-proof](proof-benchmark.md) for a matched comparison with
within-lookup sharing and a larger growth window.

Nushell and Bash, from a release build:

```sh
target/release/qoredb-goals bench-demand --bin target/release/qoredb --work ./demand-middle --profile middle --rounds 16 --payload-bytes 4096 --ranges 8
target/release/qoredb-goals bench-demand --bin target/release/qoredb --work ./demand-trace --trace examples/demand-trace.json --budget examples/pack-budget.json --order reverse --json
```

Use trusted binaries and fresh directories. Optional `--tier-work`
selects a separate new placement parent. The runner renames generated
directories and **deletes generated shards** during failure tests.
Never supply an existing store or tier. `--ranges` bounds the catalog
entries in a repair call (1–256, default 16). `--order` is `forward`
or `reverse`. The execution order is recorded; results are returned in
canonical mode order regardless of execution order on success.

## Workload

Choose 2–32 `--rounds` (default 12) and 1,024–8,192 `--payload-bytes`
(default 4,096). Each six-position range holds three puts each of
keys A and B, interleaved A1, B1, A2, B2, A3, B3. Start fresh bodies
at each range. Within a key, replace the last 16 bytes for the second
put and the last `floor(payload_bytes / 32)` for the third. Edits are
generated independently of the read counts.

| `--profile` | Before the range seals | Held out until it is external |
|---|---|---|
| `middle` (default) | 12 reads each of A2 and B2 | Same |
| `skew` | 24 reads of A2 | Same |
| `alternate` | Alternate middle and latest by round | Same within each round |
| `drift` | 12 each of A2 and B2 | 12 each of A3 and B3 |
| `uniform` | Four of each version | Same |
| `blind` | No pending-range reads | Middle |
| `weak-first` | Middle; edits of one third, then 16 bytes | Middle |
| `churn` | Middle; replace the entire body each time | Middle |

Alternatively use `--trace FILE` **instead of** the three workload
flags. The strict [example](../examples/demand-trace.json) contains
only sizes and counts, not payloads, keys, credentials or commands.
Each round's `edits` gives two suffix lengths, both in 0–payload size.
`before` and `after` each give six counts in the order above, 0–32 per
position, at most 96 per phase, at least one after. The file must be
regular and at most 32 KiB. The report retains the trace and its
original byte digest. Use only authorized counts, separately by
domain. A supplied trace **still generates data**.

## Timing and correctness

1. Restore the same byte-checked six-write seed for each arm. Keep a
   six-row protected tail. In each round publish two more puts. Start
   three connections together: one submits three more commits, another
   reads those two recent cuts and the pending range's `before` mix,
   and the third reads the **previously sealed** range's `after` mix.
   Join them before the last commit releases the pending range.
2. Read the two recent cuts again and wait for the range's external
   route and proofs. The four tail queries hit first versions in the
   next range, not candidate children. The last held-out mix runs
   after the last transfer. Even under maximum demand the rolling
   window retains every relevant pre-seal hit. The last six positions
   remain hot and participate in replay.
3. The benchmark records actual client RPC interval intersections with
   concurrent commits, not just thread count. `all_arms_observed_overlap`
   requires both held-out and tail point overlap in every arm. An
   intersection does not prove concurrent device I/O. Point latency
   excludes getting the pin. Load time includes per-round transfer
   waits; `demand.drain_us` includes the final two tail reads per round.
   CPU ticks are the change in Linux process user plus system ticks
   over the load interval. `high_water_kib` is the process peak resident
   size sampled then. Unavailable observations are null. Neither
   includes later repair processes.
4. Reassemble and verify all coded files. Recompute both possible
   dictionary records per key using the independent winners. Exhaust
   all 16 masks of four possible links, excluding absent or conflicting
   links. Check chosen positions, digests, savings, counters and the
   [7/8 guarantee](architecture.md#d029--plan-disjoint-references-for-each-sealed-range).
   Bits 0–3 correspond to A2, B2, A3 and B3. Separately score the same
   choices using only `after` counts. `regret_units` is the difference
   from that hindsight optimum, not latency or dollars. Compact-only
   and independent choose no references; their storage differences
   are separate from this link score.
5. Check the exact physical and logical frame charges for the held-out
   points. Also run every external point healthy, with each two-group
   loss and after 12 ordered group repairs with a second group withheld.
   Check exact retries, complete feeds and audits at each read rebind.
   These full sweeps are not mixed into the held-out measurements.

## Prices and limits

The [packing budget](packing-benchmark.md#try-a-different-budget) is
unchanged. Only the point mix changes: normalize actual held-out
shard spans and one proof-record touch per required frame by the
**requested payload**, including repeats. Audit, growth, sequential
reads and replacement still use external retained payload. Do not
scale the hot tail or a short observation into a throughput claim.

For each control, `comparison.comparisons[].shared_channel_only`
compares fixed traffic plus the two measured point slopes at the same
offered rate. When the slopes and fixed costs favor different arms,
`crossover_payload_bps` rounds the intersection up to the next whole
byte/s (null above `u64`). It is not a prediction of plant capacity:
link skew, foreground CPU and latency can still rule an arm out.
`report.json` withholds the comparison on failure. Passing means the
checks passed, not that any policy met a production objective.
See [the observed trade-off](verification.md#demand-aware-packing--2026-12-16).
