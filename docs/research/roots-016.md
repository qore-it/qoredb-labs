# Roots 016 — can a successor actually use prepared history?

**Yes, for this small history.** A successor reopened two surviving
packs and selected a 32-position history without applying any commands
when all index segments were present. Omitting the last segment
worked too, with exactly eight positions of replay. Merely storing
the name or hash of an index did not establish coverage.

**No measured path has the required capacity.** All 32 release
cases recovered within two seconds and 24 replied within 40 ms.
None met the separate ingest budget. Even the single local selector,
which cannot tolerate loss of its authority, missed by at least
14.7× counting only the measured backend commit interval.

[Frozen protocol](roots-protocol.md) · [planning model](../../tools/roots-model.nu)
· [opt-in engine](../../crates/engine/src/roots.rs)
· [process harness](../../crates/engine/tests/roots.rs)
· [independent replay](../../tools/roots-evidence.nu)
· [decision](roots-016.json)

## The smallest useful counterexample

A writer inserts key 10 after checking that `[10,12)` is empty.
Another writer relying on the same observation tries key 11. The
second decision must be an abort with its own durable receipt. Now
suppose the first write was present, but its key or term disappeared
from an index **before that index was hashed**. Verifying the hash
perfectly on every read still admits a false negative.

So the new [pack](../../crates/engine/src/roots/pack.rs) separates
two checks. Before granting any authority, reread all three synced
copies, validate the transcripts against the ordered predecessor,
regenerate each covering index and compare the canonical bytes. At
reopen, verify the selected index pages against the identity accepted
by the witnesses. Do not silently treat an unexpected missing page
as a deliberate choice to replay.

The first check catches an altered builder output, not a common bug
in the builder and its own replay. The [scalar oracle](../../crates/engine/tests/roots/history/model.rs)
and [independent reconstruction](../../tools/roots-pack.nu) check
that risk separately. The negative tests recomputed valid hashes
after removing a term, key or retry entry, redirecting a payload
reference or changing a verdict. All five failed before a vote.
An unfinished interval scan also failed before staging.

This is not verification of every byte at recovery. A checked index
can prove that a key never occurred without first reading unrelated
payloads. Corrupt both copies of a referenced body after acceptance
and a **hit** must refuse when neither passes its digest check. The
same applies to a matching ranked result and a delivery containing
that body. Restoration of damaged copies is a separate obligation.

## The proposed history is not the decision

The feature `roots` has no dependency on the research runner. Each
domain starts empty with an immutable roster of distinct store IDs
and a fixed authority rule. One trusted local writer holds an exclusive
lease. It cannot replace an old proposal, change the interpretation
or manufacture a new voter by opening an empty directory. This is a
bounded single-generation experiment, **not** remote lease fencing.

One immutable file per owner interleaves groups of eight canonical
intents with their optional covering indexes. Each index records the
outcome positions, intent digests, body references, per-key versions,
term postings and retry directory. A pin chains the predecessor
commitment, intent and receipt. The same version entries serve all
intermediate cuts; filter by recorded position **before** selecting
the effective-time winner or scoring terms. Erasure uses the latest
selected policy, even on old cuts. A commitment to later prepared
bytes does not make their decisions readable.

In [Origin 015](origin-015.md) the bound concerned what can be
irrevocable, not the work needed to serve it. Here let `L` be the
certified prefix, `U` the largest possibly chosen prefix and `I`
the extent of installed indexes. The logical charge is:

```
max(0, L − I) + (U − L) = U − min(I, L)
```

The same position is not charged twice if both replayed and adopted.
At width 32, **24 installed positions are necessary** even when the
surviving authority identifies the final position exactly. In Full,
`I = width`. In Tail, `I = width − 8`. The planner examines 16,832
last-wave observations for Ordered, 2,816 for Grants, 4,160 for Zones,
two for a surviving Selector, and 2,816 for the negative Wide rule
at each candidate size. The Rust tests also enumerate assignments of
the hidden votes.

