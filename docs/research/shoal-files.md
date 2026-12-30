# Shoal file boundary: unordered shard pages and checked local labels

**Local file trial only.** This is the [shoal protocol](shoal-protocol.md)
local publication boundary, not the price model or a protected store.
Protocol SHA-256: `bb4b21296f33f55ab01a69a40cd5bc6725294f7f8ffae83b722376fdc4a3ed36`.
Marker `QOREDB_SHOAL`, schema `qoredb-reference/shoal/v1`; synthetic is
true and timing, qualification, promotion and deployment flags are false.
[Cost comparison](shoal.md) · [Replay](shoal-replay.md).

## Fixed fixture and actual files

[crates/reference/tests/shoal.rs](../../crates/reference/tests/shoal.rs)
uses the reopened 52-decision fixture (8 non-writes, 16 request IDs shared
across main and side) and adds 55 real committed outcomes selected for one
hot shard. The ordinary store checked 107 exact retries and refused 107
changed intents.

* **Scoped name:** 16 B, with the branch scope in byte 0 and the seven-byte
  fixture ID at zero-based offsets 9–15. Four fixed identity shard homes use SHA-256
  name bits. Pages hold an unordered set of up to 21 `(16 B name, 8 B
  ordinal)` entries in 512 B; no sorted leaf or low-key routing exists.
* **Capsules:** 104 B fixed append at `(position-1)*104`; existing sector
  seals are checked before extending a partial sector. No capsule file is
  read on a miss.
* **Front:** at most 8 accepted capsules live in the root until a shard
  flush. The root also persists every shard page descriptor, one packed
  three-cell label map per shard, the front capsules and 32 B capsule-sector
  seals. Each map is built on members with packed **local page numbers**,
  not the eight-byte decision ordinals. A single page needs zero label
  bits but still carries a 20 B header. Nonmembers get an in-range page
  candidate and fail the full-name page check.
* **Publication:** fresh page files append at the next unused shard page
  index. Only the changed shard's last page is replaced; earlier pages and
  all untouched shard descriptors stay identical. A successful source
  selection uses a two-home staged root rename under a trusted local gate.
  [Transition validation](../../crates/reference/tests/shoal/install.rs)
  re-reads the prior and proposed pages of each changed shard, verifies
  the entire membership delta against the front and checks every member
  label. Untouched descriptors and capsule seals must match. An independent
  full audit uses ordered input only in the tests, **not** in the writer
  or lookup. Even a lost-ACK retry goes through the selected front or index.
  The trusted log supplies ordered decisions; this mechanism does not
  authorize them. The eight front entries are already covered and do not
  provide eight extra unresolved votes.

## Actual-file result

Starting from an empty root (88 B), 51 decisions were admitted and flushed
under the 8-name front, then reopened. Main `rq/0036` was a miss and side
`rq/0036` a hit. Read-only main decision 52 entered the bounded front: its
front hit read 0 page and 0 capsule sectors, while the old miss, old hit
and old root were refused. The flushed cold hit then read one page and its
capsule. Repeated batches put 55 further arrivals on shard 0, growing it to
four pages across three page-count increases. Once the first hot page
filled, its descriptor and bytes stayed fixed. The three unaffected
shards did not change during the hot additions. A blocked staging file
interrupted publication after a capsule write. The old root still opened
without exposing the unselected suffix. Failed publication,
retried append, lost ACK (no write), full-front refusal, ninth-position
refusal, staged abandonment and old-owner publication all behaved as
specified.

Cold reopen read 1,147 B and no page or capsule. All 107 hits read 107 page
sectors and 127 capsule sectors (20 two-sector capsule reads). All 107
modified intent bindings refused. Of 76 fresh
absent probes (38 names on both branches), 76 page sectors and **zero**
capsule sectors were read. A held-reader page removal, corrupt capsule,
corrupt page, missing page, truncated capsule file, validly resealed
omission, resealed wrong local label, off-path descriptor change, stale
cut and revocation/regrant all failed closed. Two staged flushes were
also challenged with a rebuilt but wrong label map, an altered seal
and a re-sealed ordinal substitution before selecting the correct
result. The earliest outcome survived removal of one root home.

| Work item | Count / bytes |
|---|---:|
| Capsules / capsules file / root seals for them | 107 / 11,128 B / 704 B |
| Live pages / live page bytes / remaining page file bytes | 7 / 3,584 B / 3,584 B |
| Page write sectors / calls; retired / abandoned pages | 36 / 36; 27 / 2 |
| Capsule writes / calls; capsule write bytes | 108 / 108; 11,232 B |
| Shard label rebuilds / rebuild page reads | 34 / 38 |
| Home root write and readback (each) | 264,070 B |
| Cold startup bytes / final root / sum of shard maps | 1,147 / 1,147 / 103 B |
| Capsule verification / partial-sector input / startup reads | 37,592 / 26,360 / 8,529 B |
| Flush validation / checked withdrawal reads | 48,128 / 14,848 B |
| Allocation counter reads / writes | 144 / 144 B |
| Separate final replay audit | 7 pages and 11,128 B of capsules |

The 36 writes include failed and superseded work. Cleanup checked the
selected root, verified that the page was no longer addressed and read
back its digest before unlinking and syncing its directory. Attempting
to clean a selected page refused. Readers copy the result and close
their files before returning a pending answer, then recheck selection,
permission and the touched files at release. Counters exclude the
ordinary Store, fixture preparation, filesystem metadata and test-only
corruption and restoration. The dedicated fault suite and final audit
have separate meters. The main meter includes interrupted and rejected
operations.

## Limits and omitted costs

One host, generated data, one trusted serial publisher, trusted local
two-home gate and simulated faults only. Refusal is not availability; no
power-loss, election, distributed fence, physical loss, throughput or
qualification claim follows. Label run counts are `u8` (at most 255 pages
per shard), the reused map limits cells to 2^24 and construction to 4,096
seed attempts, and page indices are `u32`. Root page descriptors, maps,
front capsules and capsule seals grow with history; full-shard label rebuild
reads every page of the changed shard. Each root publication still
serializes **all** its metadata; this is a scaling failure, not a
production strategy. Each shard has a separately synced counter to
avoid a directory scan or reuse of abandoned names. Counter rollback,
crashes during allocation or unlink, independent writers and recovery
of cleanup work outside the tested cuts are not covered.
This test does not measure a storage device, independent failure domain or
the joint 2/10 PB budget.
