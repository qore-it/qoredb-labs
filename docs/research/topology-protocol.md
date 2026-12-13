# Topology 019 — what is the price of a missing page?

Freeze before implementation. [Plan](topology-plan.json) SHA-256
`bac07cfb0467c7f596844c71431c8626a528a79c75f8ed8e26ab84d22c7a943b`.
Use the exact [Repair 018](repair-018.md) and [Mix 017](mix-017.md)
packets and generated data only. This tests an assumption of an
architecture, not a new publication protocol or an authorized
deployment. Keep the unresolved timing misses and eight-position
screen. Never use compressed size as the useful ingest denominator.

## Prediction and stop rule

At 2 PB the best worst-case price in the eight-domain sketch was
7,749,196,224 B/s against 8,000,000,000 usable, before pricing
packet access or integrity. If two of eight systematic locations
are unavailable over a balanced rotation and each missing packet
needs six reads, even perfectly uniform demand for 200 MB/s adds
250 MB/s. **Only 803,776 B/s remains** before metadata. A code
that minimizes reads for replacing a zone need not minimize reads
for one user. Test that distinction on actual bytes.

Reject a topology if one required loss makes data ambiguous. Stop
on wrong or incomplete answers, cross-policy reuse, unaccounted
reads or a skipped dependency. Reject a universal solution on any
required resource miss. Before training, ask whether changing only
the fraction of queries reaching a preferred layout can close the
gap after charging that placement. Demand evidence of a permitted
predictive signal before learning from anything. No new local hot
path speedup can count as independent durability.

## Distinguish the codes

Eight nodes numbered 0…7; first five systematic. Each holds a vector
of 16 independently readable 4,096-byte packets. Use GF(256) modulo
`0x11d`. Set `λ_i=2i` as byte values. Enforce three equations
`Σv_i=0`, `ΣA_i v_i=0`, `Σλ_i²v_i=0`. **Scalar8** uses `A_i=λ_i I`.
**Array8** adds a one in column `r XOR 2^(i/2)` of row `r` whenever
bit `floor(i/2)` of `r` equals `i mod 2`. This is a test of a
known family of array-code ideas, not a novelty claim.

* Verify all 56 five-node sets. For each ordered pair of a lost
  node `i` and an unavailable `j`, try to restore all 16 packets of
  `i` with eight selected rows from each of the other six nodes.
  Use the first and third equations to solve for rows of `i` and
  `j`, the middle one to recover the complementary rows of `i`.
  Compare with scalar interpolation from five helpers, and use
  five-node decode for Array8 too when bypassing a third slow link.
* For all 80 systematic packets in each such loss, test direct
  reads where possible. For a missing row try the two diagonal
  equations on one packet per surviving node; allow Scalar8 to
  read five, not six. Check **minimum** access independently:
  any five zones' rows form a basis. Fewer than five helpers
  cannot span a missing symbol. To refute a proposed six-packet
  minimum, check the unique expansion over every available five
  zones. If a cheaper expansion exists, retain it. Report actual
  raw bytes, helper fan-out and contiguous packet runs separately.
* Exercise files, data and packet commitments, corrupted, missing
  and misplaced inputs, a second interruption during installation
  and a rechecked restart. Distinguish exact bytes from authorization
  to serve. Keep the [previous live history checks](repair-018.md)
  as controls, not evidence of a new distributed commit path.
* Group adjacent pairs of nodes into four common failures. Remove
  one such group and withhold a second, not two individual nodes.
  Give an explicit ambiguity witness if reconstruction is impossible.
  As a control split disjoint ranges into even and odd lanes, one
  endpoint per group per lane; each lane uses its own (4,2)
  systematic scalar code or three rotated replicas. Check restoration
  for every group pair. Charge at the common-domain boundary.

## Lossless bytes before coding

For each of four declared shapes generate 1,024 independent logical
pages of 4,096 bytes. Opaque is deterministic pseudorandom; Logs
contains repeated structured records with changing fields; Blend
alternates opaque and log pages; Shift changes from structured
to opaque after the first quarter. Separate four policy cohorts
(`page mod 4`; alternate Blend by groups of four). No shared
dictionary, cross-cohort packing, pointers into other histories
or pooling across organisations. These are probes of dependence
on the distribution, not an owner workload.

Compare raw, one independent LZ4 block per page, and bounded
first-fit-decreasing packing of individually decodable pages into
4 KiB packets. Use the engine's minimum saving rule, round-trip and
verify before accepting. Charge entire packets including tail waste,
not just summed compressed sizes. Check every page by index after
writing and reopening, plus corrupted bytes, wrong cohort and
wrong locator. Also measure grouping four pages per independent
compression block as a locality control, including the actual number
of backing packets a single random lookup needs. No decoding speed
or compression ratio imported from papers. For placement use the
one-page packed path; larger blocks are a separate comparison.