| Rule | Earliest irreversible evidence | 32-position dependency | Required availability on takeover |
|---|---|---|---|
| Ordered | Five of nine endorsements of the next eight with proof of the previous group | Four waves | Any five surviving witnesses |
| Grants | The fifth mark selects eight; each extra mark adds eight up to 32 | One wave, eight marks for all 32 | Eight surviving witnesses |
| Zones | Five of nine for eight positions, priced for losing a whole zone | Four waves | All witnesses outside one named zone |
| Selector | A conditional replacement on one surviving local authority | One local durable commit | That same store must survive |

Ordered gets prebuilt cuts, pipelined independent writes inside each
wave and identical pack placement. The actual writer waits for the
previous wave to finish before starting another. Grants cannot inherit
Ordered's majority-only recovery. Zones and Ordered have the same
publication shape here, not two distinct speedups.

Each physical witness records its domain, member, complete manifest,
step and predecessor support in a [local transaction](../../crates/engine/src/roots/authority.rs).
The expected prior sequence is checked under exclusive ownership and
binds the write identity. Same-sequence competing intents cannot both
win. The local Selector removes the externally observable split
*inside that transaction*, not the stages before it. Its underlying
storage work is included. Delete the selector and intact packs cannot
authorize anything. Nine independent selectors with a single five-vote
threshold for all 32 (**Wide**) do not fix this: four visible positives
and one missing can correspond to zero or 32 chosen positions. Even
complete indexes cannot shrink that ambiguity. The model rejects it.

## Crash and visibility tests

The process harness aborts the publisher without destructor cleanup.
The successor receives the enrolled directory, not a target position
or the original command array. The harness removes one entire owner
and witness 8 for Grants, witnesses 6–8 for Ordered and Zones, or no
selector for the local control. It opens the surviving stores without
full repair, computes the possible interval, validates and applies the
upper cut on the surviving owners, and durably seals the decision
before returning a reader. No old vote can be issued on a sealed
handle. An interrupted takeover retains its evidence on disk. This
prototype requires the same loss cover on reentry, not arbitrary
repeated membership change.

Three particularly useful challenges:

1. **Preparation alone.** Kill before any endorsement. No head or
   receipt survives as authority. Losing a second witness outside the
   Grants profile is refused.
2. **Indistinguishable survivors.** Start two isolated copies of the
   same empty enrollment. In one world a witness never marked; in
   the other it marked and was lost. The difference changes whether
   the group through 24 was already chosen. Both survivors can prove
   16 and must allow for 24. Remove the last eight prepared positions
   physically. Abort again after a single recovery seal. In all six
   matched pairs, reentry adopted exactly eight, replayed none, kept
   the first 24 with identical answers, refused position 25 and did
   not apply the unchosen erasure at 32.
3. **Every cut after ACK or reply loss.** In the timed histories the
   1,000 B cells returned receipts and the 500 B cells withheld them.
   This pairs reply treatment with payload size; it does not isolate
   the effect of reply loss. All 32 selected the original tip.
   Each checked the aborted and read-only outcomes, changed intent,
   absent ID, time tie, late effective correction, policy relabelling,
   redaction and stable transaction boundaries. A private child
   forked at the first write, changed a key, reopened and retained
   the original parent cut under the current policy.

The [answer verifier](../../tools/roots-answers.nu) rebuilds the entire
ordered query transcript, including absent results, page boundaries,
fork denial and the changed retry. It checks both recorded hashes
against the recomputed one, not just against each other. Ranking is
case-sensitive token frequency with a key tie-break, not a claim about
general text relevance. A child has one private write. The entire
index for each selected eight-position segment is decoded per owner;
zero replay **does not mean constant-cost open**.

## Measured release result

