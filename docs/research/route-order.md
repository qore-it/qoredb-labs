# Can a verified temporal route replace a read?

**Yes for some selected histories.** The [D052 reader](../architecture.md#d052--factor-temporal-routes-without-changing-the-history)
proves a compact description from the complete history after
acquisition. It does not need to retain payloads between a
foreground lookup and verification. The [measurements](../verification.md#factored-temporal-routes--2026-12-18)
do not establish how often the description works in real domains.

## Reproduce

Use the pinned [sector trial](sector-order.md#reproduce) with
all original binaries and earlier evidence. Do not regenerate
its histories, change its permissions or move just one pack.
Use the same Linux direct-read and block-accounting prerequisites.
Only the new report goes in `./routes`, which must not exist.
Substitute the retained paths and pins, including the `ROUTE_SHA256`
printed by the third command. Commands work in Nushell and Bash.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example route-faults
target/release/qoredb-reference fold-routes SECTOR_DIR SECTOR_SHA256 VALUE_DIR ./routes
target/release/qoredb-goals verify-routes --bin target/release/qoredb-reference --work ./routes --sha256 ROUTE_SHA256 --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For [negative controls](../../crates/goals/examples/route-faults.rs)
prefix the complete verification command, including the checker
path, with `target/release/examples/route-faults`. It re-pins
changed reports in a disposable directory, checks the refusal
reasons and requires the original receipt again.

## Could a perfect checked-set record suffice?

[Opportunistic Storage Maintenance, §§3–4](https://www.eecg.utoronto.ca/~ashvin/publications/opportunistic-storage-maintenance.pdf)
uses a done bitmap and invalidation on dirtying for a filesystem
scrub. That is not a source of direct-I/O verification events here.
[Succinct Rank Dictionaries Revisited, §2.1](https://doi.org/10.4230/LIPIcs.SEA.2025.15)
describes block cardinalities and combination indexes for exact
subsets. Space for an updateable, authenticated coverage record
does not follow from static bitvector size. A false positive would
skip required work. A forgotten positive may only cause a reread.

First grant **unlimited, exact, free evidence**, with independently
checkable sectors and no expiry until the end of the audit.
Unlike the [D051 bound](sector-order.md#dispersed-arrivals), no
payload needs to remain in memory. Keep the D051 frequency of each
physical coordinate, including repetitions from the effective-time
predicate. No mark can make two reads of the same copy pay twice.

The [coverage calculator](../../crates/goals/src/order_check/sector/coverage.rs)
cycles the positive answers to make `H = 423729 × 2592000` hits.
Count complete cycles plus the actual prefix. Assign each hit
independently to a uniform generation among `G` rounded-up
generations. For coordinate `i` with `m` occurrences:

* `pᵢ = 1 − (1 − 1/G)^m` is the probability of at least one
  touch in a given generation. Bound it by inclusion-exclusion
  through orders 11 and 12 with outward integer rounding. Above
  `2G` occurrences use 1 as the upper bound and the lower bound
  at `2G` by monotonicity.
* `512G Σpᵢ / 2592000` bounds the mean data saving in B/s.
  Give away a whole selected key file per generation as well
  if the old reader used key routes. This includes padding and
  even unvisited keys, ignores failures and charges nothing for
  finishing the audit. It applies to systematic values, not a
  scheme that also authenticates parity or changes placement.
* Compare one bit per committed slot, packed fixed-width physical
  offsets for distinct hits and a coarser bitmap of whole value
  pages. The latter can skip a page only when **all eight** slots
  were checked. Multiply the eight probabilities because distinct
  coordinates use disjoint sets of independent assignments.
  None of these space estimates includes authentication or update
  metadata. They are not lower bounds on every possible encoding.
* Separately give a hypothetical rotating reader **all three**
  route copies. For adjacent value slots of the same systematic
  holder, `pᵢ(1−pⱼ)` lower-bounds the expected number of new runs
  of unchecked bytes at that boundary when taking every credit.
  Charge 64 B per such run, including across consecutive pages of
  a holder, ignoring starts and metadata. Forgoing one 512 B
  credit to bridge a hole can avoid at most one such charge.
  Discount net eligible data by `(n−2)/n` under uniform losses;
  leave all key savings intact. This assumes the D051 request
  price, not arbitrary scatter/gather economics.

The single selected-copy ceiling misses Guarded even without
record costs. Rotation is not ruled out by the strongest optimistic
bound. It would require a different read and trust schedule.
**Neither bound provides any credit to the implementation below.**

## Factor the actual index

The [runner](../../crates/reference/src/sector_order/projection.rs)
reopens the exact D051 files, healthy and missing roles 0 and 1.
As before, verify the selected root, surviving packs and key table,
reconstruct every input and outcome, and check the rebuilt root.
Only then search for an even period dividing the position count
with at least two repetitions. The first qualifying smaller
description must match every slot's write width and commit bit,
the ordered list of committed keys and a single effective time
within each repetition. Rejected writes need not carry the shared
time; they occupy slots but cannot be selected.

Retain the original 73 B authentication header, period in two
bytes, signed minimum time in four, delta width in one, packed
width/commit nibbles for one period, one byte per committed key
occurrence in that period and all exact time deltas packed low
bit first. With `P` slots, `K` visible key occurrences, `C`
repetitions and `b` bits per delta this costs
`80 + P/2 + K + ceil(Cb/8)` bytes. If no smaller description is
possible, keep the full root and read the original key table.

Limit the final repetition to the supplied cut. Choose the last
matching ordinal in each eligible repetition, then order by time
and position for effective queries, or by position for latest.
The prefix of **all** write widths locates the authenticated slot.
Keep the original version ID, predecessor and time. Reconstruct
from `k` surviving slices when needed. The per-query checks still
bind the live files. A reader cannot be restored from the printed
description. No value cache, persisted audit stamp or new trust
claim is involved. D051's test keys remain public.

Run the identical permutation, effective-time requests, negative
keys and repeats, at both 512 and 4,096 B. Meter the request loop
separately from opening and serialization. The [checker](../../crates/goals/src/order_check/sector/projection.rs)
requires the full prior chain, builds a second description from
scalar rows and compares all bytes, answer digests, masks, per-role
reads and counter bounds. Network, medium and kernel resource
costs cannot be inferred from elapsed time or read submissions.

## How much regularity is necessary?

Use the [same six resource screens](mount-order.md#price-a-complete-placement).
The original control is the D051 **separate audit**, not its
favorable complete-sweep price. Keep the stored directories,
hot history, growth, 30-day audit, replacement, urgent 450 GB in
900 seconds, failure model and 20% reserve. The new live map
retains one description per generation, 66 B per outer selection
and 88 B per pack and key-copy stamp. This is an optimistic
accounting layout, not actual kernel or allocator memory.

The [mix calculation](../../crates/goals/src/order_check/mount/price/sector/routes.rs)
varies the same fraction of requests and generations together.
Hold shape, rates, data reads, record sizes and outcome density
fixed. The rest pay the original route and root memory. Round
the mixed charges up. Search to one part per million and check
the failing neighbor. Nonuniform demand for irregular generations
would require a new mix. Also charge another page per request
and complete reacquisition as separate sensitivities.

Intersect all four input shapes and all four probes at one
`(PB, k, sites, width)`. These are **alternative** loads, not
16 simultaneous demands or a representative joint run. Passing
this intersection still assumes a current, already selected
generation, a feasible ownership map and a funded transfer size.

## Durable ordering

The [ordering check](../../crates/goals/src/order_check/sector/projection/admission.rs)
rebuilds the ten D048 window records from their checked input,
not from a published small-write latency. Compare one protected
indexed outcome, body then 4 KiB directory, or a full staged
record then a 64 B quorum mark. Show the mark alone only as
a terminal dependency when the entire independently accessible
record is already durable. Charge each voter the complete bytes.
With one remote ingress, serialize each step at 1, 10, 25 or
100 Gbit/s, rounding up nanoseconds separately. Compare the
residual budget with and without the illustrative 32 µs per
serial durable step. A missing residual means the budget is
already exhausted. These are sensitivities, not hardware evidence.

Primary sources that constrain this comparison:

* [Kalia et al., SoCC 2020, §4.6 and Table 1](https://www.pdl.cmu.edu/ftp/NVM/kalia-SoCC20.pdf)
  report three-way Raft at 6.6 µs median and 10.2 µs p99 with
  persistent memory. One client issued one outstanding PUT with
  16 B keys and 64 B values. This is not a QoreDB record, a
  two-survivor test or a power-loss result.
* [Correct, Fast Remote Persistence, §3](https://arxiv.org/abs/1909.02092)
  distinguishes what survives in different persistence domains.
  Transport completion alone is not a portable persistence proof.
  [Rowan, §§2–4 and 6](https://www.usenix.org/system/files/osdi23-wang-qing.pdf)
  combines small writes into a remote log and waits for persistence
  across replicas. The all-replica path cannot be substituted for
  service with one unavailable voter.
* [Arcadia, §§4.2–4.4](https://arxiv.org/abs/2206.12495) separates
  concurrent writes, ordered commit and forcing. Bounded loss of
  unforced records is not a durable QoreDB ACK. [Ford et al.,
  §4](https://www.usenix.org/legacy/event/osdi10/tech/full_papers/Ford.pdf)
  motivate grouping correlated failures instead of counting devices
  on shared power or a common switch as independent witnesses.

Test the actual protected bytes after one complete failure domain
is lost. Cut power between deposit, irreversible decision, serving
installation and reply. Require every surviving answer, current-term
barrier, exact retry, durable majority followed by majority
application and the [eight-position recovery bound](origin-015.md).
No conditional wire calculation or cold index changes those duties.
