# Frontier 029 — which assumptions could change the whole design?

Freeze [prices](frontier-plan.json) and [accounting](frontier-ledger.md)
before implementation. Planning experiment, not a product change or
qualification. Start with [Span](span-028.md), the [calendar](mix-protocol.md)
and [separate cold constraints](topology-019.md). Preserve every
failed calendar. Do not train on this generated history.

## What changes?

Use the same three-site hot order with two active owners and one
unavailable, prepared state distinct from chosen, installed and
externally released state. Never exceed eight uncertain positions;
preparing a successor is not voting on it. Force the one-positive,
one-negative survivor case from Span. Missing index coverage never
proves absence. Cold domains and repair targets have no hot vote.

- **Twin** keeps the certified command log and an additional durable
  serving copy of successful payload. Give it the same indexes,
  packing and protection efficiencies as its competitors.
- **Run** makes the immutable ordered representation directly
  queryable. One durable body stream per protected copy with complete
  order, witnesses, retry, version, policy and term evidence. The
  conditional log can use that identical representation: count one
  alternative, not a novelty win.
- **Side** keeps the log and version witnesses directly addressable,
  but builds independently protected term indexes at a shared tier
  after ordering. Pay for a second pass and exact search of up to
  eight not-yet-indexed positions at every query. These are already
  learned and directly readable, not extra undecided or recovery
  positions. Enforce coverage or fail closed.
- **Scan** keeps the same command and temporal store with no term
  postings. Pay to scan the authorized corpus for every ranking.
  Compare partial term coverage as well, including the cost of
  changing which partitions are indexed.

Index choices: **Literal** keeps a full term dictionary. **Borrow**
uses a fingerprint and a reference into the immutable source; verify
the actual word before using the postings. Price collisions, consent
loss and a missing representative. No shared dictionary across
security boundaries. A perfect fixed choice and a free per-case
choice cannot combine different answers or clock contracts.

Predict that a shared index can move writes off the ordered path but
not avoid feedback from missing coverage. Saving dictionary bytes
may require expensive candidate reads or a protected alternative
when a grant disappears. A bulk timing success does not buy a cold
fit. Stop an architecture if even its optimistic resource vector
exceeds the declared caps or its necessary durable dependency exceeds
the available step. A fit only nominates an assumption to test.

## Publication and hardware

At 1,888 useful B per position require a new layer every 120,832 ns
before reserve. Also regenerate the 48 primary State calendars and
64 additional transfer calendars from Mix 017. Same original IDs,
10 ms frame, 1 MB of new useful input, two FIFO streams, conflict
and read-only positions, private overlays, current cross-lane
dependency, deadlines and burst pressure. Keep Prefix 020's exact
Pipeline, Mixed and Turn contracts, 8 µs first reply, 16 µs client
turn and every fourth hot edge for Mixed. Same reserve and pending
bound. Never change availability of a late client input.

Keep original small preparation service. Replace the bulk price with
13,172 ns (earlier optimistic eight stripes, including summaries),
28,322 ns (earlier best CPU assembly as a sensitivity, **not** a
durable operation), or original 100,160 ns. For the first two add
512 B per bulk to pending pressure. Sweep three additional index
prices: none, Borrow, Literal. For a successful body charge
`ceil(ceil(body × index numerator / 724992) / 8)` ns before reserve,
with numerator as in the ledger. Include the same index bytes in
the pending charge. No new index on aborted or read-only inputs.
For eager partial coverage price the indexed-case clock; for Side
and Scan use none. Twin gets a parallel copy path without a second
serial delay. Prices favor the candidate: no sort, queueing or
transport tail beyond specified charges. Keep warm critical reads
distinct from cold point, range and ranked traffic.

Use the exact two-stream solver to find maximum integer publication
step or impossibility at zero for every calendar. Retain concrete
maximum schedules and independently test the next nanosecond. At
32 µs compare to an online earliest-deadline rule with zero wait
for Pipeline/Turn and Fill for Pipeline. No clairvoyance in those
rules. Timing and physical screens must intersect on the same ID.

For two active sites let `P` be persistence time for one protected
marker and `L` one-way communication. Compare an optimistic
alternating causal edge `P+L` (a necessary price only when the
edge actually needs those sequential operations) with a particular
leader's two confirmed exchanges `2P+4L+2000 ns`. Invert for the
largest P at each L, and report the whole grid. The latter has
parallel local and remote writes within each round; transfer of
already prepared bodies is not hidden in a small marker. Neither
is a demonstrated protocol or remotely persistent device. Also
retain Span's measured best decision and busiest-voter prices.

## Smallest evidence that could change the decision

No replacement engine. Reuse the actual 384 successful transactions
in the 48-pair Span Log recording. Check counts and the real distinct
words independently. Build a bounded in-memory dictionary test:
force hash collisions, unselected terms and loss of a previously
valid representative. Require the same current and historical
results as a full scan including changed corpus statistics. Exhibit
an indistinguishable or wrong result for shortcuts that skip exact
comparison, authorization or fallback.

If a conditional timing point survives, challenge its persistence
assumption with a **lower-work local control**. On each of two
separate files on the same filesystem overwrite one preallocated
4 KiB block with a generation and marker and synchronize data. Time
one round and two dependent rounds with no network, one warm-up and
31 fresh timed generations, verify bytes after reopen. Give a
single-file control the same treatment. Do not credit a filesystem
flush as an atomic durable quorum, or treat this measurement as
a lower bound for different hardware. Do not retry slow samples.
Keep every result and separate device, serial latency, occupancy,
failover and backlog. Do not claim any PB deployment is authorized.