One release run, rotating authority order. Cross the four rules
with 8 or 32 positions, Full or Tail, and 500 or 1,000 useful value
bytes per position. In every cell three two-key transactions offset
the conflict, read-only decision and erasure that carry no new value.
Count each committed value once on input, not once per replica. The
640 decisions contained 544 write transactions, 32 conflicts, 32
read-only outcomes and 32 erasures. Neither counting every slot as a
useful write nor treating these as 640 separately arriving clients
would be correct.

| Rule | Median stage-to-ACK | Worst | ≤40 ms | Reopen to ready | 32-position median ACK |
|---|---:|---:|---:|---:|---:|
| Ordered | 33.870 ms | 53.410 ms | 4/8 | 22.667–25.695 ms | 51.121 ms |
| Grants | 19.025 ms | 19.636 ms | 8/8 | 27.478–29.611 ms | 19.441 ms |
| Zones | 33.200 ms | 52.140 ms | 4/8 | 21.555–25.555 ms | 48.189 ms |
| Selector | 10.171 ms | 10.886 ms | 8/8 | 6.431–9.268 ms | 10.400 ms |

Stage-to-ACK includes construction, syncing the three packs and
directory, readback and coverage verification, recording authority,
matching applied views and recovering the individual receipts. It
ends at reply readiness for a deliberately discarded reply. Roster
creation, generating the requests, process launch and transport to
the client are not timed. Reopen starts after fault injection and
includes acquiring ownership, opening survivor stores, selecting
the view and sealing takeover. The first subsequent point lookup
took 8–30 µs. It was **warm**: Linux process counters recorded zero
storage `read_bytes` during recovery even though the processes read
59,469–446,872 bytes through read calls. Do not infer cold latency.

At 32 positions, Grants took **60.3–63.2% less time** to reply
than matched Ordered cases. It required one wave of nine writes
instead of four waves of nine. Its witness frame growth was
12,889–13,649 B rather than 51,873–54,730 B. But it needed eight
survivors, not five. In these trials it reopened eight witness
stores versus six, and took longer to recover in every matched
case. One zone loss erased the one-wave advantage. Selector was
faster, but its one directory is indispensable. Do not rank these
as four implementations of the same availability contract.

The independent audit covered 12,096 point answers, 6,048 ranges,
4,032 rankings, 1,232 delivery pages and 704 retry or mismatch
checks in the timed histories alone. The debug comparison passed
12/32 ACK and 32/32 recovery screens, and no ingest screen. Keep
the builds separate. During workspace verification a minority probe
in the earlier protection harness temporarily removed a live donor
under the independent copy worker. The harness now isolates the
proposer's network path instead. That interruption preceded the
first Roots release case. No Roots timing miss was rerolled.

### The price of avoiding replay

The first two columns of bytes below refer to **one** prepared copy;
the last two count bytes read from **both** surviving packs at activation.
They exclude witness I/O and later demand reads.

| Positions × useful B | Full pack | Tail pack | Full activation | Tail activation |
|---|---:|---:|---:|---:|
| 8 × 500 | 10,715 | 5,837 | 9,756 | 11,674 |
| 8 × 1,000 | 17,219 | 10,337 | 13,764 | 20,674 |
| 32 × 500 | 37,845 | 34,443 | 32,724 | 35,288 |
| 32 × 1,000 | 58,873 | 54,964 | 41,780 | 50,330 |

At width 32 Tail saved 6.6–9.0% per copy but read 2,564–8,550
additional bytes at recovery. Full applied faster in 13 of 16
matched pairs overall; Tail reached readiness sooner in nine.
The open and seal waits dominated. The activation step itself took
144–393 µs. These are small, repetitive, ASCII values and literal
JSON index entries, including the padding token. Pack lengths,
stored witness frames, allocated blocks and device writes are
different quantities. In particular a commit can release free
witness pages, so subtracting logical file lengths can report
negative growth. The trace keeps both file lengths and allocation.

### Why a shorter reply still fails