## Frozen capacity ledger

Each architecture receives the same permitted locality, packing,
placement balance and read verification. All targets start empty.
Credit no unknown spare image or overdue verification. Primary:
no audit sharing. Separately credit at most the same uniform
7/30 of remote cold repair reads as Repair 018, capped by the
matching cold audit. Charge no early reads as future verification.

* One cold domain gone and a second unavailable for repair and
  historical reads. The two live hot owners and all their reads,
  spill, tail repair, retry, audit, movement, catch-up and writes
  are unchanged. Model independent eight-way placement separately
  from four actual groups. No hot vote or acknowledgment from the
  spare. Of the `d=n−2` remaining helper links throttle one to
  100% or 25% of its residual budget. Retain the Repair 018 units,
  20% reserve, endpoint and pooled limits at both 2 and 10 PB.
* Let `G` be one Mix history's growth/s, `m=G/100−1,000,000` its
  metadata per frame, `D=86400G`, `H` its prior retained bytes.
  Keep one day uncompressed. An encoded payload fraction `b` in
  millionths pays `g=ceil(100(b+m+3907)×4160/4096)` per second per
  logical copy. Here 3907 rounds up the 16 B locator per logical
  page; 64 B per physical packet covers digest and placement.
  Metadata is not assumed compressible. `C=g(H/G−86400)` is the
  pre-redundancy cold size. Use exact integer arithmetic. No free
  side tables. In the optimistic byte model guards are read from
  a packed side stream; additionally price a whole extra 4 KiB
  guard read on every independent raw random access.
* For zone share `a` use cold writes `n a g`, retention `n a C`,
  and a 30-day scan of that retention plus `4D`. Preserve all
  non-rebuild, non-audit Mix reads and writes and charge a further
  `G` of uncompressed source reads to convert the tail. Replace
  the 200 MB/s sequential query term as described below. Rebuild
  a hot `D` plus `a C` cold in seven days. Raise the cold rate
  to make total target restoration at least 500 MB/s for the first
  450 GB. Maintain that peak as a reservation; cap any credit at
  the actual eligible bytes. Round separate obligations up.
* **Triple4 / Triple8** rotate over all triples. Each zone stores
  `a=3/n` and gets its lost share once from surviving copies.
  Each survivor must send at least the ranges whose other two
  copies are offline (`1/binomial(n,3)`). If the slow lane cannot
  send that much, report an endpoint miss. **Pair4 / Scalar8**:
  `a=1/k`, read one full history over any `k` of `d` helpers
  (`k=2` or `5`); each fast lane can supply at most `1/k`.
  **Array8**: `a=1/5`; use the six-way access path up to the
  slow lane allowance, then five-way full decode. **Local8**:
  place a fixed 1/16 of all ranges on Triple8, rest Array8;
  charge both. Split the slow lane budget proportionally to
  range size. Give it up to the balanced share of each layout;
  spread residual work equally across the fast helpers. No
  free change of the selected ranges when demand shifts.
* Price the hot replacement equally on two live paths (two fast
  helpers if possible, otherwise both survivors); deduct it before
  allocating cold repair. Split other live reads over that pair.
  Balance cold queries over survivors by rotating roles. Charge a
  full hot audit at each live owner and a cold scan per helper.
  Check individual reads and links, total repair ingress, target
  writes including one hot and one archival stream, and shared
  storage together. Report a directional pool too. The assumed
  limits are not a real device, network or power profile.
* **Scan**: one physical packet per useful page. **Uniform**:
  rotate roles evenly so `2/n` of systematic data requests need
  degraded access; replicas always have one direct copy. **Skew**:
  7/8 of requests go to the chosen 1/16 of ranges. **Shifted**:
  all go elsewhere. Apply the same balanced failure rotation within
  each population. Charge each useful page 16 B lookup and 4,160 B
  per raw packet read, no reuse. The 200 MB/s of useful queries
  does not shrink when archived data compresses. Also check the
  optimistic ceiling where all queries hit the selected ranges.
* For all 192 primary rows, separately invert the maximum payload
  fraction that fits **all** non-timing constraints. Compare raw
  and actual packed results and intersect with the same 32 µs
  deadline row. Check the boundary and one millionth more. Give a
  free balanced four-domain designer the best of every independent
  share `1/2 ≤ a ≤ 1` and no link or access penalty. Derive how
  much physical work must disappear even then. Report the separate
  price of the slowest-access case; average balance is not a tail SLO.

Independent reconstruction, route and integrity controls must agree
before interpretation. Costs missing from the byte envelope include
latency, CPU, billing, energy, cache contention and any policy-induced
or incomplete-stripe waste beyond the specified packet fill. Don't
select a production design on this study.
