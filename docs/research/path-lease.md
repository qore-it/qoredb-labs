# Can a stalled reader retain just its active path?

**Yes in this serialized local model.** Immutable path-copied pages, bounded
physical path leases and a page-keyed incremental retire list keep exact
borrowed pages alive while unrelated superseded pages retire. Logical pins and
cursors resolve through the current selector and do not block retirement. A
stalled physical handle can read its acquired path but cannot traverse an
unprotected edge or disclose currently erased or denied content.

[Frozen plan](path-lease-protocol.md) · [Model](../../crates/reference/tests/path_lease.rs) ·
[Common comparison](second-growth-protocol.md)

## Model and schedule

One permanent domain grows from 1 to 65 radix-4 path-copied units holding 195
ordered multi-member records. Each **Record is one transaction** with a unique
request/intent and three members; it is never split into three transactions.
Height changes occur at segment 4 (height 2, revision 5), segment 16 (height 3,
revision 19) and segment 64 (height 4, revision 70). There are 64 appends and 9
repeated unit replacements (segment 0 thrice, segment 1 twice, plus segments 2,
3, 4 and 16) over 73 updates. Pages are immutable files bound to format,
domain, segment, logical and file digests; selector, retired queue, leases,
policy, logical pins and cursor are written as one atomically replaced full
JSON state file.

The earliest logical pin through record 2 and a lagging cursor survive six
reopen checkpoints. Tokens at records 1, 2 and 4 are all inside storage units,
never aligned to physical units. A saved cursor at record 4 (inside the first
added segment, segment 1) is persisted, delivered as one whole three-member
Record, and after a lost ACK is redelivered unchanged across another reopen:
exact request ID `pl-req-0004` and all three members match. The lagging cursor
then resumes one whole Record per call through record 194. That is 194
distinct transactions plus the redelivery; 199 full-record comparisons
include separate controls. Stale and foreign tokens refuse. Three
long-lived physical readers (2, 3 and 4 leased pages at
initial/height-2/height-3 acquisition) and one abandoned lease (5 pages) span
the height changes and replacements.

## Observed counts and controls

| Outcome | Total superseded | Freed before pre-teardown | Still held | Teardown pages |
|---|---:|---:|---:|---:|
| Never collect | 189 | 0 | 189 | 279 |
| Wait for oldest physical reader | 189 | 0 while stalled | 189 deferred | 90 |
| Path lease keyed by pages in use | 189 | 175 | 14 | 90 |

The pre-teardown checkpoint has 25 reachable nodes, 65 units, 90 reachable
pages in 23,894 bytes, 14 leased unreachable pages and 14 retired pending
entries in 104 files (90 + 14). The 14 leased pages are still held at that
checkpoint, so **175 of 189 superseded pages were freed before teardown, not
189**; the remaining 14 are freed at teardown. Teardown leaves 90 files and
90 reachable pages in 23,894 bytes, zero leased/retired/unselected pages.
This pre-teardown state is a sampled checkpoint, not a tracked maximum that
includes in-flight staged files. The independent reachability oracle rejects
gaps, duplicate segment coverage, path aliasing/cycles, digest mismatches,
retired or unselected pages still reachable, unaccounted files and missing
accounted files at both checkpoints.

The rollover paid control would rewrite a flat selector for 145,792 bytes and
all units for 603,105 bytes (748,897 cumulative). This path-copy model wrote
47,167 node bytes and 18,362 unit bytes (65,529 page bytes), with 783,869 bytes
of separate full-state JSON serialization across 247 saves. That serialization
is a full JSON rewrite per save, priced separately and not claimed as an
engine format or incremental metadata saving. Hot updates read only paths
(maximum 30 reads and 5 writes, at most 4 path node pages at height 4), with no
history or directory scan. Pinned views are the opposite kind of work: a
`view_through` is a linear prefix scan of selected segments from record zero
through the pin, not a bounded path lookup. The segment counter includes
cursor work as well as views.

