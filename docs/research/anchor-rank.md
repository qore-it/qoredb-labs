# A reservation is not a version

**Keep the restart counterexample. Do not promote the two-cell
index.** A replacement writer that allocated from the last selected
number made an abandoned value visible without ever selecting it.
Reserving a fresh writer term prevented that failure in the test.
The design also replaced a global directory walk with scattered
writes, two-site reads and a hard bucket limit. It has not met the
joint service gate.

[Original comparison](anchor-rank-protocol.md) ·
[Restart challenge](anchor-restart-protocol.md) ·
[One-contact challenge](anchor-selector-protocol.md) ·
[Reproduction](anchor-rank-replay.md)

## Separate three numbers

The [last experiment](delivery.md) lost the ability to admit the
next full group when even one prior position needed replay. What if
the protected record is usable directly after discarding every optional
serving copy? Try an address fixed by key rather than an in-memory map.
Three quantities have different jobs:

* **Height** orders the selected decisions of the domain, including
  conflicts and read-only outcomes. It is not the business feed.
* **Local rank** counts selected participations at one voter. In a
  three-voter system two sites advance each time. The third can skip
  a decision. A ballot may prepare at its next rank but cannot advance
  the selected count.
* **Attempt** names one proposal, including all its buckets. It must
  never be reassigned, even if the proposal lost before voting.

Give each bucket two head cells at each site. Preserve the newest
selected local cell and stage into the other. An immutable page carries
the complete updated bucket and links to older pages. A descriptor
at the proposed local rank names the height and attempt. Before the
rank is selected, the descriptor can be replaced. Afterwards it is
immutable. The rule assumes serialized, fenced writers, explicit
empty slots and verified installations that cannot silently roll back.

The caller needs a fresh selected frontier with the three ranks.
It reads both surviving sites. Ignore future ranks. For an in-prefix
cell, require a valid descriptor at that rank; ignore a different
attempt. Take the newest matching page across sites. Every selected
pair intersects every survivor pair. A stale shadow cannot win merely
because an unrelated decision advanced the site's local rank.
The property does **not** hold for disjoint write and read sets.

