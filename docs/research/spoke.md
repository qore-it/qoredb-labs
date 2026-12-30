# Overlapping replicas and star repair

Frozen [spoke protocol](spoke-protocol.md) SHA-256
`837e50b4211c15a7a54e8231e4e24bf3bfb23c0ab19baebed8079ff6c4969f00`.
Generated synthetic report only; no hardware timing, physical protection,
probability transfer, qualification, promotion or deployment claim.
[Joint price](slot.md#charge-both-planes-once) · [Replay](slot-replay.md)

## Graph bound

Put `k` independent equal sectors on the edges of a simple graph; both
endpoints store the sector, and one outside site stores the XOR. One site is
lost and a second cannot serve, so 14 of 16 rotated sites remain available.

For lost vertex `v`: if the second site is a neighboring vertex `u`, the
shared edge `vu` needs parity plus all other `k-1` edges, reusing incident
reads already required to restore `v`; total reads are exactly `k`. If the
second site is not a neighbor, read `deg(v)` incident copies. A lost parity
holder needs all `k` source sectors. Summing over all 15 second sites per lost
role gives, over one 16-site rotation with 240 ordered loss pairs:

`R = sum_v deg(v)*(k+15-deg(v)) + 15*k = 2*k^2 + 45*k - sum(deg_v^2)`.

With intersecting edge pairs `I = sum_v C(deg_v,2) = (sum deg_v^2 - 2*k)/2`,
`R = 2*k^2 + 43*k - 2*I`. Since `I <= C(k,2)`:

`R >= k^2 + 44*k`, normalized per ordered loss per source symbol:
`(k+44)/240 = 3/16 + (k-1)/240`.

Equality is exactly `I = C(k,2)`: all pairs of edges intersect. That is every
star for `k >= 1`, plus the triangle `K3` at `k=3`. The star attains the bound
without reading a lost or unavailable site. Storage is always `2*k+1` sectors,
`2+1/k` per source; balanced rotations give every site `15*(2*k+1)` stored
sectors across 240 rotations, so the uniform target per ordered loss per
source symbol is `(2+1/k)/16`.

A star needs `k+2` active sites (center, `k` leaves, parity) and therefore
fits 16 sites only for `k <= 14`. At `k=15` the star would need 17 active
sites; complete `K6` has 15 edges on 7 sites and fits, but its average reads
exceed the star lower bound by `1/40` normalized. `K4` (`k=6`) and `K5`
(`k=10`) exceed it by `1/240` and `1/80`.

## Exact star series (16 sites, 240 pair-transitive affine rotations, 240 ordered losses)

`raw / normalized-per-source-per-loss`; normalized metrics divide the raw
worst **single stripe** count by `k`. Over a complete rotation,
`source_reads = base_total_reads / (240*k)` is the same for every
ordered loss, not a workload average.

| k | storage/src | uniform target | source_reads | base reads | worst reads | worst writes | max helper load | degraded single-symbol read |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 5/2 | 5/32 | 23/120 | 92 | 2 / 1 | 2 / 1 | 1 / 1/2 | 2 / 1 |
| 3 | 7/3 | 7/48 | 47/240 | 141 | 3 / 1 | 3 / 1 | 1 / 1/3 | 3 / 1 |
| 4 | 9/4 | 9/64 | 1/5 | 192 | 4 / 1 | 4 / 1 | 1 / 1/4 | 4 / 1 |
| 5 | 11/5 | 11/80 | 49/240 | 245 | 5 / 1 | 5 / 1 | 1 / 1/5 | 5 / 1 |
| 6 | 13/6 | 13/96 | 5/24 | 300 | 6 / 1 | 6 / 1 | 1 / 1/6 | 6 / 1 |
| 7 | 15/7 | 15/112 | 17/80 | 357 | 7 / 1 | 7 / 1 | 1 / 1/7 | 7 / 1 |
| 8 | 17/8 | 17/128 | 13/60 | 416 | 8 / 1 | 8 / 1 | 1 / 1/8 | 8 / 1 |
| 9 | 19/9 | 19/144 | 53/240 | 477 | 9 / 1 | 9 / 1 | 1 / 1/9 | 9 / 1 |
| 10 | 21/10 | 21/160 | 9/40 | 540 | 10 / 1 | 10 / 1 | 1 / 1/10 | 10 / 1 |
| 11 | 23/11 | 23/176 | 11/48 | 605 | 11 / 1 | 11 / 1 | 1 / 1/11 | 11 / 1 |
| 12 | 25/12 | 25/192 | 7/30 | 672 | 12 / 1 | 12 / 1 | 1 / 1/12 | 12 / 1 |
| 13 | 27/13 | 27/208 | 19/80 | 741 | 13 / 1 | 13 / 1 | 1 / 1/13 | 13 / 1 |
| 14 | 29/14 | 29/224 | 29/120 | 812 | 14 / 1 | 14 / 1 | 1 / 1/14 | 14 / 1 |

All star rows match the three frozen expectations with zero differences:
`storage_per_source = 2+1/k`, `uniform_target = (2+1/k)/16`, and
`source_reads = 3/16 + (k-1)/240`. Raw parity-holder loss cases contribute
`15*k` reads and one write per ordered loss; direct symbol access is one
sector (`512 B`) whenever either endpoint remains, while the worst degraded
single symbol is `k` sector reads (`k*512 B`, parity included).

## Triangle and complete alternatives

| layout | k | storage/src | uniform | source_reads | delta vs star | worst writes/norm | max helper/norm | degraded/norm |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| star_k3 | 3 | 7/3 | 7/48 | 47/240 | 0 | 3 / 1 | 1 / 1/3 | 3 / 1 |
| triangle | 3 | 7/3 | 7/48 | 47/240 | 0 | 2 / 2/3 | 2 / 2/3 | 3 / 1 |
| complete_K4 | 6 | 13/6 | 13/96 | 17/80 | 1/240 | 3 / 1/2 | 3 / 1/2 | 6 / 1 |
| complete_K5 | 10 | 21/10 | 21/160 | 19/80 | 1/80 | 4 / 2/5 | 3 / 3/10 | 10 / 1 |
| complete_K6 | 15 | 31/15 | 31/240 | 13/48 | 1/40 | 5 / 1/3 | 4 / 4/15 | 15 / 1 |

Star and triangle give comparable direct access: both have two endpoint
copies per source sector, one-sector direct reads and worst degraded reads of
3 sectors, identical storage and identical average repair reads at `k=3`.
The triangle has lower worst restored writes (2 vs 3) but higher helper load
(2 vs 1); neither dominates. The complete graphs for larger `k` lose average
read efficiency because fewer edge pairs intersect.

For the full rotation, sum each surviving helper's traffic to the
same target before maximizing over helpers and unavailable pairs.
At three spokes the peak directed link carries 11 of 720 source
sectors, versus 12 for the triangle. At ten spokes it carries 41
of 2,400. These are verified assignments, not a claim of optimal
link scheduling. A partial rotation needs buffering or padding;
the model uses full groups only.

## Custody and independent checks

* Pair-transitive rotations are the 240 affine maps `x -> a*x+b` over GF(16);
  all 240 ordered site pairs occur exactly once under the group. For every
  layout, all 240 rotations x 240 ordered losses (57,600 observations per
  layout; 979,200 total) checked read/write totals, worst reads/writes and
  helper non-use at rotated sites; every site stored the uniform total.
* Every layout's base rotation and one non-identity rotation were exercised
  with 512 B sectors: 8,790 exact target sectors verified, including 510
  parity targets, 7,763,968 read bytes and 4,500,480 written bytes. Padding is
  0; the 240-rotation scheme storage bytes are charged per row. Verification
  compares restored bytes to originals and checks parity equals the XOR of all
  source sectors. Complete coefficient checks cover all plan-cache targets.
* Exhaustive labeled simple no-isolated graphs on 2..5 vertices: 814 graphs,
  195,360 ordered role-pair checks, 57,650 plan target coefficient checks.
  Every graph matched `R = 2*k^2+45*k-sum(deg^2)` and the lower bound; 14
  equality graphs were exactly stars plus `K3`. Independent raw-copy subset
  minimization on all 46 graphs up to 4 vertices checked 1,368 role pairs,
  83,110 raw subsets and 224 lost-parity-holder pairs; minimum reads and
  minimum max helper loads all matched.
* Fault controls (6 cases, star `k=3`): three recovered exactly through
  parity fallback or alternate-endpoint fallback after missing/corrupted
  input (7 fallback sector reads, 6 verified output sectors); three refused
  without output for unrecoverable missing input, corrupted parity, and a
  third unavailable parity site outside the one-lost/one-second contract.
* Limits: finite combinatorial and synthetic byte test only. Not a
  cryptographic, physical, timing, workload-frequency or qualification claim;
  no promotion or deployment is authorized.

## Machine-readable fields

Report marker is `QOREDB_SPOKE`, schema `qoredb-goals/spoke/v1`, with
`protocol_sha256`, `synthetic:true`, and all four `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized` false.

Top-level fields: `model`, `star_series_k2_to_14` (13 rows in `k=2..14`
order), `triangle`, `complete_graph_alternatives`, `star_triangle_comparison`,
`bounds`, `small_graphs`, `custody`, `expected_formulas`, `limits`.

Each row exposes: `k`, `stored_symbols`, `storage_per_source`,
`storage_per_source_expected`, `storage_per_source_matches`, `uniform_target`,
`uniform_target_expected`, `uniform_target_matches`, `source_reads`,
`source_reads_expected`, `source_reads_matches_expected`,
`source_reads_delta_from_star_bound`,
`source_reads_expected_numerator_over_240`,
`source_reads_observed_numerator_over_240`, `base_total_reads`,
`base_total_writes`, `worst_whole_repair_reads`, `worst_whole_repair_writes`,
`max_helper_load`, `worst_single_symbol_degraded_reads`,
`direct_symbol_reads`, `normalized_worst_whole_repair_reads`,
`normalized_worst_whole_repair_writes`, `normalized_max_helper_load`,
`normalized_worst_single_symbol_degraded_read`, `lost_parity_holder_cases`,
`lost_parity_holder_reads_total`, `lost_parity_holder_max_helper_load`,
`rotation_loss_observations`, `rotation_loss_balance_verified`,
`site_storage_balanced`, `stored_bytes_per_rotation`,
`rotation_scheme_storage_bytes`, `padding_bytes`, `direct_read_bytes`,
`worst_degraded_read_bytes`, `worst_restore_write_bytes`,
`byte_targets_verified`, `byte_parity_targets_verified`, `byte_read_bytes`,
and `byte_write_bytes`.

Run the scoped debug test in Nushell or Bash with
`direnv exec . cargo test --locked --offline -p qoredb-goals --test spoke -- --nocapture`.