For each cell compare the serial dependency with `0.8 × bytes /
100 MB/s`: **32–256 µs per candidate**. This is the illustrative
[planning screen](origin-015.md#what-would-have-to-be-true), not
an owner-agreed SLO. First charge every wave as executed. Then
replace the join with the earliest required number of recorded
completions. Finally grant free setup, staging, verification, client
work and scheduling: take just the `k`th shortest [backend commit
duration](../../crates/engine/src/commit.rs) per wave, sum across
dependent waves, and divide by that cell's budget. This optimistic
calculation holds the recorded waits fixed. It does not estimate
another device or another protocol.

| Rule | Smallest commit-only multiple of budget | Fastest 32-position commit-only path |
|---|---:|---:|
| Ordered | 163.2× | 39.396 ms |
| Grants | 46.9× | 12.013 ms |
| Zones | 156.5× | 37.506 ms |
| Selector | 14.7× | 3.726 ms |

Each column minimizes separately, not necessarily in the same
cell. These timers include the backend's durability work, not
just a physical flush. The result rules out relying on faster
query code or perfect Full/Tail selection to close the gap. Even
the 32 × 1,000 B verification alone took 428–501 µs with three
concurrent copies. A fast selector would still need independent
staging capacity. Do not train a layout chooser on this evidence.

**Decision:** keep both layouts as controls for recovery work.
Do not tune this publisher or select a production topology. A
different durability path must change the actual nonoverlappable
wait, the set of possible crash cuts, or both. Multi-PB verification,
repair, indefinite history, writable branching under ongoing traffic,
independent machine loss, sustained arrivals and autonomous physical
policy remain [joint obligations](../baseline-multipb.md). This
single-filesystem test qualifies none of them.

## Primary work and controls

Targeted review on 2026-12-13. The mechanisms informed the comparison;
none of their results are measurements of QoreDB.

- [S²MR / AirDB, November 2026 preprint §§3.2–3.3, 5.3.3](https://arxiv.org/abs/2611.01363)
  makes indexed materialization plus bounded replay a stronger
  control than reconstructing all commands. [Rosé, CIDR 2026 §§4.3, 5.3](https://www.vldb.org/cidrdb/papers/2026/p8-zarkadas.pdf)
  separates promotion from performance with a clean serving copy.
  Hence measure reopen, application, sealing and first read separately.
- [QMDB](https://arxiv.org/html/2501.05262v2) and [A BUD You Can
  Count On, 2026 §§3–4](https://arxiv.org/html/2609.11251) motivate
  immutable update groups and checking for intervening changes.
  A proof of membership in the wrong or incomplete index is not
  evidence of correct query coverage.
- [LakeVilla §§4.1, 5.2](https://arxiv.org/html/2504.20768v2) and
  [OceanBase Bacchus §§3–4](https://arxiv.org/html/2602.23571v1)
  motivate separating conditional publication of a manifest from
  consensus on a log and from asynchronous object placement.
  The local conditional transaction here is not a cloud service test.
- [ShieldFS, 2026](https://arxiv.org/abs/2608.19924) separates
  commitment checks from freshness of the trusted registry. This
  experiment assumes no silent rollback of the enrolled roster or
  durable marks. Digests are not signatures or anti-rollback devices.

## Reproduce

In the project environment with core dumps disabled:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-roots.XXXXXX | str trim)
let out = ($w | path join run.log)
let verified = ($w | path join checked)
cargo test --offline --locked -p qoredb --features roots --lib roots:: -- --test-threads=1
^timeout -k 10s 1800s cargo test --offline --locked -p qoredb --features roots --release --test roots o> $out
nu tools/roots-evidence.nu $out $verified
nu tools/roots-controls.nu $out
nu tools/roots-analysis.nu $verified
```

Use `--recorded` on the verifier only for the archived release log.
The model takes the preceding study's verified `packet.json`. The
tests intentionally destroy only directories in disposable fixtures.
No owner export, sealed research holdout or production service is used.
