# Moving a serving home without moving the old bodies

**Pivot from four complete historical directories.** The old bodies
could stay where they were. Reopening a current directory and three
surviving storage files answered every tested pin. But all 156
service cases missed their shared budgets when each replacement
had to be verified, including the full-copy control with one loss.
More storage zones alone cannot rescue the paid 48 B reference on
the decision-heavy private frame at 2 PB under these rules.

[Protocol and primary controls](triad-protocol.md) · [Service ledger](triad-service.md) ·
[Domain-count test](triad-horizon-protocol.md) · [Replay and pins](triad-replay.md)

## What separated

The [first-change control](freeze.md) needs to replace the entire old
base when two complete serving copies must be restored. Instead,
keep the ordinary protected append for fresh decisions and all their
outcomes. After a separately checked transfer, select the **same**
logical versions in independent storage. Retain the exact version
header, ordinal, length and content digest at the serving homes. The
last three fields cost 48 B per event in this fixture.

This adds a dependency. The voter-resident [indexed record](resident-history.md)
can return the body with the selected entry. Here the directory must
choose the winner before an independent source can return its bytes.
It cannot use a body from a cache or a former location to establish
currency. Neither path fixes the [durable startup limit](protection-077.md).
No pre-ACK protection was removed.

### How much storage does a direct read require?

Store three equal data packets on the edges of a triangle, each at
both its endpoints. The fourth site holds the XOR of all three.
Rotate the parity site over four groups. Any two data vertices have
all the values. One vertex and parity recover the missing value.
For 12 independent inputs the four sites store seven packets each.

This **7/3** ratio is tight under the stated access conditions.
Let `S` be total independent data, `N` the sum of stored information
and `D_i` the items recoverable at site `i` alone. Placement is fixed,
with no informative side channel. Each pair must recover `S`, yet
the pair has at least `|D_i ∩ D_j|` common information. Sum the six
pair inequalities. A value needs at least two direct sites to remain
direct after any one loss. Therefore `3N ≥ 6S + S`. This is not a
bound on compressed application payloads or adaptive routes.

[Raw packet enumeration](../../crates/goals/tests/triad_bounds.rs)
checked 1,216 subsets in 64 helper states. With one loss, all 48
single-item cases took one packet. With two losses, 60/72 still took
one; 12 needed three. Once the target is known:

| Layout | Stored / source | Worst individual reads, one / two losses | Source reads to rebuild one site, three / two helpers | Target writes |
|---|---:|---:|---:|---:|
| Three | 3 | 1 / 1 | 3/4 · 3/4 | 3/4 |
| Edge | 12/5 | 1 / 5 | 3/5 · 1 | 3/5 |
| Triangle | 7/3 | 1 / 3 | 9/12 · 11/12 | 7/12 |

Individual reads are packet counts, not comparable packet widths.
Rebuild fractions are per original byte. With three helpers, recreating
one parity group takes three inputs; the other three groups take two
each. With two helpers, two of those groups now take three each.
The best per-stripe helper counts are `(3,3,3)` or `(5,6)`. Edge
spends more storage but less three-helper traffic. No layout dominates.

## When may a reader use the retained bytes?

The [interruption model](../../crates/goals/tests/triad_cut.rs)
starts with hot data on A+B and complete indexes. It models one
fixed B+C publication. Four distinct checked storage roles must
match the original bytes. Both publishers must vote and apply
before a proof can be installed. A bare vote does not serve as one.
Retirement additionally requires both installed proofs, readback,
withdrawal of old authority and all four live roles.

Two publisher orders × eight cuts × three surviving home pairs ×
eleven storage masks × eight positions gave **4,224** observations.
704 used hot data, 1,408 decoded retained data and **2,112 stayed
pending**. Exactly 1,408 lost B. Revocation denied every observation.
Only one of 896 retirement combinations passed. With zero or one
storage role after selection, all 60 probes refused even
where an old hot copy remained. Premature deletion at A before
publication left A+C unable to answer despite four staged roles.

If only B held the proof, losing B left no directly usable retained
predecessor in that cut. Of 256 possible outstanding subsets only
the empty one left room for another full group of eight. With a
directly installed proof at C all eight positions could be read.
This tests the [union rule](delivery.md), **not** a live admission
algorithm. Fences, non-rollback evidence and withdrawal are trusted
inputs. Pending is unavailability, not a proof of progress.

## Reopened file trial

