# Prefix 020 — which result has to be final first?

Freeze before implementation. [Plan](prefix-plan.json) SHA-256:
`5ba6b9702c462692dd621211b69438aff5b6d606bf0682b3387ab6c193ff246c`.
Use the recorded [Mix](mix-protocol.md) calendars and [Topology](topology-019.md)
ledger. Generated work only. Never relax an observed client decision,
release a provisional answer or infer durability from a CPU or file test.

## Architecture admission

At 32 µs per irreversible step, only 87 of 192 primary calendars
admitted every offer before adding storage. Array8 retained all 87
with uncompressed, balanced, uniform point demand even with one
throttled helper, **if** eight real independent sites are available.
Moving more cold bytes cannot close that timing gap. Hold the storage
ledger fixed. Change **when** an already-known decision can be
computed and the overlap between computation and irrevocability.

Compare one accepted position at a time, a replicated ordered command
log and a prepared-state publisher. Give the log the same validated
private prefixes, grouping and installation opportunities. If they
pay the same mandatory work, report equivalence, not a new protocol.
Separate the known command case from the case where the client chooses
the next input after seeing a reply. Do not turn an interactive
transaction into a stored procedure by assumption.

**Prediction.** Two successive server-owned updates can share a
decision wave without sharing their logical positions. But a choice
from outside the service cannot be supplied by a private version.
At 180,100 decisions/s a burst of 180 small requests includes 45 hot
updates. Each hot update costs at least `(8000+1160)/0.8 = 11450 ns`
on the worker. At the probe, each private-to-public step occupies
40,000 ns after reserve. If each next hot input depends on the last
reply, the chain alone takes at least
`45 × (11450+40000) + 44 × 8000 = 2667250 ns` before the final
reply. The budget is 992,000 ns. Even for known commands, State
trace 190 needs a bulk predecessor costing at least 125,200 ns,
its own wave, then at least 22 waves for the last 176 requests.
That gives **1,045,200 ns** with a free small worker. Expect
improvement, not universal success.

## One finite price model

Bind every generated `envelope/v1` plan by its recorded byte digest:
192 original and 256 transfer cases, unchanged releases, FIFO order,
staging, costs, holds and deadlines. Rebuild the offers and check
against both original Mix controls and an independent constructor.
The same byte and position can never get two credits. A frame drains.
Allow only one accepted-but-not-yet-final wave, up to eight positions
including conflicts and reads, and at most one additional, **wholly
discardable** private wave. The second has no votes, exposed result,
feed position or client reliance. If its predecessor is replaced, it
must be revalidated or dropped. Discardable preparation is not free
memory: retain the whole original pending debit until closure. Input
and in-place candidate storage share that debit in this optimistic
model. Report peak pending and extra private positions; account for
physical representation costs separately in the small file test.

* The small lane has the only hot chain. A marked job reads the
  previous successful update under the exact order; a failed
  condition contributes no state. In Mix the marked updates succeed.
  The fifth small request's `after_other:1`, when present, **always**
  requires the first bulk decision final before its preparation. This
  is an explicit contract, not an optimization opportunity. It cannot
  share a wave with that predecessor. No reordering inside either FIFO.
* Let `S = ceil(step × 100 / (100−reserve))`, `W_i` the same
  rounding applied separately to `serial_ns` of job i. Mix worker
  times divide exactly. No saving in lookup, coverage, conflict or
  spill prices. An occupation is exclusive on its own worker. Every
  member becomes final at the **end** of its wave; the 8 µs post-step
  first read is already subtracted from each deadline.
* In streamed modes, prepare the chosen jobs one by one in a legal
  interleaving. Start each no earlier than its readiness, the previous
  job's end and any required earlier public event. The publisher can
  start only after all are prepared and the previous wave is final.
  Charge `S` to make this prefix irrevocable **and serviceable** at
  both live owners. Parallel preparation never authorizes overlapping
  publication. It requires an additional independently provisioned
  resource, not a faster device assumption.
* Nonoverlap: first preparation starts no earlier than the previous
  close. One private buffer: no earlier than the previous publication
  **start** (or zero initially). The next buffer cannot begin until
  this one enters publication. Track scheduled preparation and
  publication work, overlap, wall time, and unserved frames. Report
  fresh maxima in ns, not rounded speedup labels.

