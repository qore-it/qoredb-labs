# Catamaran: write one decision to two durable destinations

**Keep the change in publication, not a performance claim.** In all
four raw comparisons Twin used less active writer time (21.6–60.7%
less). In two it also made scheduled p99 worse. None of the four
Twin runs stayed within eight callers. Only one finished the checked
copy in 60 s. All eight generated 100 GB trials recovered, and all
four Twin sources also reconstructed separately before removal.

[Frozen protocol](catamaran-protocol.md) · [Replay](catamaran-replay.md) ·
[Runner](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/catamaran.rs)
· [Panel audit](../../crates/engine/tests/breakwater/mooring/catamaran.rs)

## What became the source of truth?

[Convoy](convoy.md) could not cure the queue by speeding up range
checks. One of its groups needed 228 ms for source work even without
resolution and 225 ms for everything else against 80 ms available.
Here one owner still checks requests in order, using Convoy's inline
resolver over four key ranges. The two designs differ in **what must
be durable before anyone can see the answer**:

* **Serial** uses the ordinary two-phase durable Store plus Basin's
  protected selection. The writer commits first, captures the exact
  changed rows and then syncs, renames, directory-syncs and rereads
  the retained file. It performs 2,560 source operations and 2,048
  additional publications. This is a fresh control, not an old time.
* **Twin** leaves the restored source file immutable and applies
  operations to a [private copy-on-write view](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/catamaran/projection.rs).
  The view supplies current reads inside the owner. It is disposable;
  its backend sync is a no-op and earns **no** durability credit.
  The source is now its base, applied index and pending decision
  window. A separate recovery path has its own base, index and
  window. The publisher writes the same complete decision to both
  paths, waiting for both file syncs and exact readbacks. Only then
  does it release replies and pass the new cut to the auditor.

The replicated unit contains stored row values, not just successful
events or a promise to regenerate them. It includes request bindings,
conflicts, read-only results, consumer state and pending delivery
tokens. The owner checks the prior selection, carries every change
not yet confirmed by both indexes, and binds the new tip to the
existing base and, after the switch, the checked replacement seal.

Both arms [install a group](../../crates/engine/src/backup/stillwater/mooring/archive/group.rs)
per index transaction, validating the whole chain before merging
repeated row keys. The same worker installs Twin's local index and
then its retained index. Only after checking final rows, counts and
cursor does it credit the group. This changes the archive schedule
from Convoy for **both** arms. The owner reserves space for a whole
group before staging it. No ninth outstanding decision is permitted.
The last two records are deliberately left to recovery.

## Switching and interruption

Each [mirrored file](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin/window/banks.rs)
has two 2,105,344 B banks. Both files together reserve 8,421,376 B
of length, not proof of physical allocation. Provisioning syncs
file contents and directory names before work. Generations 0 and 1
carry the same initial selection. Each subsequent write replaces
the older bank with the new window, its serial, the prior envelope
digest and a checksum. The length excludes the stale unused tail.
Only a verified replacement switch can repeat the same decision tip.
There is no per-group rename or directory sync in Twin.

Recovery requires **both** banks in the retained file to be valid,
adjacent and linked; it does not pick the largest surviving record.
It syncs and rechecks the selected bytes before using them. A local
copy alone cannot advance the retained selection. A complete retained
advance without a reply can be recovered as a lost reply. These are
two independently written files, not an atomic filesystem operation
across files, consensus or a choice between equally authoritative logs.

The [child tests](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin/window/banks/tests.rs)
interrupted three boundaries: a four-member group through 12, ACK
and write through 15, and a pending poll through 16. These use
Mooring operations with the new group widths. For each boundary:

| Exit point | Result after removing the source |
|---|---|
| Before both writes or after local copy only | Prior selection |
| Retained copy only, complete before or after its sync | New selection after recovery sync and validation |
| Torn retained header over earlier data | Refusal, no older-bank fallback |
| Both checked before or after reply | New selection |

Across 21 exits there were six old choices, twelve new choices and
three refusals. Recovered replies, feed, original transaction retries
and pending delivery matched. A torn bank can stop availability even
when the older one is intact. Missing, disconnected and damaged
evidence, duplicate publisher, failed write, excess debt and
cross-page projection limits have separate controls.

**Freshness is still trusted.** Restoring one bank's old bytes after
the first publication recreated the complete genesis pair. The live
owner detected the mismatch. Cold inspection of that file alone
returned genesis even though the local copy was at four. If the
source disappears and all other evidence is also consistent with
the old state, checksums cannot expose this rollback. Do not deploy
this as an independently monotonic latest-decision service.

