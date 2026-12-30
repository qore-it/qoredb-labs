# Toll: the cost of checking a region instead of the whole index

Labs `630bd140`, 2026-12-30. Even perfect scheduling of one-time
age settlement hit a [peak limit](landing.md). Change to independent
identity regions. Unlike [Thinnest](thinnest.md) remove the price of
all choice information and local page labels. Test what happens if
publication requires re-reading the old members of the changed region.
No assumption that the regions have equal size or close together.

* `T=7D`, `H=D`, `D=15,560,640,000`. A causal planner can hold any H
  unplaced requests. Each request can be placed in any one of its `d`
  offered regions. Test `d=1,2` with adequate unused opaque names;
  count the required namespace and state explicitly what the adversary
  observes. No claim on undisclosed random mappings. Old membership
  sectors belong to disjoint nonempty regions of `p_i` old sectors,
  21 slots per sector or a stated relaxation. No repartition of old
  coverage. Test unequal sizes, including large owners.
* Publication of any new cold members in a region costs at least one
  protected output with readback plus the region's old input. Start
  with all `p_i` old sectors as input and also vary the required share.
  Allow a cache up to the **entire** 2,048 GB RAM, movable between
  arrivals. Give the planner free route state, verification CPU,
  staging, unbounded output grouping and unrelated metadata work.
  Charge fresh probes only once: the decisive lower bound waives all
  separate membership lookup charges. Distinguish proof reuse between
  publications from actually reconstructing a region. Keep the
  unchanged audit and replacement schedule; state any overlap credits.
* A candidate adversary issues one pressure ticket per name until
  **any** offered region publishes, even if the name remains pending.
  Compare each region's next ticket to its old input plus output.
  Derive a guaranteed aggregate charge, its conditions and the
  smallest old fraction sufficient to fail the [joint price](recompose-protocol.md).
  Compare an offline interval construction independent of feedback.
  Check against small exact games including nonuniform costs,
  partial/proactive moves, zero and nonzero cache, multiple choices,
  full and fractional reads, and the adjacent threshold. Include a
  falsifier for applying the result to a different update primitive.

Prediction: even making the directory free cannot fund whole-owner
rebuilds at the 2 PB checkpoint if the adversary can spread arrivals.
Stop tuning the flush or assignment policy if the free-choice ceiling
fails. Do not promote a pressure bound to an achievable service rate.
Emit `QOREDB_TOLL` with `schema`, `protocol_sha256`, `synthetic:true`
and `hardware_timing`, `qualification_evidence`, `promotion`,
`deployment_authorized` false. Match compact bytes across profiles.
