# Selvedge: pooling is useful, but can the directory be renewed?

**The files can share a new membership page. The literal directory
cannot afford to keep doing it.** At 2 PB all eight tested layouts
with full base cuts and an eight-byte diversion per new name fail
the memory or transfer test. Even the cheapest surviving memory
case costs **8,014,583,040 B/s** with direct reads and several
obligations free. This is not a lower bound for every index.

[Plan](selvedge-protocol.md) · [Service](../../crates/goals/tests/selvedge/bill.rs)
· [Renewal](../../crates/goals/tests/selvedge/renew.rs) ·
[Profiles](selvedge-tiers.md) · [Replay](needle-replay.md)

## From a packet to a weekly bill

Keep [Apron](apron.md)'s 100 MB/s useful ingest, 180,100 fresh
checks/s, 200,000 successful historical points/s, clock read and
audit, 3×64 MB/s ranges, protected hot day, movement, 20% reserve,
one missing home and two missing cold sites, monthly audit and
weekly replacement and readback. Reprice both retained and new
membership. Write, check and retain the same independent 96 B
ordered answers. Leave the original pre-ACK obligation intact.
No unprotected decision is waiting for an index packet.

[Tenon](tenon.md)'s promoted minimum still allows a boundary hit
without the page body. In its seven-move group it changed 460 B
against 444 B for a duplicated key. At 2 PB even delaying position
retrieval, [Apron](apron.md#price-comparisons)'s best exposed
data price was 7,990,016,927 B/s before that extra hit dependency;
one private 512 B write per changed leaf missed at 8,072,926,119.
We do **not** inherit the boundary saving. Each new name probes
one full sector. A matching retry must verify the ordered answer.
The comparison changes the whole placement rule, not just the number
of bytes transferred by the old carry schedule.

The [balanced histories](loom.md) give a separate legal input for
each geometry. Give a pack every compatible optimization: arbitrary
source pages within the arena, full use of the slots, direct landing
in a fold and no read-modify-write or old parity input. Price dense
sequential protection and readback rather than independent random
writes. Grant free discovery, seals, controller and renewal inputs
initially. Search traffic, CPU, fencing, revocation, placement
imbalance and the cost of serving the rest of G01–G09 are not
covered by a positive margin.

For each of 31 point masks and 44 index and 44 outcome layouts,
take the worst of five **joint** loss classes, then minimize.
For a given index code, membership output costs the same in all
classes. Keep the lowest worst intercept at that code and add its
own slope. The resulting 44 lines support integer thresholds and
the repeated-week calculations. Check the original meter before new
outputs, including [Thimble](thimble.md)'s reduced calculation,
against all 60,016 assignments. Direct gives a single sector under
loss and independently cheapest retained and new protection. It
is more generous than any requirement for an exposed layout.

## Reuse the same write only once

Let `P` be [Loom](loom.md#the-same-certificate-limits-packing)'s
lower bound on weekly publications, `F` the total fold floor over
`w` weeks, `A` active arenas, `n` the smaller initial population,
`b` slots per page and `t=7a` new names per arena each week.
Count at least one output page for every publication. A fold can
serve as **one** of them and includes the old base. In the first
week this gives, in pages:

```
P + F (ceil(n/b) − 1)
```

Take the maximum with three other lower bounds, **not their sum**:
all entry outputs packed once, per-arena fresh rounding plus
`floor(n/b)` per fold, and `ceil(n/b)` per fold even with free
new entries. No writing future names before their arrival. A
completed full page is not changeable without a new page output.
Use actual initial stock including the extra member in larger arenas.

For repeated weeks the test does **not** start with a fresh rule
allowance. It drains the hot backlog each week. At every later
fold all names covered at the previous drain are old inputs. For
each week boundary independently give the following suffix a fresh
schedule with zero starting age but the original RAM limits. This
lower-bounds the number of folds in that suffix. Multiply by the
increase in each fold's cost: `t` entries, or the increase in
`floor(n/b)` or `ceil(n/b)` using the new base size. Sum these
increments on top of the first-week coefficients. Counting just
the larger arenas with the **entire** age allowance further bounds
the extra original entries they rewrite. Do not assume every fold
hits one of them.

An independent replay partitions the arena numbers at the queue
wraps and the last larger arena. It materializes the base on a
scheduled fold day and otherwise writes the day's additions. Its
entry, page and RAM checks include old additions on repeated folds.
This witness need not fit: the 24/24 case uses 2,172,641,205,720 B
at its highest day-end cut without deferring any arrivals. The
lower floor, not the cost of that witness, is used for exclusion.
For amortization hold the starting tariff fixed and even waive
incremental retention, audit and repair. This tests provisioning
on the same allocation, not a forecast of when new machines arrive.

## Where the answer changes

Minimum exposed B/s at 2 PB. “No folds” still pays for the pending
limit; “17 bits” gives the [test](twine.md) free addressing and
framing. The last column uses the literal base and eight-byte rule,
no pins. A dash fails memory even in the relaxation.

| High bits / slots | Position B | No folds, free route | 17 bits | 8 B |
|---|---:|---:|---:|---:|
| 16 / 25 | 6 | 7,898,060,959 | — | — |
| 16 / 22 | 8 | 7,917,360,194 | — | — |
| 24 / 26 | 6 | 7,892,638,958 | 7,892,638,958 | 8,410,048,948 |
| 24 / 24 | 8 | 7,903,968,271 | 8,390,064,613 | 8,994,104,920 |
| 32 / 28 | 6 | 7,942,562,732 | 7,942,562,732 | 8,128,011,359 |
| 32 / 25 | 8 | 7,956,046,790 | 7,956,046,790 | 8,329,695,156 |
| 40 / 29 | 6 | 8,038,584,349 | 8,038,584,349 | 8,049,233,791 |
| 40 / 26 | 8 | 8,052,068,408 | 8,052,068,408 | 8,160,841,408 |

* **24/24:** at most 3,515,557 folds fit the output allowance even
  ignoring old read inputs and remainder costs. The scheduling
  floor is 39,907,921. Even free probes cost 8,764,565,762 B/s.
* **32/28:** 46 bits per rule survive the exposed lower test,
  not 47. A single extra 64 B per active arena drops this to
  **18, not 19**: 15,491,918,757,376 versus 18,533,542,526,464 B
  of output for an allowance of 16,990,258,811,792 B. Even the
  17-bit gift fails over four weeks at 8,014,143,205 B/s.
* **40/29:** the eight-byte stream looks affordable at
  7,936,531,214 B/s if every arena can pack the whole week. One
  hot day does not permit that. At least 44,088,480,000 publications
  are due, already 22,573,301,760,000 B before extra fold pages.
  Even without folds direct reads cost 8,005,128,944 B/s.
* **10 PB:** the literal cuts alone fail every geometry. Extra
  transfer capacity is not extra routing RAM. A free base pilot
  changes the result; it is not the same as a working pilot.

**Decision:** keep the shared write as a correctness control. Stop
requiring every rule retirement to repack the whole base. A different
route must pay for evidence that selects the current physical page,
including the page addresses it leaves fixed. Neither periodic global
rebuilding nor leaving an unbounded list of daily labels resolves it.