## Same history, eight observations

One new 100,000,000,000 B logical base held 100,000 events at head
25,000. Frames occupied 25,482,952,622 B and the backup payload
26,844,598,272 B. Three of the four generated fields compress well.
The separate auditor verified 99,744,000,000 B in 3,117 pages per
arm before the clock (123.45–146.39 s). The remaining 64 base
transactions were part of live verification.

Use the [same four shapes](convoy-protocol.md#fixed-history-and-schedules)
and 4,096 original due times. The deadline was 65.536 s. Useful
writes count only committed transactions whose protected replies
arrived in time, not polls or rejected offers. The full schedule
had 512 independent, 448 occasionally shared, 512 cross-range and
128 hot successes plus 512 ordinary updates. The 448 conflicts
remain durable outcomes. The offered ceiling of 2,112 writes is
not a saturation measurement.

| Arm | Writer | Load | Active s | Scheduled p99 ms | Peak callers | Timely replies | Credited records | Timely writes | Copy s |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|
| 0 | Serial | Off | 45.373 | 106.7 | 14 | 4,096 | 4,094 | 2,112 | 63.273 |
| 1 | Twin | Off | 28.487 | 396.4 | 44 | 4,085 | 4,079 | 2,109 | 68.937 |
| 2 | Twin | On | 25.433 | 331.8 | 32 | 4,093 | 4,093 | 2,111 | 66.651 |
| 3 | Serial | On | 32.428 | 88.9 | 7 | 4,095 | 4,094 | 2,112 | 56.762 |
| 4 | Serial | On | 47.251 | 380.6 | 32 | 4,095 | 4,094 | 2,112 | 63.822 |
| 5 | Twin | On | 23.927 | 156.7 | 15 | 4,096 | 4,094 | 2,112 | 65.062 |
| 6 | Twin | Off | 16.560 | 257.4 | 28 | 4,096 | 4,094 | 2,112 | 59.566 |
| 7 | Serial | Off | 42.119 | 276.7 | 33 | 4,095 | 4,094 | 2,112 | 61.195 |

Every arm had measured low entry and valid coverage. Arms 2–5
completed 6,653, 7,726, 7,083 and 6,800 competing synced 256 KiB
writes during the window. The lowest eighth had 795 against 256;
off arms credited zero. Offer-window device busy time ranged from
59.4% to 86.6%. Aggregate counters cannot isolate a cause.

The raw active-time savings for pairs 0/1, 3/2, 4/5 and 7/6 were
37.2%, 21.6%, 49.4% and 60.7%. **No pair** had all replies and
folds on time in both arms. Only 6 met the combined transfer,
switch and foreground deadlines. It still exceeded eight callers.
No operating win or claim about more machines follows.

All receivers submitted at least 3,137 MiB by 8.192 s, overlapped
400 incremental syncs with later writes and stayed within 128 MiB
unconfirmed. Arms 1 and 2 needed an extra generation switch after
the last reply. Every arm had zero acknowledged verification debt,
peak lag 64 and maximum audit age below 442 ms. Including late
writes, debt was three in 1, one in 2 and zero elsewhere.

## Cost of a second destination

[Publication evidence](../../crates/engine/tests/breakwater/mooring/catamaran/publication.rs)
checks grouped credits against source times after admission waits
and checks each bank's write, sync and readback intervals against
the release time. The sum below counts both sync calls; the union
counts overlapping time once. These two columns include the extra
end switch when present, whereas active time stops at the last reply.
Overlap measures elapsed intervals, not device parallelism.

| Twin arm | Rounds | Overlapping writes / syncs | Sync sum / union s | Capacity wait s | Blocked offers | Selection writes / prior reads MB |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 2,049 | 8 / 2,048 | 33.958 / 19.657 | 5.023 | 630 | 80.73 / 161.28 |
| 2 | 2,049 | 11 / 2,049 | 35.747 / 19.527 | 1.505 | 212 | 74.91 / 149.76 |
| 5 | 2,048 | 10 / 2,048 | 32.361 / 17.763 | 1.062 | 133 | 72.50 / 144.95 |
| 6 | 2,048 | 7 / 2,048 | 23.079 / 12.956 | 0.379 | 99 | 57.32 / 114.59 |

The store produced about 16.52 MB of captured changes for 1.206 MB
of new logical payload. Serial submitted 25.20–31.30 MB of
selections and spent no time waiting for archive capacity.
Twin wrote two envelopes including all unconfirmed records and
reread both banks on each path. The combined installation worker
occupied 24.86–42.37 s versus 12.30–18.57 s in Serial. That work
overlaps service; do not add it to the reply times. All Twin arms
reached eight unconfirmed positions, not nine.

## Why the caller queue still failed

Replay each group as soon as all its members are due and the
preceding group is done, keeping its observed service. As in
[Convoy](convoy.md#would-free-resolution-suffice), compare each
completion with the ninth arrival counting from that group's
first member. Even with **no scheduling gaps**, the Twin peaks
were 44, 32, 15 and 28. Removing resolution as well left 44, 32,
14 and 28. Serial peaks in arm order 0, 3, 4 and 7 were 14, 7,
32 and 33 with or without resolution.

Post-run diagnosis of the maximum excess in each Twin arm:
walk back to the last group whose full membership was not due
when its predecessor finished in the earliest replay. The offers
identify the first member of the start and end groups. Times are
ms, with resolution included. The pre-source interval is from
group issue to the first source call, including any wait for
index capacity. The sync column is the union of the two bank
sync intervals in each group, summed once per group.

| Arm | Offers | Groups | Available | Active | Pre-source | Bank sync | Excess |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1 | 1,832 → 1,833 | 2 | 144 | 709.915 | 0.043 | 701.681 | 565.915 |
| 2 | 2,992 → 2,993 | 2 | 144 | 524.659 | 0.004 | 520.971 | 380.659 |
| 5 | 369 → 377 | 5 | 208 | 314.644 | 174.281 | 100.826 | 106.644 |
| 6 | 3,310 → 3,317 | 4 | 224 | 535.255 | 0.010 | 524.501 | 311.255 |

**Both constraints matter.** In 1, 2 and 6 the sync intervals
alone exceeded the entire allowance. No group in those intervals
waited for index capacity. In 5 all five groups had to wait. Even
subtracting all 100.826 ms of bank sync there leaves 213.818 ms
of work against 208 ms. Deleting a measured interval is a bound at
unchanged costs, not a prediction for a different schedule.

All four peaks were before final receiver sync. In 1, 2 and 6
the longest paired flush in the interval lasted about 508, 316
and 369 ms respectively, overlapping a periodic receiver sync
for about 508, 271 and 150 ms. This is temporal overlap on one
filesystem. It does not identify which work delayed the other
or show that a different sync cadence would help.

**Decision:** stop changing just the number of foreground syncs
or just the installer. Keep the paired window as a control.
An alternative needs a credible way to bound both the slowest
durable round during a verified copy and the time until both
indexes can admit another group. Keep the copy deadline, final
sync, original offer clock, eight-position limits and cost of
safe recovery through replacement.

## Recovery and limits

In each Twin trial, discard the private projection and verify the
local file's selected tip against the retained choice. Reconstruct
from the immutable local base, local index and two outstanding
records without the retained body. This took 46.75–50.02 s. Then
remove the generated writer and first private archive in **all**
arms. The verified replacement plus selected layers and two pending
records rebuilt each store in 26.26–35.42 s. These times exclude
subsequent reconciliation. The competitor ran during offers, not
these reconstructions.

Every restore matched the protected feed, retries, status and pending
delivery. The independent second walk of loaded Twin arm 2 regenerated
**27,112 transactions, 104,224 events and 100,001,206,313 B**,
with ACK through 27,111 and pending delivery through 27,112.

The 8,163,328 B peak dirty-page charge in each Twin is not a RAM
bound: it excludes the map, cache, working buffers and kernel state.
Without a new base the view can reach the 256 MiB cap. Both applied
indexes grow with distinct changed rows. A fixed-size active window
does not make total reconstruction bounded. These trials exercised
one checked replacement, not indefinite rotation, reclaim, address
rollover or a format transition. No independent storage placement,
initial live enrolment, device failure, power cut or field workload.

## Pins

SHA-256 of the [protocol](catamaran-protocol.md) or compact JSON
following each marker, excluding the newline. The timing assessment
is separate. See [replay](catamaran-replay.md).

| Artifact | SHA-256 |
|---|---|
| Frozen protocol | `80fb49c71c43f1358bff175870874010872d931aeac659c9b18cd0a8e233bc08` |
| QOREDB_CATAMARAN | `6bdf4f70680771a4e143f748748d83dc3c22c8525670296b38d1eecbeb1492ed` |
| QOREDB_CATAMARAN_SCALE | `b06174792b1de60d94e3c9be656c9dd28ef3a370318bf988e8b3e760aff7ec14` |
