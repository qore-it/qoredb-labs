# Pleat: what if only the difference needs to become durable?

Labs `f02707d6`. Use [Tuck's two intervals](tuck.md) without changing
the application, grouping, commitments, earlier pins, retries, or ACK
rules. This is a local generated layout and traffic experiment. Do
not change an engine format, make a timing claim, access a provider
or start a production run.

## Admission

At 180,100 new decisions/s, **34,247,640 B per 771 decisions** uses
all 8 GB/s. Even with free inputs and placement, literal Weft frames
in the dispersed debug interval cost 37,353,372 B with the ordinary
control and payload writes and checks. Remove at least **380** of
3,701 write/readback pairs at 4 KiB. Keeping *all* non-index traffic
instead leaves at most **284** pairs, before reading a single index
page. The 257 publication boundaries alone do not exclude that.
Charge the duties together; do not train a policy if even hindsight
cannot pay them.

[Darn](darn.md) skipped writes but still read back full pages.
[Tuck](tuck-layout.md) shared blocks but not between arbitrary leaves.
[D028](../architecture.md#d028--one-verified-predecessor-never-a-dependency-chain)
and [Splice](splice-protocol.md) bounded a payload dependency, not a
changing path of nested index proofs. Compare
[page-differential logging](https://dblab.kaist.ac.kr/Prof/pdf/Kim2010.pdf)
§§4.1–4.5 with
[Bw-tree](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/bw-tree-icde2013-final.pdf)
§§II–III. Adopt the single base, not a chain, a free page map or
an implicit whole-device recovery pass.

## Frozen alternatives

* Replay Paired's real captured read order and new frames. Keep
  [Tuck's paired and predictive controls](tuck-replay.md), including
  their access signatures. Charge each selected block once **per
  publication**, new output and a separate check. Include actual
  non-index work. Separate 4 KiB charges from literal record bytes.
* For each upsert-only logical pair, reserve three independent
  addresses. Select the lowest address not occupied by the current
  record or its full base. An indexed record has the 36 B Weft
  binding, a one-byte age, then either the compact page or a 52 B
  earlier full pin (revision, address, length, digest) and a recipe
  of exact row/link copies and literals. Use the smaller record,
  breaking ties for full. Always write full on first allocation or
  after three successive differentials. **Never** apply a differential
  to another differential. The three changes count local versions,
  not an extra replay allowance. Use the base already checked for
  the predecessor; pay its fetch. Keep the same physical pin widths.
* Measure the direct layout, including verification of each output
  against the intended node. Separately grant the same bytes perfect
  packing within each publication, free routing and reclamation.
  Compare with pooled complete images. Charge reads of old physical
  records rounded collectively per birth revision per publication,
  and separately give away all selected input. Never count an
  unimplemented packing or a cache credit as observed service.
* Bound the best refresh schedule per page, including initial live
  bases. Let a differential cost only its fixed 89 B, ignore its
  recipe and all block rounding. Charge full bases and double output
  for verification. Compare with and without cold reads. Validate
  the optimization against exhaustive small histories. For the
  [checkpoint control](../checkpoint-replay.md), optimistically allow
  one materialization per one or two triples, charging only the last
  complete frame per changed logical page at each rotation, perfectly
  pooled. Minimize over partitions of the dispersed phase. Report
  both drained and up to six trailing unrotated decisions; make redo,
  reads and rotation coordination free. No ninth decision.

## Falsifiers

Prediction: a direct single differential can preserve exact paths
through splits and repeated edits, and beat the pooled full output
price. Repeated cold base reads or paying for renewal may consume
the entire advantage. Check the first and dispersed intervals
separately. Include a hot key amid other changes, both sides of
selection, abandoned or torn reuse, damaged or stale base, changed
links, malformed recipes, retired dependencies and exhaustion.
Verify the selected path and unchanged members against the original
frames; never use a full oracle map as the locator. Bound recovery
by the changed paths and their direct dependencies. Refusal on
missing required evidence is not a successful lookup.

Stop on disagreement, a second dependency, unsafe overwrite,
unbounded state per node, a ninth unresolved position or an
unaffordable bill. Do not tune the codec, age or workload after
seeing the answer. Separate optimistic necessary conditions from
what an additional cache, locator or deployment would owe.

Require one byte-identical compact `QOREDB_PLEAT` structural report
in debug and release, with `schema`, `protocol_sha256`,
`synthetic:true` and false `hardware_timing`, `promotion`,
`qualification_evidence` and `deployment_authorized`. Report
random-domain-dependent bytes separately. Retain earlier pins.
