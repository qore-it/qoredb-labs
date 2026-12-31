# Keel: one transaction authority across physical generations

**Build on the engine, not just the fixtures.** The new
[Rust API](../keel-engine.md) accepts writes, evaluates guards, records
outcomes and serves replay from its own persistent store. It does
not read decisions computed by another engine. Only the
[comparison test](../../crates/reference/tests/keel_compare.rs)
opens the ordinary `Store`. Both use the same public transaction
types. Neither can open the other's format.

[Protocol](keel-protocol.md) · [Implementation](../../crates/reference/src/next.rs)
· [Growth and costs](../../crates/reference/tests/keel.rs) ·
[Interruption cases](../../crates/reference/src/next/crash.rs) ·
[Reproduce](keel-replay.md)

## One decision, several addresses

1. The [planner](../../crates/reference/src/next/guard.rs) checks the
   caller's declared reads and every write key against one serialized
   branch view. [Earlier writes in a group](../../crates/reference/src/next/transaction.rs)
   participate in later tests. An invalid input cancels the group
   before publication. A valid conflict is an ordered decision.
   A read-only result also consumes a position, not a business sequence.
2. A [pack](../../crates/reference/src/next/packs.rs) holds one through
   eight new decisions. It contains original outcome, conditions,
   intent binding and committed versions, not the refused mutation
   bodies. Two copies are synced and checked. A converted pack must
   reproduce the original logical records before selection.
3. The [catalog](../../crates/reference/src/next/catalog.rs) has
   three [path-copied B+ trees](../../crates/reference/src/next/tree.rs).
   One maps the **first logical position** of each pack to its
   physical copies. Another maps exact `(branch, request ID)` to
   position. The third holds branch ancestry, feed and version
   positions and consumer progress. The selected root checks
   counts including nonwrites and branch metadata. A missing
   required child or invalid link is not an empty range.
4. Branch pins follow their parent only through the fork. A
   cursor follows domain and decision position, not a physical
   path. Moving one pack changes only the order path. Reader
   results own their bytes; `&mut Engine` access and an exclusive
   OS lock keep physical users out of the retirement interval.
   This avoids a stalled subscriber retaining old files. It does
   **not** solve physical borrowing by concurrent readers.

