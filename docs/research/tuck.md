# Tuck: fewer writes, until the keys spread out

**Keep the retirement rule. Stop tuning the packer.** On the first
771 generated decisions, placing ancestors beside a changed descendant
cut modeled traffic by 40% against whole pages. On the next 771,
just one write and one verification per changed leaf exceeded the
**entire** planning budget by 14,486,568 bytes. No choice of host in
this family can fix that. This is a counterexample for a particular
workload and tariff, not a throughput measurement or a capacity limit
on QoreDB.

[Frozen plan](tuck-protocol.md) · [Layout and proof](tuck-layout.md)
· [Workload](../../crates/reference/src/next/tree/tuck/workload.rs)
· [Accounting](../../crates/reference/src/next/tree/tuck/screen.rs)
· [Replay and pins](tuck-replay.md)

## Same domain, two intervals

On Labs `95d7bd3e` plus this test, run Keel twice on private temporary
files, first with paired whole pages, then with Darn prediction. Each
starts empty. For each publication collect the actual selected bank
references and staged frames. Reconcile the calls, frame sizes, full
readback and switches to the engine counters. Both runs had identical
logical access traces. The Tuck arm **re-encodes the whole-page run
in memory**, including direct addresses and child digests. It is
neither an on-disk option nor an independent transaction executor.

| Per interval unless marked | First growth | Dispersed updates |
|---|---:|---:|
| Decisions in 257 triples | 771 | 771 |
| New events | 1,028 | 4,626 |
| Index publications | 260 | 257 |
| Selected page calls | 8,823 | 46,672 |
| New page versions | 3,837 | 12,591 |
| Of which leaves | 1,825 | 5,949 |
| Live pairs at end | 336 | 950 |
| Extents at end | 3 | 8 |

