# Repair 018 — replace one failure domain while the history grows

Freeze before implementation. [Prices](repair-plan.json) SHA-256
`f68c3b835a4b357169b250a3fd9cd6af98999ac55f0da46855b734bc406ff308`.
Use only generated data and the exact [Mix 017](mix-017.md) packet.
No external service, independently durable hardware or qualification.

## Admit a change of architecture

At 10 PB in Mix 190, reads plus writes required 82.98 GB/s provisioned
for a 50 GB/s shared pool. Four histories need 21.78 GB/s **each way**
just for the seven-day rebuild. A free foreground or perfect priority
prediction cannot pay that bill. Hold the transaction/serving design
fixed. Change what must survive intact outside the current day, what a
replacement has to read, and who can supply it. Keep the timing misses
and the eight-position screen. Do not infer a new durability price.

Four cold zones. Restore **exactly** the lost representation. Every
pair must recover the file: one whole zone can be lost and a second
repair helper can disappear. A helper outage is on the *repair path*;
it neither grants a vote nor promises new commits after loss of a
second voting zone. The hot layer still needs two independent current
protections. A cache is optional and cannot satisfy this failure test.
These are study assumptions, not owner-approved placement.

For one unit of incompressible cold history let `a` be the independent
information held per zone in a balanced layout. Necessarily `a ≥ 1/2`.
Let `x,y,z` be helper transfers to a new empty destination, `x` slowest.
Any two transfers plus the third helper's **stored** state must recover
the file. Thus each pair sums to at least `1-a`, and all three together
must supply at least `a`. In particular
`x+y+z ≥ max(a, 1.5(1-a), 2(1-a)-x)`. This plain cut is a free oracle,
not an exact code. With three equal links, dropping to `a=1/2` can
reduce the cold repair read+write term from 2 to 1.25. At `a=3/5` it
could reach 1.2. At `x=0` the optimum of this term is 4/3 at `a=2/3`.
Include the missing audit, query, and growth costs before choosing.

| Layout | Per zone | Mechanism; unthrottled single-loss reads |
|---|---:|---|
| Four | 1 | Same full authenticated history everywhere; 1 |
| Three | 3/4 | Split into four quarters, omit a different quarter per zone; 3/4 from remaining copies |
| Pair | 1/2 | Two systematic and two different linear parities, any pair; 1 |
| Access | 1/2 | Four packets per zone, two per helper to repair any node; 3/4 |
| Edge | 3/5 | Five packets and XOR parity on the six edges of a complete graph; one packet per neighbor to repair; 3/5 |

Use GF(256), modulus `0x11d`. Access uses two vector equations:
`Σv_i=0`, `ΣA_i v_i=0`. `A_i` has diagonal `2i` (field element
0,2,4,6) and in each row whose bit `i/2` equals `i mod 2` a one in
the column with that bit flipped. Replicated, coded and spare sources
get the same indirection, integrity checks, range partition and restart.
Do not assume one-zone repair savings for two losses. Do not count a
parity block as evidence of search coverage.

## Smallest useful tests

1. Enumerate all subsets of raw surviving packets, checking linear
   span, the per-helper frontier for each loss, recovery by every pair
   and worst single data-packet access with one/two zones unavailable.
   Compare algebraic witnesses with actual byte reconstructions, not
   just a formula. Two zones on the same failed infrastructure are two
   losses. Missing a third is a separate negative control. Use the
   best *available* simple pair fallback, not a stalled three-way read.
2. Write actual files, 12 independently checked 160 KiB extents per
   run (integral packets in every layout). Exercise every layout, loss,
   and second-helper identity, with and without that second path, with
   and without a warm spare. Physically remove the first zone. Use exact
   authenticated subscriber material on half the extents at the warm
   spare. No use of generator truth to produce replacements. Check a
   corrupt candidate, wrong cut, bad posting coverage even with a fresh
   hash, a stale policy, and an unavailable required fragment. Reject
   incomplete prefixes and verify a prepared but uninstalled file on
   resume. Stop the repairing process after five completed extents;
   restart without losing subsequent writes or double credit. Compare
   every installed byte to the original commitment and decode through
   the replacement with a surviving helper.
