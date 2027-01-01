# Which earlier decisions could shared-host activity have changed?

**Possibly the ranking, not the recorded failure.** A deadline
miss is still a miss. What it may not establish is that the algorithm
caused it, or that an alternative would have done better under the
same external load. The risk cuts both ways: an unusually busy
control can also make a candidate look good.

This is a review of existing evidence, not another run of these
designs. We screened the 216 earlier public findings at `8bcaa3d3`
using `cargo findings --all --json`, before closing Crosswind.
The catalog had 118 pivots, 63 controls, 24 refinements, six
equivalences and five blocked entries. Those are decisions, not
216 rejected algorithms. We looked for timing, throughput, tail,
host and scheduling evidence, checked related work and read the
original reports for the cases below. This is a shortlist, not
a count of false negatives. There is no synchronized record of
all other activity during the older runs.

## Most likely to matter for the current application

**1. Separate audit worker — preserve as a serious option.**
In [A03](../studies/audit-003.md#observed-results) the worker
reached the final head in 16/16 cells versus 14/16 inline. In
three of four larger Scan pairs it improved scheduled p99 by
55–93%; in the fourth it lost 34.26 to 1,262.84 ms even with
zero final debt on both sides. The all-pairs speedup rule failed.

The longer [A04](../studies/audit-004.md#observed-results) is
the strongest reason not to dismiss it. The separate worker
passed the age and final-coverage tests throughout and had lower
raw p99 in seven of eight pairs. **Seven inline controls were
inadmissible.** The one valid comparison favored separate by
30.9%. In all five cells with tails above one second, at least
84% of the selected request's delay overlapped preceding durable
commits. That was not a measurement of time spent auditing.
[W05](../studies/write-005.md#trace-attribution) saw stalls with
audit off, and [L06](../studies/sync-load-006.md#observed-results)
reproduced a contention effect in Scan. The lane remains opt-in,
not disproven. Its reopening test still requires controlled storage,
longer representative windows, equal verification and bounded debt
age, not a fast rerun on a convenient day.

**Follow-up, 2027-01-01:** [Lookout](lookout.md) measured this
choice on 100 GB with foreground recovery protection, a paced
receiver and both host conditions. The separate worker reduced
the oldest verification age in all four pairs, but the p99 ranking
reversed and missed foreground counts prevented a speed claim.
Keep the opt-in lane. These results do not identify the cause
of the historical A03 or A04 delays.

**2. Indexed checkpoints — retain the construction result.**
[All six rotations](../indexed-checkpoints.md#observed-result)
met the changed-page bound, with correct recovery after interruption.
Catalog size grew 8.21× while generation writes grew only 1.32×
and 1.21×. A 21.60 ms rotation missed a 21.4 ms planning envelope
by only 0.20 ms. But four of six missed, up to 29.29 ms. Both
rotations of the largest seed were below the envelope. This was
not a matched foreground latency proof. Keep it available if the
architecture selects that writer and earlier preparation preserves
the ordered switch and eight-decision recovery bound. Do not
reinterpret the passing size screen as a passing time screen.

**3. Protected reply paths — keep the controls, not a speed ranking.**
[Capstan](capstan.md) returned 234 then 512 of 512 timely replies
with the same fixed slots. [Fairway](fairway.md) and [Basin](basin.md)
extended the test; pairing beat individual publication in one
order and lost in the other. These options were reused, not lost.
[Crosswind](crosswind.md) found a large swing with the same design
and no added writer. It also found source stalls during receiver
sync without any injected competitor. The shorter selection path
does not establish a bound on that earlier part of a reply.

## Keep distinctions that a single timing obscures

* [Serving suffix](serving-013.md#why-pivot-again) met the screens
  in three of four cells. One 343 ms close preceded backpressure.
  A different host could change the wait. It cannot make the
  extra pending-row inspections disappear, and the earlier result
  kept both the lower-occupation and shorter-foreground controls.
* [D030 shared proof lookup](../verification.md#measured-proof-work-versus-modeled-capacity)
  reduced catalog lookups from 97,688 to 77,880 without reducing
  shard bytes. Replay wall time was 47.287 versus 47.324 s. Keep
  the verified-work saving; neither a general speedup nor a general
  slowdown follows from these timings.
* [Bundled journals](../journal-bundle.md#observed-result) improved
  all three comparisons but still needed 13.13–13.49 ms of service
  per arrival spaced 8 ms apart. The later [fused design](../fused-publication.md#observed-result)
  passed the older local screen. Neither old timing alone nor a
  quieter machine supplies independent freshness.

## What a quieter machine cannot repair

[Towline](towline.md) lost two read-only decisions and a conflict
despite a matching event feed. [Twill](twill.md) exceeded its
34,247,640 B budget even at 36,278,444 B with recipe overhead
removed. [Handoff reuse](handoff-reuse.md) served position 3
against a locked head of 65 in the constructed race. These are
semantic, byte or coverage counterexamples. They require a change
to the relevant assumption, not just a new host.

Keep historical verdicts and original thresholds intact. When the
decision depends on elapsed time, report **what was observed** and
**what remains unattributed** separately. Apply the [paired host
rule](../shared-host.md) and each finding's own reopening conditions
before recommending a new run. A quiet-only win is not success on
the intended shared machine.