The [generated branch fixture](../../crates/reference/tests/crossbar/history.rs)
has 52 decisions and 33,210 logical payload bytes. The tapes also
keep seven bytes of deletion reason. On A+B, retain the first 22
decisions (main and side through 12), reading all 48 original values
from a verified tape. Reconstruct each from each of the six storage
pairs before withdrawing the original. With A absent, copy the base
directory to C and install 30 more decisions with 85 values on B+C.
Remove B and one different cold role in each of four trials.

The [reader](../../crates/reference/tests/triad/read.rs) reopens C
from the selected files, not the builder. Compare it and then
restored A separately against the [ordinary API oracle](../../crates/reference/tests/freeze_home/oracle.rs).
Each of the eight passes matched 6,858 points (400 inherited, 13
tombstones, seven restore observations), 74 outcome probes (52
present, eight non-writes), and 162 range predicates (58 empty).
Outcomes included the intent binding; no body was fetched to check
them. Ranges use the complete fixture universe and the public range
and feed results, not an indexed range performance test.

* **Incomplete authority:** remove version 27 from the directory but
  keep every outcome, value and declared count. Trusting that new root
  on its own returned 18. The selected binding rejected it, including
  a same-length file substitution. Removing the winning hot tape
  refused the current read and a held result, without losing an
  independently covered historical pin.
* **Movement during a read:** change the location actually used,
  recheck the new file and retire the old one. The old ticket could
  not deliver. Fresh resolution of the same target reused 119 private
  bytes; the two lookups together still cost 4,204 proof bytes. A new
  fetch read one more packet. Altered bytes, a lost mount, corrupted
  storage, and revocation followed by re-grant could not authorize
  the old operation.
* **Continuity:** three unchanged storage descriptors could be shared
  across a serving change. Rechecking the replacement read 7,632–8,321 B,
  versus 31,817 B to reopen all four. A byte-identical replacement
  at the old name could not inherit the descriptor. Even returning
  the original directory after an observed outage did not revive
  the withdrawn handle. Remounting required fresh verification;
  an old ticket could not deliver through the new attachment. The
  tests use local file identity, mode, change time and content checks
  under a trusted installer, not a secure mount, continuous media
  monitor or protection against a hostile writer.

### What actually moved

* The 12,117 B prefix cost **30,757 B** in storage: 28,273 B at the
  equal-width ratio, 448 B length fields, 976 B excess parity and
  1,060 B of tape headers and offsets. The writer read back 31,817 B:
  headers and offsets are parsed before the full digest pass. Opening
  all six pairs read 95,451 B, then checking every reconstructed value
  read another 101,400 B plus 6,144 B of offsets.
* B→C base directory 46,065 B plus C→A suffix 97,210 B gives
  **143,275 B** of serving transfers versus 155,817 B including
  the original hot tape at identical directory width. This comparison
  isolates copying, not total savings. Each transfer reads and writes
  its size and rereads **both** sides. The base comparison alone read
  92,130 B. The first four two-home publications wrote 6,488 B and
  read 19,464 B. The additional move wrote another 2,068 B of
  selections and read 6,204 B. See FILES for initial replication,
  acquisitions, readbacks and syncs; do not add alternative trials.
* Each three-helper rebuild read 36 packets (8,790–9,521 B plus 576 B
  of offsets); all twelve two-helper alternatives read 44 (11,361–12,501 B
  plus 704 B). Each wrote and fully checked one 7,367–8,056 B file
  against its original identity. The simple first-available file
  reader split 36 packets as **16/12/8**, not 12/12/12. Do not
  assume the model's balanced helper service was implemented.
* Per pass, 1,421 cold hits read one packet each, 391,123 B including
  offsets. A direct path would deliver 362,703 B of these values;
  a relay adds that much link traffic. The 735 hot hits delivered
  180,736 B. The directory alone used 11,118 paths, 83,860 reads,
  **22,083,226 file bytes** and 22,418,666 framed proof bytes.
  A cheap last hop does not buy a cheap lookup.

These are logical successful-path byte charges, not block traffic
or timings. The file trial uses A+B for retirement, not the model's
B+C publication. It exercises two installed copies at a time, not
the service model's four. Its in-process gate supplies a current
selection; the still-present ordinary store is a test oracle, not
a helper. It does not implement a quorum, access control, physical
erasure, independent power faults, concurrent repair or multi-PB
qualification.

## What more storage zones cannot fix

