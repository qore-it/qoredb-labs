# Weft: make Keel's index pages share the sync, not the decision

**The same 3,837 changed pages needed 486 index-file syncs rather
than 3,837.** The denser encoding alone did not reduce this count.
The trade is a second slot per live page, scattered writes and
more work sharing the same physical failure. It is not evidence
of an eightfold speedup, a single-sync transaction or a PB fit.

[Plan](weft-protocol.md) · [Replay and pins](weft-replay.md) ·
[Opt-in API](../keel-engine.md#index-storage) · [Original Keel](./keel.md)

## Why this changes the writer

Keel still selects the position, request and branch-state trees
together. The same public transaction and streaming calls use
one of three creation-time layouts:

* **Loose** is v1. An immutable JSON file for every changed page
  survives until superseded, then its name is removed.
* **Compact** keeps that publication protocol, but uses the
  [binary node codec](../../crates/reference/src/next/tree/compact.rs).
  Store exact key/value bytes, little-endian lengths and a full
  32 B digest per child. Derive node fences and counts from its
  ordered entries. Keep the parent's child fences, counts, level,
  revision and expected length. The largest encoded leaf and
  internal node are 65,616 and 66,640 B, before the 36 B envelope.
* **Paired** uses the same codec, capacities, grouping and payload
  protection. A [bank](../../crates/reference/src/next/banks.rs)
  holds one page. Two banks make a pair. The selected parent pin
  chooses exactly one bank. Each extent file holds 128 pairs of
  72 KiB banks. Write the exact bytes of all changes in a touched
  extent, sync that file once, then read back every changed page.
  Sync the index directory on growth. A publication touching
  multiple extents pays for each one.

The extra envelope binds the domain, revision, address and length.
The digest covers the whole framed page. Loose remains the default
and its persisted head and pending journal omit the new fields.
The v2 modes have a distinct selected schema. Nothing imports
v1 files into a different layout or changes the ordinary engine.

### What makes destructive reuse safe here

The current trees only **upsert**. In a
[path copy](../../crates/reference/src/next/tree/update.rs) each
modified node has at least one successor. Give the first one the
opposite bank of the predecessor's pair, and any additional
successors fresh pairs. New root levels also receive fresh pairs.
Untouched children keep the same checked pins. The previous owner
has no borrowed physical reader after the synchronous call returns.
Logical pins and lagging consumers do not own physical pages.

At creation there are zero pairs. On each switch exactly one new
page replaces each retired one and every other new page increments
the watermark. Thus the pair count equals the live node count,
not the lifetime number of writes. There is no live-page bitmap
to reconstruct. This argument fails for merging, physical
truncation or readers that can still dereference a retired address.
Never use this allocator for those operations without another proof.

Double buffering is not new. [Anchor rank](anchor-rank.md) showed
how a stale attempt can become visible by matching a reused number.
Here a number is **never** discovery evidence. Read a slot only by
the exact pin on a checked path. An abandoned revision can be
reused for different inputs without selecting the abandoned bytes.
Unlike [indexed checkpoints](../indexed-checkpoints.md), keeping
one old leaf does not retain every file that ever shared its
generation. Unlike the earlier [fused writer](../fused-publication.md),
this design still has separate payload and control syncs and no
alternate checkpoint authority. Do not transfer that writer's
latency or checkpoint-loss result.

## Switch and recovery

Before staging, check the retired descriptors against the replacement
bank numbers and account for **every** new pair. The
[manifest](../../crates/reference/src/next/banks/manifest.rs)
binds the watermarks, changed count, bytes, retired bytes and a
digest of the sorted changed descriptors. Starting at the three
proposed roots, verify that the staged pages actually reachable
at this revision match that set. Check changed child fences, heights
and counts. Stop at older pins. There cannot be a new child behind
an unchanged parent. No handoff rewrites the entire catalog.

`PENDING` still lists the loose data files to add and retire and
binds the old and new root digests. In Paired mode it includes
the above fixed set of summary fields instead of every index
path. The writer syncs this intent before staging and reads back
the staged payload copies, pages and controls. Only the atomic
`CURRENT` replacement selects new state. Fsync the directory
before reclaiming anything or acknowledging. A failure can mean
unknown outcome, not authority to try a different request.

On reopen, first validate the selected root pages and tip even if
unchanged. Before selection, remove new extents beyond the original
watermark and unselected loose objects. Inactive fragments in old
extents are neither visible nor assumed erased. After selection
verify the new data and reconstruct the changed-page set by walking
the selected new paths before deleting old payloads or `PENDING`.
The journal count and byte limits bound this walk. Reopen checks
neither every cold descendant nor all storage media; deeper
unchanged paths are checked as used. An ambiguous journal, missing
index extent on a required read or wrong digest is a refusal.

The [process matrix](../../crates/reference/src/next/crash.rs)
runs the seven original exits for group publication and movement
in each layout. Paired adds partial bank, first bank written,
pre-force and post-force exits for each operation. A separate
[growth challenge](../../crates/reference/src/next/banks/tests/recovery.rs)
publishes eight decisions containing 2,048 mutations across
an extent boundary. It interrupts at file creation, after staging
and after selection. Tests also damage a changed non-root page,
damage a retained root while moving data, reuse an abandoned
revision for an unrelated move and interrupt metadata-only
consumer creation. A failed recovery must leave the journal
available for recovery, not silently expose the prior head.

## One history and three prices

The [matched trial](../../crates/reference/tests/weft/trial.rs)
used 257 real three-decision groups, 1,028 events, a fork and a
subscriber stopped at position 1. Including the fork, subscription
and ACK there were 260 publications. All three arms made the same
8,823 logical index page reads and retired the same 3,501 old
pages. All read back every written byte. These figures stop before
the four moves and subsequent replay.

| Count during growth | Loose | Compact | Paired |
|---|---:|---:|---:|
| Index file creations | 3,837 | 3,837 | 3 |
| Index file syncs | 3,837 | 3,837 | 486 |
| Directory syncs, all roles | 1,814 | 1,814 | 1,298 |
| Of which index directory | 519 | 519 | 3 |
| Payload file syncs | 514 | 514 | 514 |
| Control file syncs | 521 | 521 | 521 |
| Total counted syncs | 6,686 | 6,686 | 2,819 |

The totals are calls, **not** physical requests, bandwidth or
latency. They include initial root publication but exclude creating
the private directories, role markers and writer lock. At fixed
population a one-page path still pays one index sync on each arm.
The [reuse test](../../crates/reference/tests/weft/reuse.rs) moved
two packs 40 times each with a restart between them. Paired held
seven pairs in one extent. The two loose controls also bounded
live file count, but kept creating and unlinking files.

After growth the tree heights were 3/3/4. Cold open used nine
index page reads and one pack. First and last direct decision
accesses read three index pages and a pack. The last retry needed
six pages plus one pack; a new ID needed three pages and no pack.
Each move wrote three order pages, using two index file syncs
under Paired. Original pins, all 771 exact retries, all 771 changed
intent refusals, 770 remaining transactions, delivery redelivery
and the next position 772 matched. The ordinary engine remains
the separate semantic control for guards and branched histories.

### Where the bytes went

The following are file bytes in the debug comparison on the final
64-bit format. The [unrounded detail](weft-replay.md) is separate
from the stable marker since the store ID differs on each creation.
Readback includes both payload copies, controls and index writes.

| Growth interval | Loose | Compact | Paired |
|---|---:|---:|---:|
| Index bytes written | 13,752,423 | 4,552,904 | 4,552,904 |
| Control bytes written | 1,290,439 | 1,290,889 | 399,938 |
| Index + control B/decision | 19,511 | 7,579 | 6,424 |
| Payload bytes written | 863,906 | 863,906 | 863,906 |
| All readback bytes | 15,906,768 | 6,707,699 | 5,816,748 |
| Index bytes read, excluding readback | 27,762,393 | 9,383,553 | 9,383,553 |
| Cold open, index bytes | 35,407 | 11,526 | 11,526 |
| Last retry, index bytes | 31,869 | 10,225 | 10,225 |
| Absent ID, index bytes | 6,601 | 2,252 | 2,252 |

Those last three rows are separate operations **after** growth.
Relative to Loose, Compact alone reduced index and control writes
by 61.2%. Paired reduced them another 15.2% relative to Compact,
or **67.1%** overall relative to Loose. In the release run those
same totals were 15,044,185, 5,842,737 and 4,951,258 B. The count
of index syncs fell by **87.3%** and total counted syncs by
**57.8%**. Do not attribute the page-size reduction to grouping
or add these percentages together.

**The capacity trade is real.** These are the index files only,
before relocation. Allocation is `st_blocks × 512` on this host,
not the provisioning or repair charge on another filesystem.

| Storage bytes | Loose | Compact | Paired |
|---|---:|---:|---:|
| Selected index contents | 880,314 | 274,562 | 274,562 |
| Apparent file lengths | 880,314 | 274,562 | 56,623,104 |
| Filesystem allocation | 1,744,896 | 1,490,944 | 2,891,776 |

At 336 pairs the active and inactive banks each span 24,772,608 B.
The remaining 7,077,888 B belong to the unused tail of the third
extent. A separate offline accounting pass read 768 slot headers.
309 inactive slots had held pages, with 425,945 B in their most
recent frames. Shorter overwrites can leave additional obsolete
tail bytes. This inventory never participates in lookup or recovery.
The apparent space includes holes. The allocated space is still
**1.94× Compact** and 1.66× Loose. At fixed population the small
Paired arm kept 49,152 allocated bytes through 80 moves, versus
28,672 B in Compact. No limit on power-loss amplification,
filesystem snapshots, metadata CPU or provisioning follows.

**Decision:** retain the checked grouping and keep the Compact
control. Rewriting entire paths is still costly. The conditional
[Selvedge](selvedge-tiers.md) case had room for about 175 additional
B per arrival. Weft's roughly 6.4 kB includes overlapping duties
so these numbers cannot be added, but there is no demonstrated
path from fewer syncs to the 2 PB gate. Change the unit of index
renewal, not just the codec, fanout or force schedule.

## What stopped the first allocation design

The initial allocator used 32-bit **bank** numbers, leaving 31
bits for pairs. Even before counting a single entity, branch,
consumer or feed row, that is too small. For `n` entries in a
16-way tree, let `L₁ = ceil(n/16)` and repeatedly take
`Lᵢ₊₁ = ceil(Lᵢ/16)` through the first root of size one.
`p(n) = Σ Lᵢ` is a lower bound on live pages. Grant full
eight-decision packs. The request and order trees alone require
at least `p(n) + p(ceil(n/8))` pairs.

| Decisions | Minimum pairs, ignoring the state tree |
|---:|---:|
| 28,633,115,200 | 2,147,483,648 |
| 28,633,115,201 | 2,147,483,649 |
| 3,586,439,360,000 (2 PB model) | 268,982,952,011 |
| 17,994,439,360,000 (10 PB model) | 1,349,582,952,011 |

At 180,100 fresh decisions/s the first two rows cap that design
at about **44.16 hours**, even with free state, unlimited storage
and ideal occupancy. This is an exclusion, not an operating limit
achieved by a test run.

The integrated v2 format instead uses a **64-bit bank number**
and a checked 32-bit page byte length in each 68 B child header.
The 36 B envelope has 16 B of domain, 8 B of revision, 8 B of
address and 4 B of length. Keep the extent number wide but take
offsets only within the extent. The allocator refuses the first
new pair after `2^63`; even at that limit a previous pair can
alternate. The [boundary tests](../../crates/reference/src/next/banks/tests.rs)
exercise the final two numbers, refusal and real sparse-file reads
at bank `2^32` and `u64::MAX`, with the low-address store intact.
Those are addressing checks, **not** a database of that size.

The wider address does not pay for files. Even the optimistic
2 PB row would span 39.66 decimal PB of sparse addresses in at
least **2,101,429,313 extents**. That's before the state tree.
One directory, the filesystem and the checked `u64` decision,
revision and sequence counters are all finite. Per-node bounds
are not bounds on total capacity or operator effort.

## Operating boundary

This comparison isolates the cost of changing index paths. Keep
the [Keel limits](./keel.md#growth-and-scope): one trusted writer,
no untrusted mutation or rollback of the store, no physical reader
leases, at most eight new decisions per publication, 16 MiB per
pack, 96 MiB of staging and 16,384 old and new objects together.
The latter two limits apply **before** grouping pages for disk.
Reopening a store does not upgrade the index. A v2 store is not
readable by a v1-only binary. The three modes are disposable Labs
formats with no change to the selected ordinary store.

On the [proposed profiles](../scale-model.md#storage-profiles),
the positioned writes and file and directory syncs need a verified
SSD or EBS filesystem with the right atomic replacement and ordering
properties. NVMe scratch cannot be the sole authority. Immutable
transaction packs remain separate from the mutable index. The trial
uses **files** for the online placement. Never model these random
writes as in-place changes to an S3 or RustFS object. Neither
an object adapter, provider costs, independent custody nor device
power-loss behavior was tested here.

Two banks share a file, controller and failure exposure. Neither
is a repair copy. Reuse also does not scrub old contents. An old
bank or unused byte tail can contain previously selected data.
Deletion is logical only in this profile. No claim about physical
erasure, geographic failover or continuous serving through media
loss follows from the child-process checks.
