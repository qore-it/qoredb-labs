# Fairway: keep the writer active across a paid backup change

Labs `098a0757`. Keep one trusted Linux owner, the
[Breakwater generator](breakwater-replay.md) and the same six
[Sluice](sluice-protocol.md) modes. One new 100 GB logical history,
450 GB scratch cap, 512 GB reserve, at least 1 TB free initially.
Two Labs build jobs total, one per parallel study. The small
[Lockgate](lockgate-protocol.md) controls have a separate 256 MiB
temporary allowance. No competing planned builds or other trials
during timing. No live service, network, customer data or release change.

## Why this test

The two paced controls used 5.69 and 6.15 ms of service per offer.
At 16 ms spacing that leaves about 9.85 ms in the slower case,
or 8.25 ms if we want 10% service reserve. An extra file sync and
directory sync might fit, but they serialize after the pair. At
512 MiB/s the earlier 26.84 GB package alone takes at least 50 s.
The slower checked transfer left 3.32 s in 60. Neither margin is
evidence under a full window of dirty writes. A second sequential
full transfer at the same pace cannot fit.

As in an incremental checkpoint, split the archive at a known
decision, not an event head. Copy the closed first layer separately;
keep folding later records into a fresh index starting at that exact
cursor. The new logical base consists of the verified original payload
at a new location and that independently checked sealed layer. The
suffix and slots remain shared. This avoids rewriting the other
26.84 GB to include the first half. Charge copying and retaining the
layer, publication and eventual materialization. A single switch
does not bound an indefinite stack of layers or provide live enrollment.

## Fixed comparison

* Run **Alone, Full, Paced, Paced, Full, Alone**. Use one previously
  protected base; restore a fresh source each time. Keep the paired
  slots, 256 KiB record cap and 512 MiB/s paced schedule. Start each
  concurrent checked restore at the first due time. Alone defers
  that restore until after the foreground window; no joint pass.
* Offer 4,096 operations every 16 ms through 65.536 s, same mixed
  guarded decisions, polls, ACKs and terminal pending token as
  [Mooring](mooring.md). No planned shutdown, rescheduling or dropped
  work. Allow the publisher to wait for space **before** issuing
  when eight records are outstanding. Never admit a ninth. Apply
  4,094 and deliberately leave two protected. Report waiting,
  scheduled and issued latencies, source, pair and selection costs,
  outstanding callers at each due time and eight 8.192 s checkpoints.
* After every checked pair and **before** reply, sync a new file
  selecting the exact tip and generation, rename, sync its directory
  and check the bytes. Use a separate trusted path, not independent
  hardware. At 2,048 folds seal the old index. Select the replacement
  at the first available publication after both checked copies are
  ready. If late or deferred, pay for a final explicit switch and
  report the miss. Never promote a partial. Keep the old input until
  the switch. One active writer; no old readers in this timed panel.
* Remove the generated writer and first archive, then recover from
  only the selected replacement, suffix index and paired slots.
  Check selection, sealed bytes and cursor linkage, retry registry,
  original feed, consumer checkpoint, redelivery and exact outcomes.
  Preselect arm 2 for independent regeneration and full audit,
  even if slow. Exercise the paths first in both profiles, including
  stale or damaged dependencies, visibility ordering and pagination.

## Decision

Predict both paced arms deliver all 4,096 replies and 4,094 folds
by 65.536 s, submit at least 3 GiB by **8.192 s**, complete the
verified transfer by **60 s** from the first offer, and publish
the replacement before the last offer is due, followed by a later
protected reply. Require all these conditions on each concurrent arm
for a joint pass. Count the selection in latency. Separately require
at most eight waiting or in-flight callers including each new arrival
and at least 10% unused foreground service budget to claim headroom.
Measure materialization and recovery separately from transfer.
Do not credit deferred copy or idle time after the last offer.
Retain misses, do not retune, and stop on a protection, integrity or
coverage failure. If service or reserve fails, distinguish selection
pressure from copy-specific misses before choosing another architecture.

Emit `QOREDB_FAIRWAY` identically in debug and release and
`QOREDB_FAIRWAY_SCALE` after the release audit. Hash the compact JSON
without the prefix or newline. Include `protocol_sha256`, `synthetic:true`
and false `hardware_timing`, `promotion`, `qualification_evidence`
and `deployment_authorized`. Separate variable times, payloads and
decisions. No 1–10 TB extrapolation or independent storage guarantee.
