# Waiting to choose a destination can improve batching

**In a three-shard example it halves worst-case writes.** Assigning
an arrival to a shard immediately costs two outputs. Letting it keep
two alternatives until flush costs one. The directory must still
remember where the member went. Charging a fixed tag for that
decision erased the improvement at the 2 PB checkpoint.

[Protocol](thinnest-protocol.md) · [Game checks](thinnest-finite.md) ·
[Price](shoal.md) · [Replay](shoal-replay.md)

## A guarantee, not an expected fill

`T` distinct requests arrive individually. After handling each, a
front can hold `H` unplaced names. An output packs up to `b` names
in one of `M` homes. Only first placement is charged. Final pending
names are allowed. The next input can depend on the front. This
stress is different from an offline schedule with a known future,
or a distribution of independent names.

With one destination per request, the minimax number of outputs is

```
K = min(b, 1 + floor(H/M))
outputs = ceil(max(0,T−H) / K).
```

The adversary always selects a least occupied home. Its count
before arrival cannot exceed `floor(H/M)`; no larger group can
ever form. Conversely, wait until overflow, then flush from a
fullest home. At `H+1` at least one holds `ceil((H+1)/M)` names.
Each flush removes at least `K`. Before the last flush all earlier
flushes must have removed fewer than `T−H` names. This proves both
bounds, even against proactive partial flushes. For a known
deterministic controller its bad trace can also be generated in
advance. This is not a prediction about private random routing.

## Multiple legal homes

Allow all `d`-subsets of `M` as inputs on the small grid.

* **Choose on arrival.** Offer the `d` least occupied homes.
  The largest of them holds at most `floor(H/(M−d+1))`. The
  matching planner ignores any fixed `d−1` homes: every legal
  request still has a destination, so apply the fullest rule on
  the remaining `M−d+1`. This replaces `M` by `M−d+1` in the
  exact formula.
* **Choose on flush.** Count every pending name in all `d` homes
  it could use. There are at most `dH` incidences just before an
  arrival. Offering the `d` least popular homes now caps the
  attainable group at `min(b,1+floor(dH/(M−d+1)))`. At overflow
  a fullest home supplies at least `min(b,ceil(d(H+1)/M))`
  distinct names. Remove those names from every candidate set.
  The two bounds need not coincide.

For `M=3,d=2,H=1,b=2,T=3` any two pairs intersect. A deferred
planner can flush the first two together and keep the third. An
immediate planner holding the first name can be offered the other
two homes next. Flushing it early does not save a write. The
[exact max/min program](../../crates/goals/tests/shoal_price/game.rs)
checked 1,056 cases. The immediate formula always matched, the
deferred bounds held, and deferral strictly helped in 83 cases.
These are game values, not performance on the same fixed request
trace. The controller is not allowed to see future arrivals.

## Can those inputs exist at large scale?

Do not assume there are enough 128-bit names for every subset at
arbitrary fan-out. For `d=2,3,4` use disjoint complete neighborhoods
of 1,024 homes each and ignore the remainder in the adversary.
Predeclare `T` different names per subset within each block, apart
from all old IDs. The [capacity check](../../crates/goals/tests/shoal_price/adaptive.rs)
counts the required namespace explicitly. At every step use a
block with least total load, then the least-loaded `d` homes in
it. In the two upper bounds on possible group size replace `M−d+1`
by `floor(M/1024)·(1024−d+1)`. The fullest rule for deferred
placement still works over all homes. A secret hash, a different
candidate family or moving the original homes can change this
result. It is not a claim about finding these inputs for a particular
hash function.

## Where the routing bill returns

At [Shoal's 2 PB prices](shoal.md#same-resources-as-the-previous-decision)
one ideal resident copy needs at least **7,640,827,620** homes.
The single-home game therefore guarantees groups of three, not
the five needed with one unamplified paid lookup. At least
**31,121,280,000** first outputs are forced versus **19,432,699,007**
permitted, costing at least **8,041,162,105 B/s**. To guarantee
five would need at most 3,890,160,000 homes; the page numbers alone
would need at least 2,484,587,560,000 B. With the exposed probe
tariff the threshold rises to seven. Even that is before route
publication, proofs, search and any retry hits.

Grant free front RAM and one ideal local label per name. Compare
free destination information with charging `ceil(log₂ d)` extra
bits **on every retained member**. Recompute the minimum possible
home count each time. The table shows the deferred game at that
count; its two group bounds coincide on these rows.

| Homes offered | Extra bits | Minimum homes | Group | Direct peak B/s | Exposed peak B/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 0 | 7,640,827,620 | 3 | 8,041,162,105 | 8,068,660,542 |
| 2 | 0 | 7,640,827,620 | 5 | 7,997,319,468 | 8,019,481,235 |
| 2 | 1 | 15,281,655,239 | 3 | 8,041,162,105 | 8,068,660,542 |
| 3 | 0 | 7,640,827,620 | 7 | 7,978,462,004 | 7,998,404,390 |
| 3 | 2 | 30,563,310,477 | 2 | 8,095,764,317 | 8,130,134,675 |
| 4 | 0 | 7,640,827,620 | 9 | 7,967,969,202 | 7,986,695,031 |
| 4 | 2 | 30,563,310,477 | 3 | 8,041,162,105 | 8,068,660,542 |

**What could change the decision?** With four choices the exposed
tariff allows at most 10,404,241,407 homes under this adversary.
At that count the ideal local-width floor leaves 232,126,758,188 B
total, **less than 0.518 additional bits per old name**, not two.
With three choices the corresponding allowance is below 0.029 bits.
These are necessary screens for this coding of the local label,
not a universal bit cost. They grant free updates to the route.
Two direct probes on every miss already exceed the budget before
any index writes. A model trained to pick among the same fixed
tags cannot remove the charge. A joint representation, selective
renewal or changing how much of the history participates in the
choice must pay for the missing information under repeated growth.