| Mode | Contract |
|---|---|
| Solo | One position per wave; permit one private successor, server-owned inputs. |
| Cut | Original Mix: wait for the entire group, then serialize all work and the step; at most one hot member. |
| Fold | Like Cut but allow every already-known hot operation in FIFO order in one wave. |
| Stream | Begin known work as each job is ready, no overlap with the previous publication. |
| Pipeline | Stream with one disposable successor. All hot commands already known at their own readiness. |
| Public | Pipeline, but each hot job must wait for the preceding hot job's final close. |
| Client | Public plus the preceding 8 µs reply before input exists. |
| Turn | Client plus 16 µs of client/return delay per dependency. |
| Mixed | Pipeline, except hot ordinals 4,8,12,… (zero based) require the preceding hot reply plus the same 16 µs. |
| Free | Optimistic bound for known jobs: keep readiness, capacity, cross-lane fence and fixed publication; charge no serial work. |

In Client, Turn and Mixed keep the original **reservation** time,
byte commitment and deadline, not a fiction that every client input
already exists. The dependent input becomes usable at the later of
ordinary readiness and the specified reply plus turn. A different
external response may choose a different command. Never postpone the
deadline to hide the wait. These are distinct workload contracts;
only Cut purports to reproduce the literal Mix rule.

## How to challenge the prices

Search the largest feasible integer step separately per contract.
Keep zero-delay impossibilities. Record a concrete schedule at each
winning boundary and at the 32 µs probe when feasible. Compare also
8, 16 and 64 µs. Check the boundary and one ns more or impossibility
at zero using a different recurrence, and use a small exhaustive
oracle including idle time. Recheck every witness, dependency, byte
credit and deadline. Do not discard a later current close if it
preserves an earlier client input. Bound work and fail explicitly
if the exact search cannot finish.

At 32 µs also run causal controls for Pipeline and Turn. From the
previous publication start, prepare eligible FIFO heads in deadline
order, bulk first on ties. Fill to width or flush when no head is
ready and publication is free, optionally waiting up to 32 µs from
the first prepared member. Continue immediately on a ready head,
and never wait for an unseen input beyond that timer just to fill.
The caller need not foresee future jobs. Record misses even where
the offline schedule fits. No machine learning unless a permitted
signal and credible benefit survive the mandatory work.

Intersect each primary schedule verdict with its own 019 ledger
row at 2 and 10 PB. Keep all six placements, raw and measured
payload fractions, both link prices, and all read profiles.
Do not substitute cold capacity for an irreversible hot step.
No transfer cost projection from an unrelated primary calendar.

## Try to falsify the shared boundary

Exercise generated, durable local files for Solo, Log and Image.
Use the same transaction oracle and ordered logical outcomes.
Require distinct positions, private hot reads, intersecting empty
observations with an abort, a read-only result, multi-key changes,
exact retry and identity mismatch, current withdrawal and a stable
transaction feed. Preserve the earlier snapshot on a private branch.
Distinguish a matching pair of closed commands from **two** possible
client continuations that are indistinguishable before release.
Do not supply a future client input in a staged candidate.

Use three trusted local voter identities with two required, synced
files and a single writer at a time. Cut the publisher at preparation
only, one acceptance, majority acceptance, matching installation,
and a reply with an uncertain delivery. Exercise a second takeover
with a different missing voter and the first coordinator gone.
Recover from surviving authority, not from the generator or the
client observation file. Check the earlier proof or highest accepted
proposal, not just the terminal state value. A minority is neither
authorization to reply nor proof of abort. Reject wrong parent,
incomplete coverage, premature output, stale policy, stale votes and
partial installation. A changed predecessor must invalidate dependent
private work. Count actual replay, manifest, candidate, sync and
installation work. Compare served/recovered history to an independent
scan. A local witness is not a remote durability measurement.

**Stop** on lost or invented exposed work, over eight uncertain
positions, a missed barrier or an unjustified transfer. Reject
universal deployment if any required operating profile fails. Where
the ceiling fails, identify the dependency that has to change,
without deleting the requirement.
