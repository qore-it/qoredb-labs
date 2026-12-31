# Sluice: does slowing the recovery copy help the writer?

**Both paced runs met the writer and transfer deadlines.** Scheduling
the same 512 protected operations during an unrestricted restore
gave 431 timely replies in one run and 512 in the other. Pacing
gave 512 twice, with scheduled p99 below 9 ms in both. It cost
26.38 and 38.53 extra seconds of transfer time. This is a useful
control on a generated 100 GB history, not a production rate.

[Frozen comparison](sluice-protocol.md) · [Replay](sluice-replay.md)
· [Transfer](../../crates/engine/src/backup/stillwater/mooring/capstan/sluice.rs)
· [Offer clock](../../crates/engine/src/backup/stillwater/mooring/capstan/pace.rs)

## Change only the competing transfer

The two [Capstan](capstan.md) slot runs finished 234 and 512
replies respectively by the deadline. Source time varied by
5.89 seconds and publication by 5.97 seconds. Those observations
did not measure how much was caused by concurrent restore.
Here even the foreground-only control uses the protected writer.
No arm gets to skip durable publication to meet a time target.

Each trial starts with a fresh source restored from one verified
ordinary package. A separate thread restores that **same closed
base**, not a file copy of the active source. The new work is
protected by [paired slots](capstan.md#what-protects-the-previous-reply)
and applied to a separate recovery archive. The test assumes the
earlier package and an exact retained receipt. It does not solve
first-time enrollment of a live store or protect against loss of
the host.

* **Alone:** defer the second restore until the slots run ends and
  the generated primary is gone. It prices the foreground alone,
  without changing durability, but cannot pass the joint test.
* **Full:** start an unrestricted checked restore from the first
  offer. Do not slow the copier in response to the queue.
* **Paced:** start at the same point but space consecutive 1 MiB
  buffer starts by at least 1,953,125 ns. Schedule each from the
  actual preceding start. A slow write earns no credit for a burst.
  At 512 MiB/s the 25 GiB payload alone takes about 50 seconds;
  a cap is not a bandwidth reservation.

Use the original 512 due times, 16 ms apart. All arms issue the
same 192 two-event writes, 127 read-only decisions, 64 conflicts,
65 polls and 64 consumer ACKs. Each successful call pays for the
ordinary operation plus two slot writes, syncs and readbacks. No
more than eight records may await application. Leave the last two
outstanding for recovery. Keep the full 8.192-second scheduling
window free of source deletion, including when all replies are early.

## What counts as progress

The [test-only observer](../../crates/engine/src/backup/io/progress.rs)
records cumulative bytes and monotonic time **after** each successful
`write_all` on the receiver. It does not sample file timestamps.
The same observer runs for every comparison, without a shared clock
lock or a polling thread. It retains one timestamp and length per
buffer for the test, not a proposed production telemetry design.

The first due time starts the foreground and combined clocks. At
each successive 1.024 s boundary, count the first 64, 128, …, 512
scheduled offers still unissued or unanswered. A late start never
moves the next due time. Count only buffer completions at or before
the boundary. The maximum progress gap includes the time to the
first and from the last in-window write. This is page-cache-visible
progress, **not** evidence that those bytes were already durable.

Pass the foreground only if all 512 replies and 510 scheduled
applications finish on time. Pass the combined test only if the
concurrent transfer also submits at least **3 GiB** by the window
end and finishes the full restore within **60 seconds** from first
offer. This includes dispatch, final sync, integrity and metadata
checks, publication and directory sync. Installing newer rows and
the subsequent application audit are separate recovery costs.
Neither a fast catch-up after the deadline nor a foreground-only
success counts as a joint pass.

## All six observations

The release panel retained 100,000,000,000 application bytes
across 25,000 generated four-event transactions. As in
[Breakwater](breakwater.md#what-the-100-gb-means), three of four
fields are repetitive. The frames occupied 25,484,799,381 B.
The common backup payload was 26,844,598,272 B, not 100 GB of
physical data. The new requests added 105,789 logical bytes.

The first three count columns are cumulative **at 8.192 s**.
The maximum is an upper bound on protected but unapplied records,
not the number of waiting callers. Times are local elapsed times.

| Arm | Mode | Issued | Replied | Applied | Max debt | Scheduled p99 (ms) | Issued p99 (ms) |
|---|---|---:|---:|---:|---:|---:|---:|
| 0 | Alone | 512 | 512 | 510 | 2 | 14.774 | 14.633 |
| 1 | Full | 432 | 431 | 431 | 3 | 1,666.015 | 182.658 |
| 2 | Paced | 512 | 512 | 510 | 2 | 8.268 | 7.766 |
| 3 | Paced | 512 | 512 | 510 | 2 | 7.699 | 7.639 |
| 4 | Full | 512 | 512 | 510 | 3 | 78.093 | 72.028 |
| 5 | Alone | 512 | 512 | 510 | 2 | 7.524 | 7.469 |

| Arm | In-window transfer (MiB) | Longest write gap (ms) | Transfer call (s) | Last reply (s) | Joint verdict |
|---|---:|---:|---:|---:|---|
| 0 | 0 | — | 27.169 | 8.186 | Control only |
| 1 | 8,261 | 35.513 | 29.035 | 9.967 | Miss |
| 2 | 4,074 | 5.625 | 55.416 | 8.183 | Pass |
| 3 | 4,076 | 4.903 | 56.679 | 8.181 | Pass |
| 4 | 11,551 | 11.441 | 18.153 | 8.190 | Pass |
| 5 | 0 | — | 24.076 | 8.182 | Control only |

Concurrent restore calls began within 28 µs of the first due
slot. All 512 replies, even the late ones, arrived before the
concurrent transfer returned. The deferred controls started their
copies at 8.502 and 8.216 seconds, respectively. They check
recovery but do not compete with the foreground.

**Prediction check.** Relative to the unrestricted run in each
order, scheduled p99 fell by 99.5% (1 → 2) and 90.1% (4 → 3).
Late replies fell from 81 to zero in the first comparison and
**tied at zero** in the second. Do not claim fewer late replies
in both. Paced writes averaged 497.31 and 497.56 MiB/s during
the offer window, above the 375 MiB/s needed to reach 3 GiB.
The slower paced completion left only **3.32 s** of spare time
out of 60 s, before any post-transfer overlay work.

### Where requests waited

Unanswered offers at the eight 1.024-second boundaries in
arm 1 were `0, 0, 0, 33, 63, 72, 74, 81`. At the deadline 80
had not been issued and one was waiting for a reply. Another 79
archive applications finished after the window. Arm 4 had two
unanswered offers at the sixth boundary and none at the others.
Both controls and both paced runs had zero at all eight samples;
these snapshots cannot exclude a shorter stall between samples.

The elapsed phases below sum across all 512 operations, including
late work. Publication includes the union of concurrent sync
intervals, not their sum. Worker application runs concurrently.
Do not add either of the last two columns to foreground service.

| Arm | Source (s) | Capture (s) | Publication (s) | Total service (s) | Sync inside publication (s) | Worker apply (s) |
|---|---:|---:|---:|---:|---:|---:|
| 0 | 2.306 | 0.022 | 3.373 | 5.703 | 3.335 | 2.765 |
| 1 | 4.599 | 0.027 | 4.311 | 8.938 | 4.265 | 4.968 |
| 2 | 1.057 | 0.020 | 1.834 | 2.911 | 1.797 | 1.343 |
| 3 | 1.044 | 0.021 | 2.082 | 3.147 | 2.046 | 1.324 |
| 4 | 1.750 | 0.023 | 2.095 | 3.870 | 2.053 | 1.779 |
| 5 | 1.026 | 0.019 | 2.018 | 3.063 | 1.985 | 1.331 |

In the first comparison source work fell by 3.54 s and publication
by 2.48 s. In the reversed order those changes were 0.706 and
0.013 s. These are not stable per-operation savings. The two
controls also differed by 2.64 s in total service. All arms used
the same filesystem, without cache or device isolation; this
comparison does not establish the cause of any specific stall.

## What the recovery check establishes

All six trials closed and deleted the generated source before
recovery. All four concurrent transfers still had an incomplete
receiver then. Apparent partial lengths in arms 1–4 were
10,266,607,616, 4,279,238,656, 4,282,384,384 and 12,124,684,288 B.
These are separate from the earlier in-window write counts.
The transfers completed from the protected base. [Jetty](jetty.md)
checks a separate failure where the receiver exits as well.

Every recovery verified the outstanding two records, materialized
1,749 archived key/value pairs, checked the changed feed and exact
decisions and redelivered the original pending token. The worker's
private index file measured 1,740,800 B per arm. Encoded record,
witness and slot headers totaled 2,008,259–2,008,365 B per arm,
not including database-internal writes. Merge and materialization
took 71–169 ms after the copy. The sampled scratch high was
187,937,215,805 B with the previous trials retained. It is not
a bound on physical allocation or a sizing ratio.

The independently selected full audit was arm 2. The [walk](../../crates/engine/tests/breakwater/mooring.rs)
checked all 25,192 business transactions and 100,384 events against
the generator and audit totals, including 100,000,105,789 logical
bytes. The consumer had acknowledged through 25,191 and was owed
25,192. All six comparisons used one base; do not add their sizes.

## Decision

Keep pacing as a candidate for a longer comparison. The measured
write workload lasted just 8.192 seconds; most of the copy ran
after it. There is no evidence yet that a full copy at this rate
will meet the deadline **while arrivals continue throughout**.
The candidate also assumes the earlier base and the correct
latest external selection. It saved a final receipt for the loss
check rather than timing [Quay's](quay.md) extra selection publication
before every reply.

Require continuous arrivals across transfer completion, explicit
selection cost, bounded debt and safe rotation of the previous base.
Keep the two matched controls, all refusal cases and the deadline
for the copy. Do not infer large-scale mixed search, independent
storage survival or 1–10 TB capacity from these results.
