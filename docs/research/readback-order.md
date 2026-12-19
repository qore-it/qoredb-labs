# Can a ready cut pass an unrelated readback?

[D060](admit-order.md) admitted a pooled owner for two live volumes, authenticated
donors, immutable inactive banks, the current grant, exact marker, charged cleanup
and full reacquisition. D061 compares **Held** (keep the global read lease through
the peer's full verification), **Pinned** (drop the lease, read privately while still
owning the slot, then recheck authority and dependency identity at selection) and
**Wave** (hold both preparations and publish them together). No ordinary store path
or qualification changes.

[Decision](../architecture.md#d061--pin-a-standby-without-holding-the-global-lease) · [Measurements](../verification.md#standby-readback-isolation--2026-12-19)

## Reproduce

Start with the [D060 admission trial](admit-order.md#reproduce), earlier reports,
pins and executables. The D060 input is complete and **not republished**:
`readback-order` reads its retained report, copies slots (up to 22 files per arm)
into fresh local XFS directories outside the input tree, and writes only fresh
output. It needs the Linux direct-read and block-accounting prerequisites and space
for copies and faults. Commands work in Nushell and Bash; replace placeholders with
retained paths and pins. `ADMIT_DIR` is the D060 observed directory; `ADMIT_SHA256` is its report pin
(retained D060 report `f4c52700d184daa0ac747b74b14afe24ab83152d5f1d2375b6eeaf78fe074417`);
`REPORT_SHA256` is printed by `readback-order`; `SCAN_SHA256` is the scan pin;
`FRESH` is a new output and verification working directory. A fresh run has
different file identities, timings and counters.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example readback-faults
target/release/qoredb-reference readback-order ADMIT_DIR ADMIT_SHA256 FRESH
target/release/qoredb-goals verify-readback --bin target/release/qoredb-reference --work FRESH --sha256 REPORT_SHA256 --admit ADMIT_DIR --admit-bin ADMIT_REFERENCE --retire RETIRE_DIR --retire-bin RETIRE_REFERENCE --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation::sector::volume::fence::overlap
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/readback-faults.rs), prefix
the complete `verify-readback` command above, including the checker path, with
`target/release/examples/readback-faults`. It clones the trial into a disposable
directory, checks **80 refusals** for immutable files, schemas, schedules, timing,
authority, payments, sweeps, incidents and pins, and restores the clean receipt byte for byte.

The [decision note](readback-061.json) binds the [frozen plan](readback-protocol.md)
and this exact receipt. To replay the observation with the original bytes only
(same commands in Nushell and Bash):

```sh
target/release/qoredb-goals record-design --archive ARCHIVE --decision docs/research/readback-061.json --plan docs/research/readback-protocol.md --evidence ORIGINAL_RECEIPT --json
target/release/qoredb-goals designs --archive ARCHIVE --task qoredb.multi-pb --failure-family standby-readback-interference --json
```

## Three arms, trigger and authority

The [reference trial](../../crates/reference/src/sector_order/volume/readback.rs)
signals `Edge::Reading` from [`Holder::observe`](../../crates/engine/src/quorum/indexed/generation/sector/live.rs)
**after** the first 64 KiB block has been read, not before the read starts. The
[checker](../../crates/goals/src/order_check/sector/volume/readback.rs) requires
that first-block completion to precede the first selector start, and measures
triggered service from it to the first usable response, with separate spans to
packed preparation, selector end, cleanup and settlement. Sparse runs Held,
Pinned, Wave; scattered runs Wave, Pinned, Held. Four role rotations run per arm;
Held and Pinned also run one forced fifth handoff, excluded from service samples.
Retained unpaused medians for triggered first response were **6.63 ms** Pinned,
**19.40 ms** Held and **20.66 ms** Wave.

* [Pinned](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/stage.rs)
  checks the layout, arms the watch and opens the staged pack and any
  keys before dropping the lease. Readback checks their contents and
  the root copy. The result is **provisional**. At
  [commit](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/pair.rs),
  the current grant, volume observer, lane identity, files, watch and holders are
  validated before staging the marker and again under the writer lock after the
  reader drain; the next selection comes from the current banks and only the
  fresh grant carries authority. Forced Pinned releases the peer after first
  delivery and before its check, proving that later selection still revalidates.
* Held keeps the verifier's lease through its check; lock acquisition follows
  that check (`Checked < Locked`), and forced Held releases only at drain. Wave
  selects both targets under one marker only after both reads finish.
* The two Pinned histories exercise six incidents each (**12**): `Standby` and
  `Donor` trigger an alarm by creating an extra standby name or
  linking a live donor. The peer becomes `Stale` and retries refuse
  (`Unavailable`/`Stale`); `Revoke` invalidates the held ticket and old grant while
  a rotated grant remains usable; stopping at `Staged` leaves a pending marker
  and the old grant usable, `Published` leaves service unavailable, and `Serving`
  leaves the old grant stale. Exact-cut admission recovers six files, repeats
  zero, refuses the wrong pin and blocked admission, and restores the same answer.

## Payments, pressure and time

Each cut must have exactly one payment, depth increasing, and final `remaining`
zero. Payment pressure is checked exactly: files are 3 for roles 0–2 and 1 for
roles 3–4; bytes equal the workers' `io[1]`; packs equal the displaced old packs;
cleanup phases are `Claimed`, `Released`, one `Unlinked` per file, then `Synced`;
removed files equal cut-retired files; replay is `Stale`; and reclamation reports
`[0, 0]` logical read/write bytes. Timing is separate: selector
read/write bytes are `[8192, 4096]`, each settlement is ordered after the
prior one and by round total, cleanup duration is measured, and the selector span
includes the gap between singleton cuts but excludes preparation before the first
call. Zero reclamation IO is not free unlink, directory sync or metadata service.

## D060-derived optimistic pricing

The [price model](../../crates/goals/src/order_check/mount/price/volume/readback/model.rs)
reads the 960 verified D060 rows in original `dense,n,pb,g,rate,q` order and
evaluates Held, Pinned and Wave plus three barrier screens: **5,760 independent
prices including barrier screens**. It inherits D060 pool, headroom, resource,
required-lane `P`, slot `N=P+4`, clock and baseline floors; no scratch, claim or
lane is added, and an inherited nonfit cannot fit. Each arm uses independent
per-profile maxima, not coincident observations.

* Held and Pinned pay one extra marker,
  `ceil(q*3*4160/2)` B/s (**861,120 B/s** at `q=138`), and book two jobs per pair, so
  live capacity is `floor((N-1)/2)` with one stalled; Wave pays no extra marker
  and has capacity `N-1` (7 versus 14 at anchor `P=11`). The step is
  `max(selector span, cut, 2*peak, ceil(cleanup/2), ceil(packed residence/live capacity))`.
  Packed residence subtracts the smaller of the lead worker duration and
  the time from peer start to first selector entry from the full round.
  This is hypothetical overlap. Selector span starts at the first call,
  excludes earlier preparation, and is separate from settlement through paid
  cleanup. The actual one-preparer reservation (`reservation*q <= 2B`) is reported
  separately and fails on every row, as do `joint_device` and `clock_fit`.
* For `B=800,000,000` ns/s and `s` in 900 and 604800 seconds,
  `H=min(inherited H_s, floor(B*s/(step*g)))` and
  `m=max(inherited floor, ceil(q*s/(2H)), ceil(q*guarded*g/(q*guarded+free-marker)))`;
  if `m<=g`, charge exactly `ceil(q*guarded*(g-m)/m)` B/s and compute residual
  `free-marker-charge`. These are whole-group ceilings, not fractional averages:
  the edge test fits at `H=971` only with `m=64` and zero extra, then fails at
  `H=970`, which demands `m=65`. Retries per million useful use
  `conflict_retry_bytes`; first response at `B/q` is sensitivity only, not a fit gate.
* Coordinated barrier screens are explicitly optimistic: `serial_drain` uses
  `prep + P*settle`, `pipelined_drain` uses `prep + settle + (P-1)*spacing` with
  `spacing=max(selector,2*peak,ceil(cleanup/2))`, and `ideal_hypothetical` fuses
  `P` markers into one selector and ignores cleanup, using
  `H=min(inherited, P*floor(B*s/(cycle*g)))` with the same whole-group rounding.
  At the dense 2 PB, 128-site, 64-volume anchor these cycles are 354,104,390 ns
  (`m=183`), 209,789,200 ns (`m=107`) and 122,794,494 ns (`m=63`, fit); serial and
  pipelined fit **0** rows, while the hypothetical ideal fits the same **73** rows
  as Wave. No fused implementation or sustained calendar is implied.

Across the run **73 of 960** rows pass Wave's optimistic screen (45 sparse, 28 dense,
44 low, 29 high; all 2 PB); no Held or Pinned row passes. The dense anchor has Wave
`m=63` (63 urgent, 62 weekly), extra **8,091,795 B/s** and residual
**10,689,335 B/s**. Pinned meets the interruption screen but fails
the selector span, demanding `m=173`. All results have `qualification:
none`, `sustained_calendar: false`; local timings and counters are not attestations
or deployment authority.