The [four-zone screen](triad-service.md) failed even with the choice
of balanced code relaxed. Now allow `n ≥ 4` independent cold zones,
any `n−2` sufficient. As before, metadata can identify and check
packets but is not a separate source of their contents. Set
`K = (n−1)(n−2)/2`. Let `E` of the `S`
independent equal units be directly recoverable at exactly two sites.
The other units are at three or more. The total of all local direct
sets is at least `2S + (S−E)`.

At each site, subtract the information of its locally decodable
items from its stored information. For each erased pair, the sum
of these residuals on survivors must cover the items whose only
direct sites were that pair: they are independent of all survivors'
direct items. Sum over pairs. Each residual is counted `K` times,
each exactly-twice item once. Thus

`N ≥ 2S + (S−E) + E/K ≥ (2 + 1/K) S`.

Put one item on each edge of a complete graph on `n−1` sites and
their XOR at the remaining site. Two missing vertices lose exactly
one edge, recoverable from parity. Lose parity and one vertex and
no edge is missing. Rotating parity balances the construction.
[HORIZON](../../crates/goals/tests/triad_cost/horizon.rs) checked
28/12, 344/168 and 3,376/1,680 stored/source packets at 4, 8 and
16 zones. Without direct access, use the weaker `n/(n−2)` bound
by summing the survivor inequalities.

For storage factor `s`, cold bytes `C`, serving home `H`, useful
growth `U` and live work `V` from the service ledger, give the
designer this optimistic shared B/s price:

`V + (1+s)U + (4H+sC)/month + 3(H+sC/n)/week`.

The largest lost site holds at least the average. Grant one source
read, one write and one readback per unit, ignoring extra helpers,
padding, links, new archive verification and urgent scheduling.
No audit credit. The limit as `n` grows gives away cold repair.
Recompute **all** metadata-dependent terms when varying the price.

On the private 1,800+1 frame there are 901 committed updates per
useful MB. Base metadata costs 316,960 B; adding 48 B each costs
360,208 B total. The first domain counts **not ruled out** are:

| PB | One-site read after one loss | Base | With 48 B | Maximum metadata B/frame with unlimited zones |
|---:|---|---:|---:|---:|
| 2 | required | 65 | none | 338,669 |
| 2 | waived | 12 | 23 | 400,453 |
| 10 | required | 11 | 16 | 458,773 |
| 10 | waived | 7 | 8 | 518,451 |

At 2 PB with direct access, **24 B** per update remains, not 25.
Even the limit costs 8,302,685,830 B/s with the 48 B locator.
At eight zones the ceiling of 155,824 B/frame excludes even the
base. None of these is an intrinsic minimum for a database index.
The result depends on this live bill, four full serving directories,
independent payload, direct access and verified replacements. It
does not rule out moving the historical index itself.

## Why test a different directory?

**Planning calculation after the results, not a seventh report.**
Return to [D018](repair-018.md)'s idea of archiving metadata too.
Give all layouts the same optimistic separation: each serving home
keeps just one day of *all* bytes and a free current root. Keep the
48 B charge in the historical records. Divide immutable groups evenly
among **all four-site subsets** of `n` independent cold domains,
rotating roles. This is a different failure topology, not a way to
count one facility as many. One lost site affects `4/n` of groups.
Among those, another unavailable site affects `3/(n−1)`.

On the same decision-heavy private frame let `G = 136,020,800 B/s`,
`H = 86,400 G`, `C = 1.360208 × payload − H`. Let `s`, `r3`, `r2`
and `q` be storage, three- and two-helper rebuild reads and worst
two-loss packet count in the first table. Take equal packets.
Charge a readback of **every new archive write** as well. For
`f = 3/(n−1)` and `R = 4C((1−f)r3 + f r2)/n`, the planning bill is:

`V + (1+2s)G + (4H+sC)/month + (3H+R+2sC/n)/week + (q−1) × 200 MB/s`.

`V` already includes the first 200 MB/s. Concentrate all point
demand on difficult packets; this is a stress case, not a distribution.
With eight domains all three exceed 8 GB/s at 2 PB. With sixteen:

| Layout | 2 PB, GB/s | 10 PB, GB/s |
|---|---:|---:|
| Three | 8.408 | 31.375 |
| Edge | 8.003 | 26.787 |
| Triangle | 7.594 | 26.412 |

At 2 PB this last case leaves **406.4 MB/s** for everything omitted.
One extra directory fetch costing three bytes per useful point byte
would consume 600 MB/s. Neither that fetch nor a free root is a
given. Test the paid route, including proof of a **miss**, before
choosing any layout. This sensitivity does not establish links,
urgent scheduling, growth headroom, search and stream service,
physical independence, or affordable operation at sixteen sites.
