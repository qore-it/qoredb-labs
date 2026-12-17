# Bounded device recovery

`bench-cells` compares one, four and eight [interleaved device lanes](architecture.md#d041--bound-device-recovery-inside-each-group)
inside each of the same four storage groups. The code is behind
`domain-trial`. It never treats a directory as proof of independent
hardware. Run **only on closed, disposable generated histories** using
trusted executables. The benchmark removes files from private copies.

## Run the two scenarios

First build the operators and generate or reuse the extent, physical
and [renewal](domain-benchmark.md#bounded-recovery) inputs. Use fresh
work paths, separate from those inputs. With the paths in that guide,
these commands work in Nushell and Bash:

```sh
target/release/qoredb-goals bench-cells --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --work ./devices
target/release/qoredb-goals verify-cells --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --work ./devices --json
target/release/qoredb-goals bench-cells --scenario priority --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --work ./priority
target/release/qoredb-goals verify-cells --scenario priority --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --work ./priority --json
```

Pass `--base-bin FILE` and `--renew-bin FILE` for different original
trial executables, and `--tier-input DIR` for a separate original
object root. The ordinary `--control` must match the renewal study.
Keep the original filesystems and all three input studies for replay.
`verify-cells` is read-only and launches no operators. It rechecks
the evidence chain, the final physical inventory, generated history,
receipts, measured charges and calculated prices. It does not attest
the original timing, transient failures, or physical deployment.

### Recovery (default)

* Enroll a private copy, split every occupied file by absolute symbol
  offset and independently reconstruct the expected files. Check
  identities, contents, allocation, seal, cold lookups and sparse
  point reads. An extent is still an authentication and repair unit.
* For all 12 ordered target/withheld pairs derive every single-device,
  two-device and full-group loss. A lost device removes the same
  lane from both target slots. The other group is offline throughout.
  With only one lane the single fault **is** the group fault.
* For each ordered pair and class, physically exercise the mask with
  the busiest directed link, breaking ties by lost bytes then numeric
  mask. Reopen and check again with zero missing parts, then restore
  and check the withheld group. Verify every resulting file. A peak
  shared bill need not occur on the same mask as a peak link.
* Run an unattended two-pass watch with one missing lane and no
  target supplied. Also compare unpaced recovery with an 8 MB/s
  idle and 2 MB/s busy policy during 16 writes, exact retries and
  history reads. Reopen and verify the grown feed. Use the recorded
  intervals for overlap. Short runs do not establish sustained ingest.

### Priority

For each target, with its successor offline, remove one device's
files. Start the maintenance lane without a hint. Check the survey's
sampled and missing masks, the priority receipt, pending set, complete
pass and per-group I/O. Repeat after restart with the target bit as a
hint, then without the hint on healthy files. A clean survey with no
hint must return an empty priority subset and leave every attached group
pending. The full pass must still finish. Reject hints claiming absent
groups. Check the returned group and revoke the generation.

The experimental command form is `qoredb-domains COMMAND CATALOG MEDIA
4 GENERATION LANES ...`. `cell-build` reads ordinary enrolled media
and takes a **new** destination. The remaining commands use that
destination. `cell-probe` checks the history; `cell-sweep TARGET EXTENTS`
works from zero; `cell-patrol` covers all attached groups; `cell-watch
INTERVAL_MS` observes two complete passes. `cell-survey HINT_MASK` just
checks presence and length; `cell-priority HINT_MASK` reports the early
and complete passes. `cell-return GROUP` separately checks handback.
See `qoredb-domains --help` for optional pacing and mixed writes.
Replacement lane directories must be attached before open. Never
automatically create an empty mount at a missing path.

## What the prices include

Let H denote the full group, h the bytes on lost devices, B the indexed
open including the 37 B cell seal extension, C the original catalog
sweep, and D the route and witness walk. The first pass reads `H−h`
intact target bytes and `2h` donor bytes, writes h and reads back h.
A terminal interruption requires another H of fresh reads. Charge
`2H + 3h + 2(B+C+D)` plus the actual extra reads from encountering
a missing part after earlier lanes of a boundary object. A full group
still costs `5H` in data alone. Include enrollment during growth,
movement, scan, point and independent audit work. Reserve 20% of
shared and directed capacity. `fits_slow_150` also limits each helper
path to 30% of original provision (1.5 × 0.8 × 0.25).

The routing sensitivity charges a second hop for any bytes that would
have to travel over a sibling path. This can help one impaired edge,
not a whole slow group; `slow_group_impossible` reports a separate
four-path floor. This is the [D040 counterfactual](domain-benchmark.md#single-link-sensitivity),
not measured network traffic.

`verify-cells --json` also reports `pressure` for each width:

* `blind`: two complete passes with three groups attached. Charge four
  additional healthy group sweeps of `H+C+D` in the repair window.
* `priority`: charge two first-extent surveys now. Price those same
  four healthy sweeps in the later window **alongside handback**.
  This is a scheduling sensitivity. It assumes reliable signaling of
  a completely missing device and an external incident hint on retry.
  The measured worker always finishes its quiet groups as well.
* `no_signal`: pay both probes and keep all work in the first window.
  A missing hint, incomplete loss or same-length corruption can require
  this. No schedule grants verification from the probe itself.
* `joint_split_bps`: add the physical split at growth, including
  the source bind, all `4H` read, written and read back, the directory
  walk and new seal write/read-back. The base split line reports the
  data and walk separately. The source coexists during migration.
* Point read calls, allocated slot bytes and file counts are scaled
  from actual sample density. These are not sustained IOPS, lifetime
  file counts, allocator limits or priced hardware. The routing estimate
  excludes the separately open member directories and active buffers.

See the [verification record](verification.md#bounded-device-recovery--2026-12-17).

## Packed containers

Use the **recovery**, not priority, `./devices` study above. Keep the
same generated input, physical and renewal studies, original binaries
and filesystems. Use a fresh, separate work path. This experiment
**deletes and damages files** on private copies. Never use a live tier.
These commands work in Nushell and Bash:

```sh
target/release/qoredb-goals bench-containers --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --cells ./devices --work ./containers
target/release/qoredb-goals verify-containers --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --cells ./devices --work ./containers --json
```

When reusing earlier builds, pass `--base-bin FILE`, `--renew-bin FILE`
and `--cells-bin FILE` for their respective operators. Each defaults
to `--bin`. Supply `--tier-input DIR` if the original objects are
external. `--control` must still match the ordinary renewal control.
The base study determines forward or reverse execution order.

### What to compare

1. Compare `original_files` and `original_allocated_bytes` from the
   unpacked study with **striped** [containers](architecture.md#d042--pack-extents-without-changing-their-commitments)
   at one, four and eight lanes. Packing restarts the lane rotation at
   each container rather than each extent. Do not assume rounding
   leaves identical per-device losses across those two formats.
2. Compare **equally packed** `stripe` and `range` at four and eight
   lanes. They must have identical slot and lane lengths, point shard
   bytes, proof obligations and loss volumes. Charge actual file reads
   for both points and donors. Different starting offsets can put a
   donor boundary inside the target interval.
3. For each layout, flip the first byte of a longest lane file. Repair
   the same fault twice: whole replacement, then optional private
   reflink patch with full fallback. Check the owning extent's donors,
   the entire replacement read-back and the final inventory each time.
   A one-byte submission is not a one-byte device write. No elapsed
   time win or independence of shared blocks follows.
4. Apply the [recovery schedule](#recovery-default) of ordered losses,
   worst-link masks, fresh restart and handback. Also remove lane zero
   of group 3 with group 0 offline and run the paced mixed workload on
   a private catalog. Check the historical cut, new writes, retries,
   reopened feed and audit. The packed matrix uses a known target;
   priority and blind discovery prices are sensitivities, not measured
   detection latencies.

The read-only `verify-containers` reruns no operator. It checks the
input chain, reconstructs addresses, generation, seal, lane bytes and
allocation, and recomputes the selected incidents, charges and prices.
It cannot attest timings, past file states, the retired catalog or
deployment. `passed` and `verified` mean agreement, **not** a budget
fit or qualification.

### Using the trial operator

On a private closed catalog, `qoredb-domains pack-enroll CATALOG MEDIA 4`
returns a `GENERATION:ROOT` token. `pack-generation CATALOG` recovers
it after interruption. `pack-build CATALOG MEDIA 4 TOKEN LANES MODE DEST`
reads the enrolled **unpacked** 4/2 media and creates a separate new
destination. `LANES` is 1, 4 or 8; `MODE` is `stripe` or `range`.

Use `qoredb-domains pack-ACTION CATALOG DEST 4 TOKEN LANES MODE` followed
by the corresponding `cell-` arguments for `probe`, `sweep`, `patrol`,
`watch`, `survey`, `priority`, `mixed` or `return`. `pack-patch` takes a
target only. `sweep TARGET EXTENTS` counts original extents, not files
or containers. It may stop early rather than split a container. Restart
from zero; a partial receipt is not a verification certificate. After
closing all bindings, `revoke CATALOG GENERATION` takes the **first
half** of the token and retires both tables.

### Reading the charges

* Each packed bind adds the 70 B seal extension, 100 B address header
  and two authenticated addresses to the original indexed bind. Add
  the address rows to every recovery walk, one address per point span
  including anchors, and the retained table with keys to enrollment.
  `pricing.container` includes the source bind, proof walk, new seal
  and read-back in `split_bytes_including_proofs`. Both source and
  destination must fit during conversion.
* For each loss class, `with_split_bps` adds conversion at the offered
  growth rate to the priority schedule, including quiet groups and
  handback. Compare it and the busiest helper with the same reserved
  budgets as above. `blind_bps` puts both complete sweeps in the first
  window before adding conversion. Keep the original scan, movement
  and independent audit rates fixed. This is not an end-to-end cost
  model for growing a single catalog.
* `allocated_bytes` counts slot-file blocks, not directories, the seal
  or the catalog. The verifier's top-level `catalog_allocation_delta`
  subtracts the recorded before from after for **packed** enrollment.
  The nested `pricing.retained.catalog_allocation_delta` comes from
  the **renewal control**. Neither equals address serialization size.
  Do not count one enrollment five times. Check the original device
  study's enrollment separately when comparing against that layout.

### Cold pages and separate service

`verify-containers --json` returns two additional arrays in arm order.
Rates are bytes/s, normalized by external logical payload, excluding
the hot tail. These are **planning bounds**, not cache or disk traces.

* `page_sensitivity` replaces just the point component of the single
  device price. `ideal_two_page_bps` allows one 4 KiB page per role
  per query and free addresses. `cold_data_bps` maps every actual
  span to file pages, sharing pages with anchors only within a query,
  and charges address bytes. `worst_degraded_pages` also considers
  every one- and two-group omission. `cold_with_index_bps` instead
  charges every span separately and one page per address. Preserve
  proofs and marker visits in all cases. `affordable_extra_fraction_ppm`
  interpolates the shared margin between byte and cold-data prices;
  it is neither a cache-hit rate nor a helper-link check.
* `service_bounds` gives a hypothetical decoded copy one page per
  query and free construction, upkeep, addresses and fallback. Compare
  shared traffic with serving that page on a separate channel, leaving
  proofs and visits on the original one. Provision figures include
  20% reserve. `without_points_bps` even removes the latter work as a
  lower bound, never as an implementation option.
* On whole-site loss with another group withheld, each live helper
  still sends H. Scale to the whole domain and repair window **before**
  dividing by four paths, rounding demand up. `shortfall_bps` is the
  excess over all four quarter-rate paths together. If this is positive
  or the shared price without points still misses, separate point
  service alone cannot meet the schedule. The converse is not proof
  of feasibility.

### Independent scale sensitivity

`verify-containers --json` adds `scale_sensitivity`, an array in arm
order. It reuses only the verified arm price and the verified renewal
control. It changes no `bench-containers` report and grants no
verification credit, independent channel or site.

The model separates three costs that the per-sample screen charges
together:

* **Two terminal-interruption binds.** One `container.bind_bytes` `B`
  already includes the address header and seal extension. The existing
  interruption sample charges `2B`; handback keeps its own bind and is
  never amortised.
* **Per-sample history work.** Two original catalogs and two
  route/witness walks, the body bytes, the partial opening and every
  quiet sweep stay with each sample. With `C` the catalog sweep and
  `D` the packed witness/route walk,
  `X = worst.sample_bytes − 2B − 2(C + D)`.
* **Conversion at growth.** `container.split_at_growth_bps` is added
  after the recovery/return maximum, exactly as `with_split_bps`.
  It is not amortised into recovery.

For `N` in `[1, 2, 8, 32]` samples per binding, the recomputed sample
is `X + 2(C + D) + ceil(2B / N) + survey`. The verifier derives both
windows:

```
repair = rate(X + 2(C + D) + ceil(2B/N) + survey, history, logical, repair_seconds)
return = rate(handback_bytes + quiet_bytes,        history, logical, audit_seconds − repair_seconds)
phase  = max(repair, return)
shared = detached + phase
split  = shared + conversion
```

`N = 1` must reproduce `pricing.container.<class>.priority_bps` and
`with_split_bps` exactly; otherwise verification fails. Handback and
quiet are unchanged at every `N`, so a phase reversal is visible in
`phase_is_return`. Each class reports:

* `two_binds_bytes`/`two_binds_bps`, `catalog_and_walk_bytes`/`_bps`,
  `body_bytes`/`body_bps`, `survey_bps`, `sample_bytes`,
  `donor_bytes` and `written_bytes`;
* `grouping[]` with `samples_per_binding`, `binds_per_binding`,
  `open_bytes_per_sample`, `repair_phase_bps`, `return_phase_bps`,
  `phase_bps`, `phase_is_return`, `shared_bps`, `shared_gap_bps`,
  `with_conversion_bps`, `split_gap_bps`, `link_bps`, `link_gap_bps`,
  `fits_priority` and `fits_split`;
* `relief` reports two **independent** scenarios. `one_binding`
  starts from the `N = 1` row and `shared_binding` from `N = 32`;
  savings are never added together and handback/quiet are charged
  once per scenario. Each carries `samples_per_binding`, free
  `points_bps`/`donor_bps` against its own baseline,
  `repair_phase_bps`, `return_phase_bps`, `phase_bps`, `shared_bps`,
  `with_conversion_bps`, `split_gap_bps`,
  `relief_vs_own_baseline_bps`, `link_bps`, `link_gap_bps`,
  `shared_fits`, `link_fits`, `fits`, `shared_only_failure` and
  `link_failure`. `fits` preserves the original shared-and-link gate
  and never converts a shared-only failure into an accepted case.
  Free donors do not change the link peak or prove capacity.

`fifth_half_share` is reported **only for the whole-group class**;
other classes carry `null`. `H = group_bytes` is already half of the
encoded source (`encoded_source_bytes = 2H`), so one full fifth
half-share costs `fifth_half_share_bytes = H`, not `H/2`. Selective
parity is an independent *source of information*, not free local
reads, and receives no credit against the shared or link gate. Let
`R = rate(H, history, logical, repair_seconds)` be one helper's
whole-group demand and `L = quarter_link_150_bps`:

```
even coverage    = max(0, R − 4L) / R
uniform coverage = max(0, peak − L) / peak,  peak = class.link_bps
```

Fractions are ppm rounded **up**. For each of `even` and `uniform`:
`reserve_of_4h_ppm = coverage/4` (rounded up),
`reserve_storage_bytes = ceil(H × coverage_ppm / 10^6)`,
`full_copy_over_fraction_ppm = coverage/2` (rounded up) and
`full_copy_over_fraction_bytes = ceil(2H × coverage_ppm / 10^6)`.
These are necessary-only bounds: rounding can only overstate the
reserve. The model assumes an independent fifth path and a distinct
parity usable with either original helper; loss of the fifth case
itself is **not** covered.

`mbr_sensitivity` is also **whole-group only** and symmetric
product-matrix MBR with `(n, k, d) = (4, 2, 2)`. With `R = rate(H)`
for the whole history, `mbr_helper_bps = ceil(2R/3)` and
`ideal_peak_per_path_bps = ceil(mbr_helper_bps/4)`; no per-sample
rounding is applied. Only `ideal_link_fits` is reported. There is
**no MBR shared fit**: storage, local reads and replacement/recheck
all increase, so helper traffic alone cannot admit the shared gate.
`baseline_storage_bytes = 4H`, `mbr_storage_bytes = ceil(16H/3)` and
`extra_storage_at_growth_bps` charges the extra retention separately.
See Rashmi, Shah and Kumar,
[arXiv:1005.4178v2](https://arxiv.org/html/1005.4178v2), I-B eq. (4).

All arithmetic is checked and unsigned. A missing class, a changed
`N = 1` screen, a donor count other than twice the written bytes, a
group total other than `H`, point work larger than detached work or
any overflow rejects the sensitivity. Generated samples still do not
establish representative retention, physical independence or a
service change.

## Whole-range reserves

The `reserve` section of `verify-containers --json` tests whether
the fractional estimate can be implemented by selecting **whole
ranges** on the four-lane range layout. This is an in-memory encoding
and traffic experiment, not an installed fifth site. Assume one group
lost, a different group withheld, one of the two surviving helpers
slow and a separate reserve source with two nominal-speed slots.

For each group pair the four possible slot pairs partition the
ranges. For each path, pack the smallest ranges first to bound how
many can stay under its slow capacity. At least the remaining count
must move. Bound the bytes by the larger of the path excess and the
sum of that many smallest ranges. Sum within a group pair only, then
take the greatest count and byte bounds across pairs. A range can
relieve multiple pairs, so summing the six pair totals would overcharge.

* `arrival` leaves each range on the original paths unless doing so
  exceeds at least one slow-path cap. `pressure` starts with the
  complete sealed inventory, selects the greatest reduction in excess
  per extra byte, then tries to undo selections in reverse order.
  Neither rule claims optimal placement.
* For the union of selected ranges, read the original verified
  4/2 objects. Form `even XOR 4·odd` over the same byte field.
  Check reconstruction and zero padding with each of the four
  possible original companion rows. `reserve_sha256` binds the
  ordered list of range indices and extra-row digests.
* Route each extra row through the reserve slot with the lower
  maximum load to its four target slots. Check **all three** peaks:
  remaining slow paths, original fast paths and the new sender's
  paths. With no reserve the original slow-helper requirement returns.
  The spare is not a new source of authority or a directly readable
  point copy.
* Keep the original two-donor volume, target work and verification
  schedule. For `r` extra bytes add `4r` at growth (two original
  rows read, one new write and read-back) and `r` per audit. Each
  `joint` row uses the matching binding frequency. `cold_bps` replaces
  only the point data price by the worst one- or two-group omission
  page cost. It grants no improvement from the new parity. A link
  failure vetoes both screens. Hardware independence, new metadata,
  reserve replacement, CPU and actual channel pricing are unverified.

See the [packed study](verification.md#packed-device-containers--2026-12-17)
and [reserve results](verification.md#late-ordering-and-recovery-reserves--2026-12-17).