This borrows from [shadow paging](https://doi.org/10.1145/320521.320540),
[deterministic page shadowing](https://www.usenix.org/system/files/fast22-qiao.pdf)
and [commit-table visibility](https://doi.org/10.1109/ICDE.2014.6816691).
The controls include a [persistent directory](https://www.cs.cmu.edu/~sleator/papers/making-data-structures-persistent.pdf)
and a contiguous log with per-owner links. A mapping table restored
by replay, as in [LLAMA](https://www.vldb.org/pvldb/vol6/p877-levandoski.pdf),
still has to pay for its recovery interval. Neither double buffering
nor visibility by descriptor is claimed as a new invention.

## Interrupted selection

The [finite reader](../../crates/goals/tests/anchor_rank.rs) received
the surviving cells, descriptors and three high-water marks. A
separate oracle kept the selected history. Three consecutive groups
each varied the pair, which of two buckets changed (including both),
and whether the skipped site had staged a losing attempt at the
**same height**. There were `18³ = 5,832` histories.

For each, cross the next pair, write set and vote order. At ten
interruption points for each of 104,976 possible successors, the
**prior** frontier still returned the prior answers: 6,298,560
checks across two buckets and three survivor pairs. Both votes and
one application did not suffice to advance the grant. Matched
application at both sites admitted the successor in 104,976 cases.
The model also rejected a wrong-tag application.

One vote was visible in 1,049,760 survivor observations. A reservation
or lone visible vote does not authorize a fresh read. Adoption still
needs the [fenced recovery rule](resident-history.md). The groups
reserve eight positions symbolically: the test checks preservation
of selected addresses, not full eight-request execution, election
or the availability of the remaining physical budget.

## A crash before the first vote

1. Select three decisions. Leave a private address for `never` at
   one site. Sync it, then lose the writer **before its descriptor
   or any vote**. Remove the third site's file.
2. Read the last selected cut. A naive allocator picks its successor
   number. The new proposal changes only `balance`, using the same
   height, local rank and attempt as the abandoned proposal.
3. Select the new proposal. The old `never` cell now matches the new
   descriptor. Even rereading both copies of every *intended* edit
   before selection missed the unrelated phantom.

The [file control](../../crates/reference/tests/anchors/restart.rs)
exercises every survivor pair and either holder of the orphan.
A unique fenced term gives the new writer a disjoint range of attempt
numbers. Testing a term only against the last selected height is
insufficient: a writer could fail without selecting anything. The
replacement therefore durably reserves its term on both participants
**before** it can use an address. Any later pair intersects those
promises. The test charges two 64 B records and a sync at each site.
This does not implement leader exclusion, concurrent elections or
power-safe promises. The external fence remains indispensable.

All six combinations (three survivor pairs and either holder) exposed
the phantom under counter reuse. None did with a fresh term. A further
nine switches of responding pair rejected a previously reserved term
that had **never selected a transaction**, then installed a different
update under the next term. These are private-file controls; the
ordinary engine did not acquire this bug or a new allocator.

## Why a small rank vector is not a proof of current bytes

The [file reader](../../crates/reference/tests/anchors/access.rs)
requires the selected seal to match a separately supplied cut binding.
Each cell is bound to its domain, voter and offset. The test reads
the two 128 B seals at acquisition and again before and after each
bucket lookup. Once a writer reuses both cells an old reader must
reacquire the current heads and follow the old pin from there. A
placement change invalidates the old grant. Permission denial blocks
negative answers too.

* A damaged checksum, missing required descriptor or unreadable last
  copy is not an empty result. Even a **torn unselected shadow** can
  force refusal on the affected pair when the other copy is intact.
* In a deliberately weakened installation, replacing a current head
  with its genuine old empty bytes passed every local checksum and
  returned a false miss. The other pair returned the chosen value.
  A digest of a seal is **not** a membership proof for each mutable
  address. Fencing an old writer does not detect silent media rollback.

This is why [Roots 016](roots-016.md) required independent admission
checks. The new test compares supplied edits against prior selected
contents and rereads both staged copies. It does not independently
certify every omission by a faulty builder, the integrity of historical
links after arbitrary rollback, or the truth of an untrusted response.

## Drop the writer and one site

The [fixture](../../crates/reference/tests/anchors/fixture.rs) used
the same reopened, generated history as [selective delivery](delivery.md).
Main non-writes have a known position in the fixture's submission
schedule. We did not infer their order from the event stream. Each
of the 52 file decisions updated the guarded receipt; 44 also
changed at least one event bucket. Every decision had an abandoned
attempt on its excluded site. Selected local ranks ended at 35, 35
and 34. No single voter stored them all.

Drop the writer and its counter, retain a 32 B binding to the selected
cut plus scope and permission, and open only the two named files.
Two fixed 128 B header reads reconstructed the frontier. There was
no bucket scan, per-key address map or redo on open. This is **not**
reconstructing the committed cut from raw votes. The file exercise
models a selected decision per submission with explicit seals, not
production election, eight-wide batching or full log replay.

The [reader comparison](../../crates/reference/tests/anchors.rs)
matched across all three survivor pairs:

| Probe | Checks | Details |
|---|---:|---|
| Latest at all main and private pins | 20,574 | 14,106 misses, 1,200 inherited answers, 39 tombstones |
| Current receipt by branch and ID | 222 | 66 misses; 156 original intents matched and changed intents failed |
| Live range existence | 486 | 174 empty; three predicates shared a scan at each cut |

The price was 149,364 head reads, 149,364 seal rechecks, 76,228
descriptor reads and 78,940 page probes with 72,524,514 B of page
data. An empty range still needed every applicable bucket. The
writer staged 416 page copies. For 33,210 B of logical payload,
400,355 B of positional writes after initial formatting included
32,559 B for losers. These are encoded bytes, not media traffic.
The three sparse files together spanned 1,312,925,886 logical file
bytes. Fixed-stride sparse offsets are a test device, not a multi-PB
allocation scheme.

### Long history and a short collision limit

The [bucket page](../../crates/reference/tests/anchors/page.rs)
stores a complete sorted image, including updated values. A bucket's
own version number `r` is distinct from a voter's rank. Link to
`r−1` and, when useful, to `r & (r−1)`. An old query may take that
shortcut only if it will not overshoot the cut. There are at most
logarithmically many bits to clear between descents to a smaller
power-of-two interval. The conservative bound is quadratic in the
number of rank bits, **not** one read at an arbitrary old pin.

After **4,096** overwrites of a *different key in the same bucket*,
the unchanged first key was still in the newest page. It took at
most two page probes after resolving the heads. A delta-only
owner link could have to walk all 4,096 changes. Full images instead
paid 4,165,744 B of writes after formatting and 22,197 writer page
probes. The worst of 36 historical queries took 116 page probes.
This was not 4,096 distinct keys: with 472 B values the **33rd
distinct colliding key** exceeded the 16 KiB page. All three pairs
retained the first 32. Splitting, growing or reclaiming a bucket
without invalidating old cuts is not implemented.

Other fixture limits include 256 buckets, bounded descriptor space
before the 1 MiB record area, 8,192 attempt numbers per term and
one million attempt addresses. Initialization writes a 128 B seal,
a 64 B term promise and 40,960 B of cells per site. The largest
page in the branch test was 3,192 B. A 64-bit field does not remove those
limits. A page for a deleted key does not physically erase old data.

## Can we route to one site instead?

The [selector experiment](../../crates/goals/tests/anchor_selector.rs)
gives the caller an ideal code *before* it knows the target. No
second probe, forwarding or cached directory. A current page may
be on AB, AC or BC. Keep all three local ranks fixed by filling the
other two pairs with unrelated decisions and ending every history
with the same pair.

Two placements differing on a target cannot share a code. Lose
the site common to the two pairs at that target: the remaining
correct destinations differ. With `n` independent targets this
requires `3ⁿ` messages. For six targets, all 265,356 pairs of
729 placements were distinguished.

Even knowing the loss first does not solve it. Change from AB to
BC just once, then lose B. For each target independently assign
its update to one interval and a filler to the other. The ranks
are fixed, but `2ⁿ` destinations remain possible. All 2,016 pairs
of 64 six-target placements disagreed at a late choice.

| Common routing space | Loss not yet known | Loss known before encoding |
|---|---:|---:|
| 2,560 B | 12,921 targets | 20,480 targets |
| Plus 256 free information bits | 13,082 | 20,736 |

At 65,536 independent targets the first case needs 103,873 bits;
the second needs 65,536. A predictor cannot guarantee exact routing
under this contract. A stable pair, a target-aware service or an
extra paid copy changes the problem. These are **not** lower bounds
on all possible lookups.

## Where the cost moves

The [price comparison](../../crates/goals/tests/anchor_cost.rs)
isolates changes **above identical bucket pages**. Two 80 B cells
per bucket per site use `480 N` bytes. Each successful group touching
`K` buckets writes `2(80 K + 64)` B of heads and descriptors. One
losing draft at one site adds `80 K + 64` B plus discarded pages.
The 24 B rank vector excludes selection proof and authorization.

For the copy-on-write control let `I` count distinct changed internal
nodes. The explicit layout per site uses 48 B for each changed leaf
pointer, two pointers per internal node and one root. Inlining the
leaves eliminates the separate leaf objects. Also give the control
the entire new subtree and leaf addressing for free: it still has
`2I − (I−1+K) = I+1−K` edges to unchanged subtrees in this layout.
Price just those references and the root as a stronger optimistic
control. Empty or implicit old subtrees could change that price.

| At 2⁴⁰ buckets, two sites | Two-cell writes | Explicit paths | Inline leaves | Old edges and root only |
|---|---:|---:|---:|---:|
| 8 clustered | 1,408 B | 9,312 B | 8,544 B | 3,648 B |
| 8 dispersed | 1,408 B | 59,040 B | 58,272 B | 28,512 B |
| 40 clustered | 6,528 B | 18,336 B | 14,496 B | 3,552 B |
| 40 dispersed | 6,528 B | 277,152 B | 273,312 B | 132,960 B |

At that size the fixed table alone would occupy **527.77 TB** across
the three sites. At 2 PB the eight/five-write shapes would also need
16.95/27.12 TB of descriptors if all were retained. Retiring those
descriptors needs proof that no reachable cell, including an abandoned
one, still depends on them. Forty changes are a separate stress:
five four-value writes and eight receipts can name at most 28 buckets.
Old unpinned tree paths may be reclaimed. These are structural
comparisons, not totals for a feasible installation.

At 16 µs per protected start, the busiest site needs
`12,563(K+1) + 4,188` starts per 800 ms if every scattered head is
protected separately. Two changes fit the startup-only bound; three
take **871.04 ms**. One hypothetical atomic scatter takes 268.016 ms
before byte costs and all remaining work. The file test does not
demonstrate that device. Two independently routed site contacts
cost at least 4,000 ns of fixed CPU before traversal, above the
[3,920 ns predecessor allowance](resident-history.md). This is not
an SLO for arbitrary reads.

**Decision:** stop this placement as a complete answer. Keep the
ordinary indexed append, the optimistic shared-path tree comparison
and the restart tests. A successful replacement needs a reason why
the holder is known, or a paid lookup, without forcing scattered
metadata changes into every protected write. No claim about live
availability, ranking, automatic renewal, or joint G01–G09 service.
