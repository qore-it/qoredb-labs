# Write-path decision: change the publication architecture

**Pivot, not another payload-only trial.** At one offer every 8 ms
(125 decisions/s), the [shared-journal candidate](journal-bundle.md#observed-result)
verified the same receipts and improved service, but ACK p99 was **684–730 ms**
against a **40 ms** work budget. That is 17–18× the target. Serialized commit
work plus foreground rotation took **13.13–13.49 ms per decision** before
driver overhead: about 74–76 decisions/s. Reaching the arrival rate alone
needs roughly a 40% reduction in occupied writer time; matching the
arrival rate without slack is not a tail-latency strategy.

## What local tuning can buy

Replay the verified bundle traces with the same deterministic arrivals,
pair membership and rotation positions. A pair starts when both offers
are due and the writer is free. Use each recorded service and rotation
duration except for the stated subtraction or replacement. Ignore
scheduler and driver gaps. The unchanged model is within about 1.2 ms
of measured p99 in all three runs. The counterfactuals assume that
unchanged-stage durations stay fixed; they are planning scenarios,
not measurements of a new writer.

| Trace scenario | Serial work / ACK | Modeled ACK p99 |
|---|---:|---:|
| No change, ideal scheduling | 13.13–13.49 ms | 683–729 ms |
| Remove 75% of payload sync time only | 9.05–9.32 ms | 161–193 ms |
| Remove all foreground rotation only | 9.77–10.06 ms | 248–289 ms |
| Remove all payload sync time only | 7.69–7.93 ms | 26–33 ms |
| Replace payload, journal and tip sync time with 6 ms per pair | 6.91–7.03 ms | 22–24 ms |

The 75% scenario approximates taking four payload-file and four
payload-directory syncs per pair down to one of each, without charging
extra work for packing. Even that favorable assumption cannot keep up.
At unchanged rotation and other service costs, the model needs
**95–99%** payload sync savings to meet both the 40 ms tail and strict
rate bounds, depending on the trace. Zero payload sync time is a
ceiling, not a durable implementation or a route with 10% headroom.

For the architecture screen, reserve **10% of the arrival interval**
for headroom (at most 7.2 ms of modeled serial work per ACK). The
tightest trace leaves about 6.35 ms per pair after subtracting the
remaining non-sync work and rotation from that budget. Round down
to 6 ms for the **complete replacement publication per pair**: charge any
required witness I/O and any work added by the redesign. It describes
a cost envelope to test, not a finding that the envelope is achievable
or that 40 ms has been met. The two existing journal and tip sync
stages already total 7.56–7.81 ms per pair, so carrying both over
unchanged would spend more than the proposed envelope before payload I/O.

## Change what must serialize

**First candidate:** make a bounded commit unit the durable authority.
It carries the payload frames, ordered decisions and retry receipts,
with one publication boundary before ACK. Avoid separate foreground
payload, journal and tip barriers; catalog/checkpoint state is a bounded
recovery base, not a second per-pair authority. Start with a
checkpoint-registered log lane and a separately checkable tip witness
in its sync domain. Do not infer the durable head from the longest
valid prefix alone. Keep the current foreground rotation in the first
probe. Moving it off the ACK path is a separate structural option and
must not let the older-anchor tail grow.

Bounding replay does not bound retained payload. Covered frames still
need a verified immutable home after a log segment stops being needed
for replay. Keep them addressable or relocate them behind a catalog
switch; reclaim only after the required fallback and pinned cuts can
still read them.

**Alternative if combining authority fails:** overlap durable staging
and checkpoint construction with ordered publication. Charge the
sequencer, bounded in-flight work, and the actual bottleneck under
overlap. Do not assume syncs on the same device scale independently.
Reject the option if it still serializes the measured critical path or
cannot keep the older checkpoint current enough. With two generations
four decisions apart, the current rotation trigger can already be
eight decisions beyond the older cut. Moving that copy to a thread
doesn't create replay slots; preparation has to start earlier or
change how checkpoints are built. Neither branch requires larger
batches or relaxed consistency.

## Smallest topology proof

Use two storage units and pairs of two, with the one-file engine as
the logical oracle. Keep the public transaction, retry, feed and
pinned-read semantics. Freeze a recovery window no larger than eight
logical decisions from the older checkpoint, regardless of object
count. Prove it across more than one checkpoint replacement.

1. Abort with incomplete staged work, then after the pair's durable
   publication but before ACK. Recover the old or new whole prefix
   as appropriate, including with the newest checkpoint removed.
   Check cross-unit atomicity, exact retries, feed order and old/new
   pinned cuts after the replay floor advances.
2. Remove or damage required data, including the **required final
   unit**. Recovery must refuse, not silently shorten an acknowledged
   prefix. A checksum cannot distinguish a missing committed suffix
   from a clean end by itself. Specify what durable evidence makes
   that distinction and charge its persistence. Stop this design if
   it requires an unbudgeted barrier or cannot prove this property.
3. Check whether the complete publication can plausibly fit 6 ms per
   pair on the small topology. Only then use the original three matched
   release pairs, 130 offers per arm at 8 ms. In every candidate arm
   require all offers and receipts, no growing queue or maintenance
   debt, the same recovery bound and p99 at most 40 ms. Include the
   observed queue and maintenance backlog over the offer window,
   not just the final drained state. Stop if the topology or budget
   fails; don't retry component tuning or increase data volume.

This is a synthetic architecture screen. It does not qualify multi-PB capacity,
promise production latency, or change a default.

The [fused-publication experiment](fused-publication.md#observed-result)
passed the cost and paced gates without needing the overlap alternative.
The [construction test](indexed-checkpoints.md) followed. See the
[campaign](campaign.md) for the current decision.

## Reproduce the planning model

Use the manifest-verified `bundle.evidence.ndjson` from the
[shared-journal evidence bundle](verification.md). The model checks the
frozen inputs and reports `pivot_architecture` for this evidence. Its
zero-cost ceilings and fused hypothesis are not measured gate passes.
No new timed run is needed.

```sh
run=/tmp/opencode/qoredb-journal-bundle-001.9GSGfA
(cd "$run" && sha256sum --check --quiet MANIFEST.sha256)
nu tools/write-path-pivot.nu "$run/bundle.evidence.ndjson"
nu tools/write-path-pivot-tests.nu "$run/bundle.evidence.ndjson"
```