These are familiar techniques, including [shadow paging and
persistent directories](anchor-rank.md#separate-three-numbers).
The question was whether the **same** durable publication could
replace [Rollover](rollover.md)'s retry scan, [Needle](needle.md)'s
in-process authority and [Path Lease](path-lease.md)'s full state
save. Unlike [Twine](twine.md), a lookup may pay for several
index pages. Exact sorted entries replace chains of routing rules.
No fixed-size predicate or constant number of reads is assumed.

## What survived

The [control workload](../../crates/reference/tests/keel_compare/workload.rs)
compared live submissions, all six condition types with both
passing and failing instances, stale write detection, conflicts,
nonwrites, fork at an earlier cut, equal IDs in two branches, late
events, multiple members, tombstones and restores. It checked
versions including predecessor and prior-live identity, feeds,
outcomes, old pins and changed intents again after reopen. These
are declared guarded transactions, not a proof of arbitrary
interactive or distributed serializability.

The [growing history](../../crates/reference/tests/keel.rs) made
771 commits with 1,028 events in 257 three-decision packs. A
subscriber acknowledged position one inside the first pack.
Four moves changed placement or encoding, three of them on that
first pack. The engine was closed and reopened after each move.
The two encodings are a JSON array and a tagged stream of
length-delimited JSON records. No format conversion changes a
business ID. The original main and fork pins still read the same
two transactions, a lost delivery was redelivered, and a serialized
cursor replayed **770 remaining transactions in 76 pages**.
All 771 original retries returned their decisions; 771 changed
intents failed. A new write after the moves took position 772.

| Observed at 257 packs | Work |
|---|---|
| Heights: position / request / branch state | 3 / 3 / 4, each starting at 1 |
| Clean open, including validation of the tip | 9 index pages and 1 pack |
| Last main retry | 6 index pages and 1 pack, zero writes |
| Fresh main ID miss | No pack read |
| Each move | 3 order pages written, 3 old pages and 2 old copies retired |
| Live index pages | 336 after growth and after each move |

[Rollover](rollover.md#finite-limits-and-scope)'s last-ID search
read all 257 segments. This is a change in the dependency, not a
timing ratio: the two workloads and stored bytes are different.
[Boundary checks](../../crates/reference/tests/keel/boundaries.rs)
also withheld both copies of an earlier pack. An unrelated later
retry worked; the request depending on the missing body failed.
Clean open is **not** a full audit. Verification of a pack checks
both copies and the corresponding indexes.

### Publication and process loss

The [journal](../../crates/reference/src/next/journal.rs) binds the
old and proposed root digests to nonoverlapping added and retired
object sets. Persist this intent first. Sync the new files and their
directories, verify readback, replace `CURRENT`, sync its directory,
then retire the old objects and remove `PENDING`. A selected
interrupted switch must verify its staged objects before retirement.
A pre-switch recovery removes only staging. Recovery never picks a
generation by scanning directory names. Unknown publication status
fences the handle. Reopen and retry the same intent.

Fourteen child-process exits covered both an eight-decision
publication and relocation: journal ready, first object, staged,
just renamed, selection synced, partial retirement and before reply.
Each restored exactly the old or new state selected by `CURRENT`.
Four more exits followed by damage to the root, journal, selected
pack or index caused refusal with prior files retained. Restoring
the test bytes allowed recovery. A separate clean-state trial
repaired from either surviving copy. These are actual process exits,
not experiments cutting power or losing a host.

## The cost is not yet competitive evidence

On eight identical independent inputs submitted to two fresh Keel
stores, serial versus grouped publication used **8 vs 1** switches,
**16 vs 2** data copy writes and **26 vs 5** index page writes.
It did not remove the per-decision checks. This is not a comparison
of Keel latency with ordinary `Store` or an eightfold speedup.

In the first debug growth run, including one fork, subscription and
initial ACK, the engine wrote 13,755,336 index bytes and 1,290,439
control bytes, about **19,515 metadata B/decision** before readback.
It read 27,764,979 index bytes. It wrote 863,906 bytes of data copies
and read back 15,909,681 bytes in total. These are application file
bytes excluding filesystem metadata, directory operations, file
creation markers and allocator work. Digits of random IDs and
lengths vary across runs. Operation counts, not those variable byte
totals, are pinned.

For perspective, [Selvedge](selvedge-tiers.md) had only about
175 B per arrival of **additional** room on its conditional
first-week budget. Its hypothetical directory and Keel's measured
paths overlap in duties: do not add their bills or extrapolate
from small files to PB throughput. There is no evidence this
implementation can meet the shared gate. Keep the correctness
path and reject a file per copied node as a scaling assumption.

## Growth and scope

* State grows with positions, exact names, versions, branches and
  consumers; no in-memory historical directory or persistent
  redirection list. Tree pages have 16 rows or children, height
  at most 64, 2,048-byte keys and values and a 2 MiB encoded cap.
  Growth splits local paths; a reader checks page digests, fences,
  counts and ordering on those it uses. A large or sparse query
  may need many paths. Range enumeration considers candidate keys
  from each ancestor, including ones newer than the snapshot.
* Pack cap 16 MiB, 32 MiB reply budget, 256 results, ancestry
  depth 16, at most 1,024 guard-range candidates and 64 MiB of
  selected guard versions per transaction. A switch stages at most
  96 MiB and names up to 16,384 old and new files combined. Each
  control file is limited to 16 MiB. These are not RAM, syscall
  or time bounds. Checked `u64` counters still require an eventual
  representation transition; the engine refuses overflow.
* A single trusted Linux owner controls all roles. Only generated
  data is authorized. The two copies are not independent votes;
  the selected root and index remain single-authority dependencies.
  No protection against a malicious rewrite or rollback of the
  whole store. Cold mount checks role markers, not every byte.
  Interrupted repair with damaged new evidence refuses. A delete
  records a tombstone, not irreversible physical erasure.
* The local directories permit separate mounts. Synchronous hot
  authority and copies would require independently verified SSD or
  EBS service; disposable NVMe cannot be the sole evidence. `Online`
  is a file placement, **not** S3 or RustFS. A real object adapter
  needs its own creation, visibility, proof, retention, retirement,
  failure and request-cost tests. There is no provider action.
* The ordinary engine remains the baseline for the rest of G01–G09.
  Keel has recorded-cut reads, not an effective-time selector,
  ranked search, autonomous optimization, independent multi-site
  recovery, field authorization or qualification. It changes no
  ordinary engine format, source selection or production interface.