The renewal-003 keyed live-borrow control reproduces the reverse index (12
probes, 8 mutations, peak 4 entries; stalled-first cleanup 1 mutation) against
the frontier alternative (stalled-first cleanup 3 mutations, 3–9 probes across
24 release orders), with duplicate release idempotent in both. Its decision is
kept: keyed live borrows remain the control.

## Checks, counterexamples and bounds

- Interleavings cover update, acquisition, release, duplicate release,
  abandoned lease, lost ACK with whole multi-member Record redelivery,
  interruption before selection (prior selector and unselected cleanup) and
  after selection before retirement (durable retire queue). A raced
  acquisition restarted once at revision 72; a failed selection with a
  corrupted staged unit refused `DigestMismatch` and left the selector intact.
- Admission fills at 6 live borrows and refuses `BorrowBudgetFull`; duplicate
  release is idempotent. Staged files have a checked pending cap of 12; filling
  it refuses `PendingBudgetFull`, cleanup deletes all 12, then retry selects the
  update. No mid-stage crash support is claimed: files written before a journal
  save are not crash-protected.
- At four units, ten staged files leave two slots. Appending the fifth
  needs **three** (unit, leaf and new root). The test refuses before
  creating the unit, then succeeds after cleanup. This guard must budget
  the incoming height. With 12 slots even a drained queue would have
  to grow before the first height-12 update, after `4^11` units.
- Independent child-subtree pages are checked unchanged across mutations:
  segment 4 after replacing segment 0 at height 2, and the separate segment-64
  root subtree after replacing segment 0 at height 4. An unaffected old reader
  in the segment-16 subtree still reads its whole record while another
  subtree's old borrow is erased/denied, and an unaffected neighbor-record
  view remains intact. Policy treats a denied member (`k4b`) or erased record (13) as a
  whole-record release refusal, never a partial member set. Missing selected
  bytes refuse `MissingSelectedFile`, corruption refuses `DigestMismatch`, and
  a stalled handle refuses unprotected edges with `UnleasedEdge`. Removing a
  leased old page demonstrates premature reclamation (`MissingLeasePage`) while
  the lease guard retains it. Copied-path overwrite refuses `AlreadyExists`; a
  pre-existing node path forces a `.1` copy without overwriting unselected
  work.
- **Bounds:** radix 4, 65 units, 195 records, height 4 (three height changes),
  6 live borrows, at most height + 1 = 5 leased pages per reader, 12 pending
  unselected files, bounded retire queue keyed by page path. No timeout or
  clock expiry is used; release is explicit. Growth with history is charged
  separately from per-reader path cost, height, lease concurrency and lagging
  logical readers. Each sweep examines the pending retire set. With
  cleanup after each update the remaining debt is at most the sum
  of the readers' path lengths. Unreleased borrows can eventually
  block new readers; there is no automatic safe expiry.
- **Assumptions and limitations:** single trusted writer serializes selector
  validation, lease registration and retirement; current selector and policy
  are trusted; files and directories are synced and state switches are atomic
  renames. Interruption is modeled at selected boundaries, not a mid-stage
  crash, power-cut, concurrency, media, hardware-timing, qualification,
  promotion or deployment check. Subtrees here are not writable
  application branches. The ordinary engine is unchanged.

The following commands are identical in Nushell and Bash; debug and release
emit one identical compact `QOREDB_PATH_LEASE` line (schema
`qoredb-reference/path-lease/v1`, protocol SHA-256
`131dbf017d5e287704dbec1d3a8e5cf9f94c9ab5e2c9a088bd9a88207142cb08`,
`synthetic:true`, `hardware_timing:false`, `qualification_evidence:false`,
`promotion:false`, `deployment_authorized:false`):

```sh
direnv exec . cargo test --locked --offline -p qoredb-reference --test path_lease -- --nocapture
direnv exec . cargo test --locked --offline -p qoredb-reference --test path_lease --release -- --nocapture
direnv exec . cargo clippy --locked --offline -p qoredb-reference --test path_lease -- -D warnings
```