## Scope and related system evidence

Only the **one-preparer** reservation, two generated histories, one private local owner and two volumes are measured.
Independent lanes, donor isolation, distributed ownership, sustained service, power-loss recovery and product
qualification are not established. Trigger speed does not imply throughput; forced handoffs are not service
samples; zero cleanup IO does not price unlink/sync.

* [Kung & Robinson, *On Optimistic Methods for Concurrency Control*](https://www.eecs.harvard.edu/~htk/publication/1981-tods-kung-robinson.pdf)
  §§2, 3.1, 3.3 and 7 describe read-then-validate transactions in private
  workspace: validation rejects conflicts before commit, a bounded retained
  history forces restart when old reads outlive it, and repeated conflicts raise a
  starvation concern. D061 shares only that provisional-read shape: no speculative
  database write or serializability is claimed, and a changed dependency causes a
  `Stale`/`Unavailable` refusal or exact-cut reacquisition rather than rollback.
  The trial measures refusals and bounded recovery, not fairness or starvation
  freedom under repeated conflict.
* [Linux RCU: What is RCU? §6](https://docs.kernel.org/RCU/whatisRCU.html) and
  [RCU Requirements](https://docs.kernel.org/RCU/Design/Requirements/Requirements.html)
  ("Readers Do Not Exclude Updaters", "Updaters Only Wait For Old Readers",
  "Forward Progress") separate publication of a replacement from deferred
  reclamation: readers need not exclude updaters, and updaters wait for pre-existing
  readers before reclaim. Pinned has only a directional contrast: private
  verification does not hold the global lease while a disjoint cut may publish,
  but marker replacement remains serialized and selection revalidates grant,
  observer and exact files; Held is the opposite control where the writer waits for
  the verifier's check. Explicit revocation invalidating cleanup tickets and stale
  reuse is not an RCU grace period. RCU grants no free multi-object atomic cut or
  bounded-progress guarantee for this design, and no sampled trigger or timing
  counter is qualification evidence.

SHA-256: runner `f56da1cb3fc3ec86e78c9c0e75a43eb5136352e90dfd7278c69920eb99e3c5d0`,
report `a675d1b461eaf0a98b0ef51f34c51f4c46efe7f8b250582a35ae02e220a79f2a`,
checker `4962f878abb29fa643860b247ea3a89d16f6348d3b1feba56ffacfe868251ee4`, receipt `e85d3060e7fbad8c5cabdf1492155e8963120f1c261e374376eb6c8639e60d07`.
The `qoredb-reference/readback-order/v1` report is `generated-local`,
qualification `none`, and binds D060 report
`f4c52700d184daa0ac747b74b14afe24ab83152d5f1d2375b6eeaf78fe074417`.