The first interval repeats [Darn's growth](darn-cost.md), including
the fork, consumer and ACK. Keep its pending delivery separate from
the last commit's read cache. In the second, group `g` changes keys
`1 + (g + 41j) mod 771`, `0 ≤ j < 18`, using the current base.
Six 93 B puts per transaction give 558 useful B per decision. This is
a **changed mix as well as a deeper history**. The comparison is
between layouts within each interval, not a causal estimate of age.
The real stores reopened with early and latest decisions, exact retry
and changed-intent checks, old main and fork views and the unacknowledged
delivery intact. The model checked every replacement and independently
walked all live members at both boundaries.

## The stop rule does not depend on the packing heuristic

As in [Darn's sensitivity](darn-cost.md#why-not-tune-the-stripe-size-or-cache-the-input),
give this exercise all 8,000,000,000 B/s at 180,100 fresh decisions/s.
That buys `floor(8,000,000,000 × 771 / 180,100) = 34,247,640 B`.
It does not provide this allowance twice for different obligations.
At 4,096 B per transfer, at most **4,180** write/check pairs fit.

1. Two distinct leaves cannot be one another's ancestor. Each changed
   leaf under the rule must start its own bank. Grant a single block
   even to a larger leaf, and give away every internal page, read of
   old state, address, control and payload operation. **Every** dispersed
   triple still changed at least 20 leaves. Across all triples,
   `5,949 × 2 × 4,096 = 48,734,208 B`. At least 1,769 separate pairs
   must disappear even before those free duties return. Keeping the
   original leaf lengths, 6,206 blocks instead of 5,949 cost
   50,839,552 B. These are alternative floors, not additive charges.
2. Now remove ancestry and all placement restrictions. Allow arbitrarily
   split **complete Weft frames**, no extra addresses and free cleaning.
   Round only the sum of frame lengths in each publication up to a
   block. Omit Tuck's additional addresses, child counts and control
   allowance. Read it back once. Even this requires 3,701 output blocks
   and as many checks, **30,318,592 B** on the dispersed interval.
   For a separate optimistic input price, group distinct requested
   frames by the revision that wrote them, sum lengths, then round
   once per birth group per publication. Those groups cannot share
   immutable output across switches in this comparison. That adds
   6,431 blocks: **56,659,968 B for index work alone**. The two
   relaxations need not be jointly attainable.

This second input bound assumes no selected cache across publications,
no reorganization of retained pages and no use of a previously
published block for new data. The output relaxation does not need
that cache assumption. The pooled and actual packed rows have
different numerators: the former uses the original Weft frames, not
the larger, addressed Tuck frames. For example, the debug replay
of the dispersed phase charged 14,619,625 B of Weft frames plus
539,671 B of publication rounding for those 3,701 blocks. Tuck's
images before rounding had `14,619,625 + 11 × 12,591 + 10 × 68,620
= 15,444,326 B`: one address and count per frame plus one address
per child. Applying the smaller block count to these larger images
would be impossible.

**Can a cache rescue literal packing?** Give away all selected
input, even the payload and control reads. Keep just the 3,701
outputs and checks, plus the existing writes of both copies and
the controls, also checked. In the debug panel this was
`30,318,592 + 2 × (3,118,628 + 398,762) = 37,353,372 B`. That
still misses by 3,105,732 B, before paying for any survivor or
locator. This argument is specific to keeping those other writes
and their checks, not a claim that all encodings require them.
Neither bound rules out a different representation, grouping,
transfer contract or justified demand. They do rule out relying on
an oracle to choose a better descendant on the same inputs.

## Where the modeled work goes

All arms reuse selected blocks within a publication. Keep the
control's measured output calls (including sparse spans), the force
boundary and a separate full verification. A packed bank writes
one contiguous range. Checking its members can use one read of each
covered block after force; checks of the individual digests remain.
Keep the actual control file and both payload copies at file bytes,
including reads and readback. Add 160 B per switch to Tuck as an
allowance for three 10 B root addresses and changed decimal length
fields in read, write and verification of the controls. No control
format has been deployed. This is not a price for CPU, fsync time,
device requests, co-resident work or physical write amplification.

Debug panel (bytes vary with serialized domain IDs):

| Charge | First growth | Dispersed updates |
|---|---:|---:|
| Whole including shared selected reads, B | 51,496,149 | 197,103,688 |
| Darn including shared selected reads, B | 58,231,641 | 218,670,189 |
| Tuck selected blocks | 2,154 | 10,105 |
| Tuck written blocks, also checked | 2,345 | 6,607 |
| Whole non-index traffic retained by Tuck, B | 2,741,461 | 31,916,104 |
| Extra control allowance, B | 41,600 | 41,120 |
| **Tuck total, B** | **30,816,085** | **127,471,848** |
| Index extent forces, whole / packed | 486 / 468 | 1,428 / 1,364 |

The packed total is `(selected + 2 × written) × 4096 + non-index +
allowance`. On the first mix even the whole-page control with **free**
selected input and just one write per page still needed 35,194,069 B.
The crossing comes from sharing output and verification, not merely
deduplicating reads. The 3,431,555 B residual is not a budget for
each of the other goals. The release replay gave 30,802,900 and
127,417,107 B for Tuck; its dispersed free-input, free-placement
price was 37,341,036 B. The leaf counts and decision agreed.

## A survivor is still a cost

The model packed 1,741 then 6,241 guest pages. At the two boundaries,
125 then 531 groups had only the host left after hosting guests.
The current bank prefixes stranded 281,521 then 1,084,281 B of retired
members. There were 351 then 955 live blocks; peak selected plus
incoming blocks were 359 then 978. Keeping previously written block
tails took 664 then 1,851 touched blocks across both sides, versus
701 then 1,958 in the paired whole-page control. These are not
filesystem allocation measurements. Reserved sparse extent spans
grew from 56,623,104 to 150,994,944 B in either layout.

The largest changed index sets had 22 then 63 pages (at most 26,371
then 73,064 B per switch). The modeled recovery walk checked the
changed set at each switch, not all earlier decisions. These are
observations, not universal restart bounds. In the separate
[survivor challenge](../../crates/reference/src/next/tree/tuck/survivors.rs)
15 groups each kept their last leaf. A further 32 switches exercised
torn and abandoned staging, same-revision reuse, missing blocks and
damage to either member. Abandoned writes cost an additional staged
prefix and image in that test, not a new logical decision. The
healthy totals above exclude this fault schedule. Blindly grouping
siblings instead lost an unchanged leaf on the second replacement.
An older damaged or missing child **did not** fail a subsequent
changed-set check; reading that child refused, while its sibling
still verified. Recovery does not certify the entire history.

For the [two deployment profiles](../scale-model.md#storage-profiles)
the authority would need independently verified EBS or local SSD
service. NVMe scratch cannot substitute for protection. No transfer
to S3 or RustFS occurred; online custody, site loss, repair, erasure,
search and service tails remain unpaid. No production decision follows.

**Reopen** for a change in the bytes that must be made independently
recoverable per switch or a verified different transfer dependency.
Require cold reconstruction and a bounded, paid retirement path
through another split and interrupted replacement. Do not replay a
ninth decision or make readers chase an ever-growing chain.
