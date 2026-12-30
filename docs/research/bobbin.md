# Bobbin: a local switch between two lookup orders

[Protocol](bobbin-protocol.md) · [Codec](../../crates/reference/tests/bobbin/codec.rs) ·
[Root](../../crates/reference/tests/bobbin/root.rs) ·
[Store](../../crates/reference/tests/bobbin/store.rs) ·
[API](../../crates/reference/tests/bobbin/api.rs) ·
[Install](../../crates/reference/tests/bobbin/install.rs) ·
[Audit](../../crates/reference/tests/bobbin/audit.rs) ·
[Checks](../../crates/reference/tests/bobbin/checks.rs) ·
[Trial](../../crates/reference/tests/bobbin.rs) · [Replay](bobbin-replay.md).

**One region can change without opening its neighbors.** The last
append and flush succeeded while region 1's descriptor was physically
unavailable. Its own lookup refused; restoring that file recovered the
answer without changing the selected root. For region 0 the compiler
read all three old pages and checked 64 labels. The append wrote
2,560 blob bytes and the flush 1,747. Flush verification alone read
13,060 B. Bounding the number of owners did not bound work independently
of the size of a changed owner. [Toll](toll.md) tests that distinction.

## How one name survives in both orders

The [Shoal](shoal-files.md) log still supplies the authorized decision.
Here the 16 B scoped name and its eight-byte ordinal live in a stable
membership slot. Instead of repeating them in an ordered capsule, store
an eight-byte `(region, slot)` handle and the 80 B of remaining fields.
An append reserves the next local slot including earlier pending decisions.
The tape position is implicit. After flush, a name lookup must resolve to
the page named by its region's flat XOR map and the exact name in that
page. The tape at that ordinal must name the **same** slot. For replay,
start with the ordinal, follow its handle and check the stored ordinal,
scope and forward route. Neither direction uses the other as an oracle.
Only an authenticated vacant path or an exact negative with checked
front can exclude membership; a missing selected file never does.

Each switch checks the changed paths against the selected predecessor
and keeps every sibling link identical. Tape append cannot change the
identity root. On flush, read back the front's capsules and rebuild
each changed region from its selected old pages and those additions.
Relocation must preserve all slot bytes and the tape root. The
[retirement check](../../crates/reference/tests/bobbin/plan.rs) walks
just the affected paths. It requires the removed file set to equal
old touched files plus issued allocations minus new touched files.
Abandonment requires a matching outstanding allocation record, not
an arbitrary list of files. Superseded files still in use wait for
release; failed unlink stays pending and blocks new staging.

## Files and recorded work

The trial uses real files in a temporary directory: immutable blobs
for path nodes, region descriptors, 512 B unordered 21-slot pages and
512 B tape sectors (dense: 9,416 B in 19 sectors, 17 straddles), plus two home
slots per home and a trusted local selector. A 136 B selected root
binds the two domain/branch IDs, coverage/through, at most eight front
entries and two path references (identity height 2, tape
height 4). The bounded maximum root is 968 B. Region descriptors hold
page seals and a flat three-cell label map; the four regions held
`[64, 12, 17, 14]` members in `[4, 1, 1, 1]` pages with `43/20/20/20`
map bytes. Pages and path nodes are append-only immutable; rewritten
last pages, descriptors and path nodes are retired only after fenced
readers release them.

The first cold hit read nine blobs: six path nodes, one region leaf,
one page and one tape sector. A straddle adds another four-node path
and sector; position 52 in the front read just the tape path and
sector. The 76 fresh misses read no tape sector. Opening a reader
read just the 136 B selected root. Writer reopen also needs the
allocator counter. Final audits and the directory census are separate
from admission and reader startup.

| Service work, including interrupted attempts | Counts / bytes |
|---|---:|
| Immutable blob writes and readback | 807 / 396,446 B each way |
| Of which path writes | 588 / 301,056 B |
| Builder and service reads / separate validation reads | 1,103,669 / 2,446,468 B |
| Home slot writes / readback | 129,448 / 129,448 B |
| Retired / abandoned blobs | 733 / 33 |
| Retired / abandoned blob bytes | 362,184 / 14,867 B |
| Peak / final active plus staged blob bytes | 23,453 / 19,395 B |

The meter tracks coexistence by allocation and release, not a service
directory walk. All 41 remaining files were reachable; none were
awaiting release. The abandoned home slot (136 B) is separate. Peaks
exclude the two root slots and possible staging file per home, file
system metadata, counters, memory and test fault injection. The
additional fault suite generated 21 blobs / 9,548 B and 48,648 B of
validation reads. These are file counts, not latency or hardware
measurements. The [price model](recompose.md) deliberately grants
denser membership, cheaper publication and fewer metadata reads.

## Checks that passed

* 107 decisions, 17 flushes, three relocations, **7,129** live
  two-direction rechecks across the switches, 107 forward/reverse
  replays after final publish and again after cold reopen, 76 exact
  negatives and 107 changed-intent refusals. All 104 B, 96 B and 88 B
  controls reconstructed from the fixture; all tape capsules matched
  their assigned stable `(region, slot)` handles.
* Affected-region checks recomputed expected pages and map from the
  old selected region and front alone; no oracle entered installation.
  An untouched region's leaf file was removed for a successful update,
  its lookup refused `miss-blob`, and restoring it restored the hit.
* Refused: front full and ninth admission, region/ordinal/tape
  overflow, denied policy, stale in-flight answers, changed intent,
  missing path bytes at genesis, lost region/page/tape evidence, corrupted
  seals, old/new sealed path tampering, resealed omission, ordinal
  swap, map misdirection, wrong page pointer, sibling path change and
  handle redirect. Resealed candidates used fresh digests. Losing
  only the second sector of decision six blocked both directions.
  Missing front evidence blocked retry and flush. Forged retirement
  and abandonment of already published files were rejected.
* A read-only decision at position 52 invalidated the old miss and
  hit; exact front and post-flush retries wrote nothing. An old reader
  fenced before release kept superseded tape files until its explicit
  release. Relocation preserved logical slots and the tape root link
  while old files stayed leased; interrupted staging, abandoned plans
  and lost-home publication cleaned unselected files. Both homes held
  inactive slots before selector activation; the interrupted switch
  restaged and rechecked the candidate. The surviving home still
  served reads after the other was lost.

## Limits

The trusted serial selector, allocation ownership and borrows are
in-process. The cold reader retains the trusted selector, not the
builder. This is not recovery after loss of that authority, power
failure, concurrent writers or erasure. Four regions, 64 members each,
four pages per region, 256 total positions, eight front entries, two
staged attempts and eight readers. The next targeted region-0 append
refused **before** allocation. Stalled readers require explicit release.
The 16 B fixture names embed a branch and seven printable bytes. The
file format uses two u32 handle fields and u32 file numbers; neither
identity width nor path height expands automatically. Static map
construction can refuse. No qualification or production change.