3. Interleave real tail appends, exact retries, a private child pinned
   to an earlier cut, late events, temporal range and ranked posting
   reads and transaction-granular catch-up from a lagging cursor. Check
   answers against a separate scan. Change current disclosure during
   repair; a stale restore cannot reverse it. Only a simulated global
   withdrawal of access, **not** proof of physical deletion. Exercise
   the service between increments and across the interruption; don't
   infer concurrent throughput from a deterministic interleaving.
4. Independently check all generated service rows, selectors, counts,
   commitments, and boundary arithmetic. Exercise changed evidence.
   Count payload work separately from manifests, probes, syncs, restart
   checks and query traffic. Local files are not independent media.

## Sustained rates, not device predictions

Use **every** primary timing row at both 2 and 10 decimal PB. Reuse the
verified Mix prices, including spill, discard, first/hot reads, movement,
two tail transfers and 4× growth in subscriber reads. Hold a full day
of growth `G` in four hot copies. Let `H` include Mix metadata, `D` be
one hot day, `C=H-D`. Replenish hot copies at `4G`, archive by reading
one `G` and writing `4aG` (even for replication). Audit all four
placements, including the replacement, on a 30-day clock. Charge
separate rates rounded **up**. Repair `D+aC` in seven days and at least
450 GB per 900 s. Check the latter separately; if it would dominate,
reject the projection. No credit for a smaller loss unit.

Use full sequential extents for the 200 MB/s query stream, one logical
read per byte using both unthrottled sources. Separately challenge the
optimism of that charge with single-packet misses. Credit no extra
locality for the codes. Route the hot replacement equally from the two
fast helpers. For `R=C/604800` per second use either zero spare coverage
or half the exact canonical extents already at an independent spare
adjacent to the replacement. Read all that local material and re-encode
it. Charge extra retention, local bandwidth, audit and another read
and write of the covered fraction of growth. Also price **zero**
eligible reuse; neither cache placement nor approval is guaranteed.

For the remote fraction use symmetric fast loads. Throttle the third
repair link to 100%, 25% or 0% of its reserved capacity. Spread copies
evenly up to that cap; Three can split the quarter shared by the two
fast sources. Pair balances reads across pairs, still totaling one.
For Access and Edge use as many native three-helper repairs as the
slow link permits, then recover from both fast helpers (one total;
Edge splits the shared fifth evenly). This is a constructive fluid
schedule. Compare with the free cut, not a claim to optimal routing.

Report per helper storage reads, repair link transfers, incoming
repair traffic, target writes and total storage I/O separately. For
endpoint screens split Mix foreground reads and writes equally over
the two fast live owners except the two reserve/target tail writes,
one each; put movement at those live owners too. Place the archival
and spare source reads on the fast pair, encoded writes and scans
at their owners. Price local spare I/O separately as well as in the
pool. Link limits are residual lanes for repair only; no inference
about shared NICs. Show steady limits without rebuild and degraded
limits including the rebuild. For the primary screen give **no**
double-duty audit credit. Also allow helper reads to replace audit
on exactly the same physical packets when due: a uniform 7/30 of
the source repair reads (not target writes), capped by the source
scan. Model this by interleaving a slice due now with future stripes;
verify a 30-day calendar and the oldest age. Show no-credit results
alongside it. Never skip untouched helper packets.

Check both the scaled directional and shared Mix pools and the
additional endpoint screens in the plan. Per PB before 20% reserve:
1.6 GB/s reads per source, 1 GB/s per repair link, 2.25 GB/s target
repair ingress, 2.4 GB/s target writes. Track slow-link usage as well
as pass/fail. Require each screen separately, then intersect with
the **same** 32 µs timing row. Report capacity required, not just wins.
This is a snapshot fluid projection repriced as the history grows;
it excludes codec CPU, requests, cost of trusted metadata, power,
network tails and nonuniform placement. It cannot certify a deployment.

**Stop** on incorrect recovery, unsound negative or stale disclosure.
Reject universal placement on any required operating miss. Separate
structural exclusions from the limits of this construction. Do not
train a scheduler on these generated labels. Require a nonzero gain
over equally informed deterministic choices on an attainable service
before commissioning a learned policy.
