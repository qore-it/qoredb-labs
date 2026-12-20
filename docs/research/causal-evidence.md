# D072 · Measurement boundaries

These [protocol](causal-protocol.md) implementation choices precede
measurement. The proposed all-in-one durable store and the experimental
live path are different subjects.

## Inputs and control

Recompute [D071](native-replay.md) and D070 v2 from retained evidence
before admission. Do not take a wall-clock speedup from the D071
closed file conversion. On the binding later Guarded load of 12,563
decisions/s, H is 16,384 B per voter. The optimistic joint case saves
exactly 65,536 byte visits (4H) from the D068 6H construction charge.
It still runs the entry and whole-body digest computations. Assume
one shared traversal, **not** one hash, and test the cost of doing it.

The alternative also replaces D069's 40,960 B ledger payload pass
on this row with the already charged D071 record. Today's live
experiment gets **no** such saving: it writes the original ledger
and full projection. Rebuilding the transition rather than sharing
the traversal would require 821,561,906 ns against 800,000,000 at
the most favorable 100 Gbit/s, 500 ns flight/round, 32 B/ns price
with a 16 µs vote, 1 µs handoff and 1 µs seal every three decisions.
Sharing predicts 795,832,882 ns, leaving only 332 ns per decision
rounded. This is a time estimate before the CPU and calendar checks.

## Trial design

If admitted, rotate View, Index, LateScan, EarlyScan, LateFixed,
EarlyFixed, LateAdaptive and EarlyAdaptive by three positions per
repetition. Rotate the three workloads by one. Each arm occupies
each position exactly once for each workload. Fixed means 16 bits,
adaptive has the unchanged 1,536-byte cap. Keep full branch serving
and the checked passive observer on all arms. No warm-up deletion.

Record three eight-position windows per history. Retain the D070
barriers and D069 logical and physical trace checks. Separately
measure stage, bind and activation *inside* their Offer, Publish and
LearnRun intervals. Compare the maximum of the **per-voter sums**,
not a sum of unrelated maxima. For each matched early/late pair
compare first and later windows separately, and keep Offer through
read and complete through drain. Do not subtract tracing, inspection
or storage service to claim a measured pass.

For the native arms, retain each member's actual selected D071
envelopes. Recompute them from a scalar history and compare with the
stored artifacts, including rejected input coverage and the terminal
seal. These are *diagnostic exports*, not additional quorum votes.
Reopen the real stores and check durable charges independently. A
missing or corrupted candidate must not turn a hit into a miss.
Member rotation faults and nonuniform term tests are separate from
the fixed-pair timing run. No count of unavailable states is a
production frequency or an availability target.
