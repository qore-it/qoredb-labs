# D071 · Which work can one transaction record replace?

**Keep the new search path opt-in. Test a live constructor, not
another filter width.** Across the final-cut queries, adaptive
signatures reduced candidate group reads from 117,312 to **7,164**.
An oracle with the same 1,536-byte budget could save only two more.
A fixed 16-bit filter did better with more space. The single-copy
format is a checked replay, **not** a new source of authority.

[Plan](native-plan.json) · [Protocol](native-protocol.md) ·
[Sources](native-sources.md) · [Encoding](native-format.md) ·
[Reproduction](native-replay.md) · [Decision](native-071.json) ·
[Checks](../verification.md#native-transitions-and-exact-search--2026-12-20)

## Discover schedules before choosing a format

The [generator](../../crates/goals/src/convergence/native/synthesis.rs)
searched two finite spaces:

* Which observations distinguish when an ACK is legal and when a
  current answer is legal? It enumerated 32,000 three-voter worlds,
  including competing values. When a proposed feature set gave the
  same observation for different required answers, the differing bits
  became a new constraint. After 67 counterexamples, seven of ten
  features were sufficient. The 128-row table uses *matching*
  applications, fresh read majority, term, head, policy, actor/branch
  and coverage. Matching applications already intersect the durable
  vote mask. This does **not** remove majority acceptance or authorize
  a read from an old majority. The table is a research output, not
  runtime policy.
* Where can the prior selection be stored? Cross replay, preinstalled
  private roots and a directly addressable native record with drain,
  fold, late or forgotten proof and terminal closure. Count the union
  of positions needing replay and adoption after each cut. A fixed
  pair issues three eight-position windows. Vary the pair, order of
  acceptances and surviving pair. Of 21 programs at 378 cuts each,
  five kept the active tail bounded and ended closed: drain on all
  three layouts, or fold with final seal on private and native roots.

The decisive interruption is **one voter into the second acceptance**.
Writing the old proof only afterwards leaves sixteen positions at
risk. Even an atomic fold is insufficient if the first eight still
require replay. With an addressable predecessor, the new frame can
bind the old proof and leave only its own eight unresolved. This
assumes recovery can distinguish a complete atomic frame from a torn
one. A nonparticipating voter sixteen positions behind stays fenced.
This is not a proof of leader election, simultaneous quorum changes,
or availability after arbitrary loss.

## Admission

The [model](../../crates/goals/src/convergence/native/prices.rs)
keeps the full D070 Frontier cold reservation including worst-case
search. It credits **no** scan savings. The one-day turnover is still
conditional on verified coverage, all seven calendars, 297% provision
and the inherited reserve. Every block pays its terminal seal, even
a partial block. Single-window rows always pay one.

At 100 Gbit/s, a 16 µs protected vote, the scalar caller plus Guarded,
both losses and both term loads, these are common fits out of 144.
Native pays the largest filter allowance even for the adaptive arm.
Private gets the optimistic scan cost, plus two install stages.

| Layout | Seal every (decisions) | D=1 µs | D=2 µs | D=4 µs | D=16 µs | Maximum D (ns) |
|---|---:|---:|---:|---:|---:|---:|
| Private | 3 | 3 | 1 | 0 | 0 | 2,064 |
| Native | 1 | 5 | 4 | 1 | 0 | 4,690 |
| Native | 3 | 5 | 5 | 4 | 0 | 14,069 |
| Native | 8 | 7 | 5 | 4 | 1 | 16,531 |

Three decisions between standalone seals admitted the experiment.
The eight-decision row is a sensitivity only: **every successor**
must still cover the previous decision at acceptance. Eight decisions
of outstanding proof or replay are never allowed. No 32 µs vote or
measured local persistence price fit. At 50 Gbit/s, three decisions
allowed only 3,119 ns for a native seal.

## What ran

There are two distinct implementations and no claim that they
already compose into a new durable quorum.

1. **Live opt-in search.** `Serving::Native` builds metadata on the
   same input record used for indexed points and Follow. It becomes
   eligible only on checked application. Current authorization still
   runs. The engine tests used actual voters, denied access, stale
   views, duplicate terms, pagination, overwrites, erasure, lost
   learning, lag and recovery. Unsupported coverage retires the
   accelerator or uses the ordinary view. The Complete ledger and
   serving installation still run.
2. **Closed transition files.** Reuse the physically checked D070 v2
   input. For Guarded and scalar Reply, create one file per policy
   per voter, with the request, outcome, navigation, term metadata
   and predecessor binding together. Independently reconstruct every
   byte. Reopen only against an external anchor. Test interrupted
   copies and a pinned reader across a checked eight-position extension.
   The producer saves an already closed file. It neither selects a
   root nor measures one live force per decision.

## Search result

The two original probes at each cut were too easy. Weighting by
D070's eight Guarded and sixteen Reply copies per format gives 2,160
candidate group reads for scan, 904 at 8 bits and **120** for all
three other policies. That agrees with the design estimate but does
not distinguish those policies.

Instead query every distinct present term and 256 absent terms per
final cut: 2,416 Guarded and 3,076 Reply. Each row below counts
**one** copy of each history; the two voters returned identical
answers, masks and canonical input charges. The last column is
observed time summed across **both** voters and both query sets,
including result hashing. It is a local diagnostic, not a paired
service benchmark.

| Policy | Peak packed B/window/voter | Guarded groups | Reply groups | Candidate input B | Local rank total (ms) |
|---|---:|---:|---:|---:|---:|
| Scan | 0 | 43,488 | 73,824 | 275,567,716 | 1,406.35 |
| 8 bits | 767 | 17,616 | 29,558 | 110,804,164 | 608.31 |
| 12 bits | 1,415 | 3,316 | 4,993 | 19,518,611 | 130.60 |
| 16 bits | 1,918 | 2,244 | 3,037 | 12,403,009 | 93.03 |
| Adaptive | 1,536 | 2,599 | 4,565 | 16,819,765 | 117.73 |

The [adaptive allocator](../../crates/engine/src/quorum/indexed/native/filter.rs)
minimizes expected false-candidate **bytes** under uniform misses,
not the actual query counts. An independent exhaustive allocator
matched every width. A clairvoyant allocator minimizing **groups**
for these actual queries at the same cap attained 2,599 and 4,563.
That leaves **0.028%** group headroom. No training on this menu.
Changing the cap matters more: fixed 16 bits saves 26.28% of adaptive's
groups. Compare it wherever that additional storage is affordable.
No forecast may stand in for exact text, coverage or score checks.

## Storage and the stopping rule

Both files together, including terminal seals, in bytes:

| Policy | Guarded | Reply |
|---|---:|---:|
| Scan | 132,754 | 149,282 |
| 8 bits | 136,200 | 153,834 |
| 12 bits | 139,112 | 157,770 |
| 16 bits | 141,374 | 160,778 |
| Adaptive | 140,612 | 158,372 |

The largest frame was 26,753 B against 28,672 B per voter. The seal
was 136 B. These are actual closed file lengths. They are **not**
the physical write amplification, sustained retained footprint or
replacement cost of a production database. In particular, do not
subtract them from D070's ledger plus projection as realized savings.

The fastest three-window adaptive build was **762,577 ns** Guarded
and **929,150 ns** Reply, versus aggregate planning times of 271,872
and 362,496 ns for all work. Even scan took 381,333 and 412,252 ns
respectively. Build includes reconstructing the closed records,
encoding frames and producing the seal, not syncing or reopening.
It refutes using that constructor unchanged in the foreground,
not every possible online implementation.

The [campaign](../campaign.md) now asks whether a voter can construct
the transition incrementally from the real received input and bind
only the work that depends on a chosen predecessor at decision time.
Keep the control and stop on any uncharged revalidation, ownership
change, slow reader or uncovered suffix.
