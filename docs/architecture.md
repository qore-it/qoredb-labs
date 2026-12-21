# Architecture and decision record

## Development and research in QoreDB Labs

The **product** (`qoredb`, `qoredb-cli`, `qoredb-storage-ml`) owns data, durability,
query meaning and physical actions. **Goal optimisation** (`qoredb-goals`) owns
experiment declarations, evidence checks and comparisons. It may use or improve a
research agent but has no product authority. There is no runtime dependency from
the engine to the research loop, and the research loop cannot select a commit
profile, approve a database cut or publish storage changes.

The [product contract](contract.md) and [query semantics](query-semantics.md) come
from the previous work. The two prototypes remain reference implementations and
sources of counterexamples; no code, on-disk compatibility, performance promise
or acceptance is inherited. The [multi-PB profile](baseline-multipb.md)
requires G01–G09 together on one authoritative history.

## Source handoff to QoreDB

Version control already stores the source. Instead of duplicating it
or distributing a Labs build, [the registry](source-registry.md) names
the exact revision and evidence. The source entry necessarily follows
the revision it describes. Production builds from that revision, retains
the toolchain and provenance, and records operational facts in its own
journal. A single shared writable file would mix trust boundaries. Two
independently controlled chains join on the source entry digest, so
either owner can replay the same public metadata without accepting new
writes from the other. Retain trusted heads outside the journals.

## P001 — separate a release candidate from permission to run it

The [ordinary release line](production-releases.md) keeps one Linux
authority and offline recovery. The [audit](../crates/cli/src/release_audit.rs)
streams a bounded main history and identifies the executable. A private
review packet binds the **external** binary digest and regression bytes
to a registered source and plan. The independent [release gate](../crates/goals/src/release.rs)
checks the restore drill, absolute limits and scoped field evidence.
The operator owns trust, signing, rollout and rollback. No packet can
turn a local check into a product qualification, or start a server.

The existing store is the control. Absent a real capacity or recovery
failure on the intended workload, do not replace its format, change
durable ACKs or enable experimental defaults to fit the smaller target.

## D077 — a durable queue is authoritative until verified replacement

The [custody model](../crates/goals/src/tournament/protection/handoff.rs)
requires the bytes, authority and address of each surviving acceptance.
With independent loss of an ingestion site, a detached acceptance
needs at least two protected sites. These still represent a single
voter. A volatile directory can invalidate an otherwise intact copy.
Verify publication and release reader pins before reclamation.

An undrained queue can exceed the takeover window only for directly
usable installed history. Two raw eight-position windows needing replay
are already too many. [D077](research/protection-077.md) charges stock,
recovery during growth and one physical service across the protected
duties. The [decision](research/protection-077.json) retains append
as the first control and blocks deployment pending matched evidence.

## D076 — distinguish a completed transfer from an order decision

A fixed prefix cannot encode which external request was selected after
a read. The [recovery compiler](../crates/goals/src/tournament/choice/channels.rs)
derives one extra label per voter from the conflicts across possible
future observations. A completed fragment can reduce that label; an
in-flight fragment cannot. The label is meaningful only with its bound
instance, order, authority and checked surviving contents. Removing the
last required fragment must block reconstruction, never supply a guess.

The [decision](research/choice-076.json) retains the joined log. Two
half-width fragment confirmations can cut the final payload in half
but cost an additional serial protection and temporary stock. An ordered
policy rejection still has a recoverable receipt even when no document
is emitted. The research codec is not on the production path.

## D075 — separate what is protected from what can run concurrently

The [graph compiler](../crates/goals/src/tournament/obligations/graph.rs)
emits operations for actual input, verified predecessor, state evidence,
validation, protection, application, delivery, retry and renewal. Only
an immutable, authorized, closed input ballot can race its private
validation. A prepared outcome cannot precede its own calculation.
Two durable acceptances and two matching, bound validations must join
before application. Neither a private result nor a vote grants a read
or ACK. Reconstruct after a crash even if private results disappeared.

An immutable predecessor pass may feed two projections at the same
voter, not an independent voter. Prepared effects may supply the
corresponding materialized images, not a different cut. Missing
primary and backup together means wait. The [decision](research/obligations-075.json)
retains both shadowed controls; [conditional ordering](research/obligations-075.md)
does not change the database's voting protocol.

## D074 — generate validation and recovery programs together

The [tournament](research/tournament-074.md) compiles two local
evidence producers, a recovery expression for each, a scheduling
choice, a protected object and a serving path. Ordered inputs
must still reconstruct the actual outcomes; two prepared owner
fragments must agree on one closed result. A lost or stale owner
is not an empty key. Read-only transactions, writes, conflict and
uniqueness failures are distinct outcomes. The [interpreter](../crates/goals/src/tournament/protocol.rs)
does not call the expected-answer oracle to make decisions.

Only the reference engine handles actual durability. The neural
model is an offline proposal method. It has no access to live data,
permissions, commit or deployment. A mechanism that appears cheaper
only because the accounting assumes independent backup service
must also survive loss of that service or report unavailability.
The [decision](research/tournament-074.json) retains competing
architectures and rejects promotion on the current prices.

## D073 — an address locates a value; it does not authorize a read

The [addressed courier](../crates/engine/src/quorum/parcel/source.rs)
shares immutable input strings with member 0, checks and transfers
actual copies to both remote targets and retains the source through
retirement. Local receipt 6 is distinct from data transfer 5.
Canonical ballots retain the exact input, digest and verdict, not
a pointer to process memory.

`indexed::Serving::Fields` builds a private table of at most 32
48-byte entries per window from verified canonical inputs. A
[field](../crates/engine/src/quorum/indexed/online/fields.rs)
binds request, group, ordinal, key, time, offset, length and edit
bytes. Only committed routes survive binding. The directory must
agree with the applied page; neither table nor field digest proves
authority. Fresh confirmation, term, full cut, actor, policy and
prior/next Follow authorization remain mandatory.

On covered reads the [wire path](../crates/engine/src/quorum/replica/local_read.rs)
copies checked edit tokens directly into an owned response. It
returns no private page or reusable grant. Missing active data is
corruption; unsupported histories use the ordinary checked service.
No change to default serving, voting, persistence or the ACK barrier.
The [decision](research/address-073.json) retains this as a control,
not a qualified replacement for materialization.

## D072 — prepare only facts that survive a change of verdict

`indexed::Serving::Stream` is opt-in on the same bounded Complete
path as D071. At Offer the [writer](../crates/engine/src/quorum/indexed/record.rs)
feeds each canonical chunk to storage in memory and to two digest
states. Private [per-input features](../crates/engine/src/quorum/indexed/native/prepare.rs)
contain tentative document lengths and term signatures, keyed by
request ID and digest. They are neither decisions nor read coverage.
At Publish, after recheck and durable acceptance, match those bindings,
discard noncommitting groups, validate key routes and choose final
widths over committed groups. Late `Native` constructs the same
metadata from bound input instead. Activation checks the selected
page, body, pair and receipts. Uncovered histories retain the
ordinary view. No change to the default voting or ACK path.

The [handoff search](../crates/goals/src/convergence/causal/handoff.rs)
distinguishes a rotating responder pair from changing membership.
A preceding eight-position gap plus a new eight-position acceptance
can exceed recovery even before both votes arrive. Require completed
installation before either vote. A lone older rival may survive on
the leaving member. Keep the actual accepted term and predecessor
with the complete value. A synthesized observation is not an election.

`Replica::audit_construction` and `audit_terminal` are trusted
diagnostics on applied history, not client endpoints. They expose
raw generated input and must be protected accordingly. The verifier
regenerates each Q71R envelope and checks the actual Complete ledger
separately. The [decision](research/causal-072.json) preserves early
construction as a control; the whole path still missed.

## D071 — one indexed representation, two different trust boundaries

The [native decision](research/native-071.json) keeps the existing
quorum as the only authority. It adds three experimental capabilities:

* [Synthesis](../crates/goals/src/convergence/native/synthesis.rs)
  rejects feature sets that cannot distinguish incompatible replies.
  A second search compares proof placement and replay obligations
  at every modeled interruption. On an addressable root an atomic
  predecessor fold preserves an eight-position tail; an ordinary
  replay-only root can still owe sixteen. A final seal is required.
  A safe result in this finite language is not a consensus proof.
* [Closed transition files](../crates/engine/src/quorum/indexed/native/tape.rs)
  bind each original D048 record to its predecessor, voter, search
  metadata and final seal. The supplied anchor, not a file scan,
  identifies the selected history. A private extension must start
  at the exact old prefix and stay within the combined position cap.
  These files are produced from audited decisions; they are not votes.
* `Serving::Native` adds an optional current search route to the
  D068 voter. It builds term coverage from committed inputs only and
  checks the selected body at activation. Candidate pruning uses
  sorted term fingerprints and exact verification with the global
  corpus statistics. Queries still need the ordinary authorization
  check against the current head. No unsupported request is answered
  from the partial index. On incompatible writes or term changes
  the ordinary view remains the control.

The [measured comparison](research/native-071.md) supports testing a
causal live constructor. Neither the single-write schedule nor the
generated guard table replaces the existing acceptance protocol.

## D070 — persist search coverage and separate observation from authority

`Replica::enable_search_frontier` opts a Complete voter into a
different **derived** tile format at a closed prefix. The
[block](../crates/engine/src/handoff/branches/block.rs) keeps the
version, previous version, event time, live length and corpus counts.
Its checksummed marker distinguishes omitted postings from an empty
inverted index. Ordinary blocks keep their existing encoding. A
subsequent update cannot make partial postings complete by adding
only the new terms. The flag on a stored block survives reopen;
the writer opt-in is local to the open view.

The [reader](../crates/engine/src/handoff/branches/query.rs) uses
postings only on fully covered tiles. It resolves the remaining
visible versions through the same checked document path as temporal
queries, applying current policy before ranking. Both contribute
to one corpus. Absent terms still require coverage. Missing data
cannot yield an empty successful page. The acceptance ledger,
branch pins, outcomes, historical feed and eight-position bound
are unchanged.

`Replica::enable_activation_receipts` adds a single optional
[observation slot](../crates/engine/src/quorum/replica/closure/observation.rs)
per Carry voter. On inline application it records the checked vote
frame's actual sequence and size, member, configuration, term,
applied head, proof and serving debt, and retirement counters.
`take_activation` consumes it once at the matching head before
drain. Missing, overwritten or stale evidence invalidates observation,
not the underlying decision. No read or ACK depends on the slot.

The [v2 evidence checker](research/lifecycle-replay.md#why-the-physical-replay-is-mandatory)
reads the sealed seed and closed history stores independently of the
engine. It binds membership, domain and starting frames to the seed,
compares votes and proofs with the reconstructed history, and measures
the stored frames directly. Agreement between trace and observer
alone failed two adverse tests. No checker result authorizes a write.

The [comparison](research/lifecycle-070.md) rejected promotion:
16 projection overruns, 18× the search group fetches, no deadline
fit. Keep the full index as control. Compare persistence dependencies
before more work on encoding. [Decision record](research/lifecycle-070.json).

## D069 — separate the vote representation from the authorization exchange

`Leader::elect_layout` makes two changes independently selectable for
trusted Complete voters. `Leader::elect` keeps both off.

* [Canonical slices](../crates/engine/src/quorum/indexed/slices.rs)
  carry the ordered inputs of an eight-position InlineSeal offer.
  Each receiver verifies the padded digest, exact coverage, domain
  and canonical encoding. The immutable input bytes feed the
  online directory and the original atomic vote write. The verdict
  is chosen only on the actual parent. A `Q69:` value contains the
  verdict, slice digest and canonical input. [Recovery](../crates/engine/src/quorum/replica/layout.rs)
  checks the slice and reconstructs the command against the expected
  previous and next heads. The directory remains term-local.
* A [joined current View](../crates/engine/src/quorum/service/layout.rs)
  combines confirmation and authorization in a fresh majority round.
  The answer binds the actor, branch and request number to the
  applied head, policy, term, configuration and responder. No pending
  vote may answer. Historical queries and the closed pending group
  retain their original procedure. A view is not a future read grant.

The [decision](research/layout-069.json) keeps both changes opt-in.
Smaller vote values increased measured stored frame growth; no
treatment added a common price. The existing majority acceptance,
majority application, recovery bound and ordinary store are unchanged.
The next comparison must include actual projection growth and
separate audit work from publication dependencies.

## D068 — prepare input bytes early, select the directory only on application

The [indexed format](../crates/engine/src/quorum/indexed/record.rs)
now separates the padded input body from its decision page. An
InlineSeal voter can prepare canonical slices at Offer. A successful
Publish binds the actual predecessor, positions, verdicts and keys
after durable acceptance. The resulting directory is still private.
LearnRun checks the selected membership, matching receipts, page and
applied head before installing the local index. The leader still
requires majority application before ACK.

The [online projection](../crates/engine/src/quorum/indexed/online.rs)
is an optional, term-local lookup over at most three complete windows.
Current-term confirmation, exact branch authorization and the policy
gate precede any direct point or complete-window Follow. Unsupported
queries use the normal view. Incompatible history, changed policy,
loss of the selected prefix and turnover retire the projection.
Corrupt selected input fails closed. Recovery uses the original
ledger; the local directory cannot vote, select a history or survive
as an unverified grant.

The [study](research/online-068.md) checked both serving paths
against the scalar history, the same physical delivery audit and
the D048 byte format. Both still pay for the ordinary projection.
The [decision](research/online-068.json) keeps the materialized
control. Faster data calls alone did not meet the complete budget.
Compare a common layout and fresh authorized cut without dropping
any of the verification or publication obligations.

## D067 — deliver one immutable offer without changing the vote

`Network::broadcast` takes a logical packet and an explicit member
list. The default addresses independent copies and calls `scatter`.
The [experimental Courier](../crates/engine/src/quorum/parcel.rs)
instead encodes one InlineSeal Offer. It holds a bounded source,
binds each copy to the recipient and round, verifies and decodes
each received body, then uses Resident to execute the original
voter operations. Push sends directly. Fetch sends a notice first;
an absent request is never a vote. Release requires terminal handling,
not cancellation. Stale source tickets cannot name a replacement.

Clean current-term checks use a fixed representation. Additional
status, including an outstanding acceptance, keeps its full original
meaning. A compact status cannot grant another read or replace the
term, authorization, acceptance or application checks. No address
or local ticket is a remote identity proof.

The [independent verifier](../crates/goals/src/order_check/delivery.rs)
reconstructs physical transcripts and checks the same logical quorum
histories, indexed outcomes and retries. The [decision](research/delivery-067.json)
retains push as a comparison only. A voter that fetches before going
silent removes the apparent traffic advantage. No live clock fit;
compare constructing and serving the authoritative indexed outcome
online, rather than recreating it only after delivery and recovery.

## D066 — keep completion debt until the last terminal result

The opt-in [Owner](../crates/engine/src/quorum/service/owner.rs)
admits a single fan-out. Every accepted ticket binds a local session,
round and voter. Post before collecting, accept completions in any
order and return results in caller order. A terminal absent reply
is distinct from a poll that found nothing. A partial submission,
timeout or dropped handle requests cancellation, **not** rollback.
Unfinished tickets exclude direct sends and new rounds. Discard late
results on drain; fence on corrupt or stale completions. The leader
still checks the vote, term, applied state and authority.

[PollPeers](../crates/engine/src/quorum/service/owner/peers.rs) uses
one bounded inbox and outbox per voter. It cannot interrupt a voter
already executing. A cancelled acceptance can still be durable and
must be adopted on election. This is a trusted local transport, not
an authenticated remote protocol or a guarantee of bounded shutdown.

The [trial](research/owner-066.md) verified three new live histories
separately from the matched transport measurements. The
[checker](../crates/goals/src/order_check/owner.rs) rechecks D065,
ties every replay to its original frame set and charges creation,
collection, idle polling, transport tags and the inherited cold work.
The [decision](research/owner-066.json) rejects continuous polling:
it reduced elapsed time but failed both the serial and CPU budgets.
Keep the accounting API experimental and compare how confirmations
and immutable publication bodies reach independent voters.

## D065 — make voter dispatch explicit without moving authority

The [experimental leader](../crates/engine/src/quorum/service.rs)
assembles one typed packet per distinct voter. `Network::scatter`
returns an ordered slot for each request, including absent replies.
The leader, not the transport, validates membership, configuration,
term and response semantics. The default still creates scoped threads
per round. [Resident](../crates/engine/src/quorum/service/resident.rs)
keeps three lanes ready within an explicit thread scope. It admits
one round, uses a private reply channel per job and drains submitted
jobs on partial enqueue failure. A failed proposal can still have
reached durable storage and remains uncertain. Closing joins workers;
there is no implicit timeout or cancellation of a blocked peer.

The [runner](../crates/reference/src/dispatch_order.rs) first exercises
real InlineSeal publication, application, delivery and recovery. It
then uses the exact fan-outs for isolated dispatch to predecoded
replies. No such reply goes to a leader. The [independent checker](../crates/goals/src/order_check/dispatch.rs)
reconstructs the selected records, compares both arms and prices the
actual rounds against D063 and D064. A verifier pass is not a clock fit.

The [decision](research/dispatch-065.json) retains the API for
comparisons. Resident execution lowered measured dispatch but did
not meet the serial budget even without real peer work. Test a
different ownership and completion path. Neither worker policy is
a deployment recommendation.

## D064 — combine repair contributions upstream and confirm pending starts together

Keep the indexed authority and exact scan as the [comparison
control](research/upstream-064.md). The experimental quorum API
`Leader::begin_group` takes a closed list of one through eight starts
for a single actor and branch. A fresh current-term confirmation covers
that call only. Each ID receives its own checked read at the same
authorized view. A changed or missing answer fails the whole call.
Observation, vote, majority application, recovery and retry remain
separate obligations. Sequential `begin` keeps its original semantics.

The [research transport](../crates/goals/src/convergence/upstream/relay.rs)
applies the existing six-helper Array8 operator directly, at one helper,
or in two partial sums. The receiver requires the authorized source,
contributor roster, version and final manifest. No partial becomes
history or a readable target. The [service calculation](research/upstream-replay.md)
charges helper receive plus transmit, aggregate switch, destination,
compute, scratch and retries. Neither the transport nor the modeled
topology is a new ordinary-store format.

The [decision](research/upstream-064.json) distinguishes two deployment
constraints. The destination may fit if other links carry the extra
traffic, but a common cut still fails. A group already present may
share confirmation, but the original caller misses the 32 µs probe.
Test the actual serial dependency before selecting hardware.

## D063 — count the traffic at the replacement site and the calls around each ACK

The [finite service study](research/finite-063.md) keeps indexed authority
and charges a single allocation for both term distributions, loss and
growth. The previous steady clock remains a control. It cannot replace
the actual caller chain. The verifier reconstructs the committed payloads,
checks every framed exchange, and compares eager and secondary postings
with exact scan at every prefix. A missing or unusable representative
requires authorized fallback, not an empty answer. The probe is research
code; no engine format, visibility rule or ACK changed.

The decision lane is separable only because repair does not consume it.
The ingress lane is **not**: in the shared case the maximum ordering rate
and the site's repair traffic use the same budget. An independent
[boundary calculation](../crates/goals/src/convergence/finite/diagnostics.rs)
rules out the entire shared menu at 10 PB. The [decision](research/finite-063.json)
therefore rejects more selector tuning. Compare direct repair with
reconstruction upstream of the constrained destination. Count all helper
traffic and failure dependencies. Require a separate proof of any claimed
read overlap, with current-term barriers and caller order intact.

## D062 — compare whole architectures before another repair change

Keep the contract and existing implementations. Change how we
choose the next experiment. A [convergence plan](research/convergence-plan.json)
binds the workload and admission protocol, mechanism choices and
[source notes](research/convergence-sources.json). The planner
uses one order, serving layout, placement and recovery policy per
candidate across all environments. It cannot choose the winner of
each phase and call their combination a working database.

* **Authority:** keep the indexed outcome stream. Compare
  partitioned validation with a common prefix and a protected
  deposit followed by a durable reference. No path gets a smaller
  failure obligation or additional uncertain positions.
* **Serving:** compare eager indexing with a protected secondary
  that pays for catch-up, a second durable payload and a no-index
  scan. A missing term, a missing copy and missing permission are
  not interchangeable.
* **History:** let repair granularity differ from the unit used
  for indexing and retention. Compare grouped reconstruction with
  separately addressable units, pricing directory growth, staging,
  transfer, validation and selector pressure on each side.

The [solver](../crates/goals/src/convergence/search.rs) records
actual constraint violations separately from ideal interventions.
The [audit](../crates/goals/src/convergence/audit.rs) proves that
each paid byte fits and that a short repair could not buy one more
byte under the given priority. The acquisition learner only proposes
which simulated designs to inspect. It does not execute storage
actions. The [deployment adapter](research/convergence-deployment.md)
invokes a pinned external reference on generated data, not an
arbitrary command from a plan or paper.

[Decision](research/convergence-062.json): no joint model fit.
For the baseline, a new clock alone or an independent repair lane
alone is insufficient. Keep the verified readback owner as a control;
seek a finite joint service price before further refinement. Retain
Native and deterministic compression as the local controls. Neither
the modeled alternatives nor their hardware are deployed by this change.

## D061 — pin a standby without holding the global lease

The [D060 pool](#d060--reserve-one-pair-through-the-bank-switch)
admits a pair for two individual selections only if it can pay for
**both** cleanup jobs. The pair still holds the sole writer
reservation. Either member can publish once ready without taking
the other member's slot lock. A single-role ticket retains only its
own displaced holder, observer and exact file set. The two-role
path still publishes one marker and produces one ticket.

The [verification split](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/stage.rs)
separates the file read from its authority to change the serving
view. Under the lease, validate the volume observer and next banks,
arm the standby watch, check the root against the pinned layout and
open the replacement pack and any key file with the required
identity and alignment. The verification object borrows the staged
root, **not** the live selection. It reads the same bytes, checks
the root copy, verifies the layout and checks its watch and holders.

`Held` keeps the global lease through that work. `Pinned` drops it
before the first block. Actual application readers still drain at
the switch. Neither path releases the target reservation or the
standby watch. Reconstruction from donors still needs a live lease.

**A successful private readback is provisional.** The
[selector](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/pair.rs)
checks the current grant, original volume observer, staged holders
and standby watch before staging the marker and again after draining
readers. It derives the next selection from the **current** banks.
A disjoint cut can issue a new grant without changing a peer's
observer. A same-volume change, even to a non-donor, cannot. Explicit
revocation cannot be undone by completing a read. Abandoned staged
files remain recovery obligations.

The [observations](verification.md#standby-readback-isolation--2026-12-19)
support private readback for urgent progress. Keep the joint cut
when both repairs are ready. This is a narrower verification lease,
not multiple independent pair writers or a new transaction protocol.
The ordinary service does not use the experimental owner.

## D060 — reserve one pair through the bank switch

Keep one [D059 claim](#d059--retain-the-slot-claim-through-cleanup)
per target pair from preparation through directory sync. The
selected and inactive banks exchange roles. The inactive one
holds the successor before the switch and the predecessor after
it. There is no third bank and no moment when another preparer
can take over either name. The pending marker is separate.

The experimental [station](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/retire.rs)
now distinguishes the number of target reservations from the
number of simultaneous cleanup jobs. D059 `Combined` still limits
both to two. For the [admission comparison](research/admit-order.md):

| Policy | Max target pairs | Max cleanup jobs | Two jobs still outstanding |
|---|---:|---:|---|
| `Split` | 3 | 2 | Prepare a disjoint third pair, but refuse publication before writing `NEXT`. |
| `Pool` | 3 | 3 | Prepare and publish that pair without waiting. Refuse a fourth. |

The sole writer reservation prevents another selector from taking
the observed capacity. A worker that takes its payload does not
free a claim. Recheck the queue, failure state, epoch and target
conflicts at publication. Retry using the original prepared files,
not a new name lookup. Revalidate both workers' volume observers,
file identities and current authority before switching. A failed
worker blocks admission even if another job subsequently finishes.

The restart bound is twice the target-pair count, **not** twice
the cleanup limit. A waiting pair can leave two staged roles on
disk alongside four displaced ones. Reopen from the externally
selected marker, reacquire all live files and reconcile inactive
banks before reuse. Neither an old grant nor a queued claim survives.

Keep `Pool` as the early control. Even charging its larger worst
case for handles and observers, [both calendars covered the same
cases](verification.md#bounded-repair-admission--2026-12-19).
That does not make their memory requirements or failure behaviour
identical. This is an opt-in physical study, not an ordinary-store
change or evidence that independent preparation lanes exist.

## D059 — retain the slot claim through cleanup

Keep the [D058 shared cut](#d058--share-one-selection-for-ready-disjoint-repairs).
The [retirement trial](research/retire-order.md) changes which worker
finishes reclamation. It does not change authority over the history,
application access, commit acknowledgement or erasure.

1. The [station](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/retire.rs)
   accepts a pair of live roles on different volumes. Reject any
   overlap with an unresolved `(volume, role)` and stop admitting
   work at two pairs, including jobs already taken by workers. Keep
   one preparation reservation at a time. There are still only two
   bank names per role.
2. Before changing the marker, pin each displaced directory and
   its exact single-link, read-only files. Match the pack to the
   serving handle. Publish and deliver the new grant as in D058,
   then hand the old holders, observers and **exclusive claims** to
   a one-use cleanup ticket while the selector is still reserved.
   Inline settles before releasing the reservation. Queued can
   release it first. A ticket gives no read or publication rights.
3. A worker takes its payload without freeing its queue entry.
   Release the old serving handles and observers, then validate
   both [file sets](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/retire/claim.rs).
   Before each directory-relative unlink, check the cleanup epoch,
   current live selection, inactive bank, directory identity and
   file stamp. Keep the claim until both directories are empty and
   synced. An unrelated publication may change the grant, but cannot
   reuse the claimed slot. Explicit revocation invalidates cleanup
   authority before another unlink. A failed job does not restore
   capacity.
4. No ticket survives restart. Require an externally expected
   marker and full reacquisition. Discover at most four inactive
   slots, including partial stages and partial cleanup. Reconcile
   before admitting another repair. An older one- or two-slot owner
   cannot take over a larger backlog.

The exclusion rule, not a pathname or a pre-unlink stat, prevents
managed reuse during deletion. The private local XFS assumption
remains essential. There is no claim of protection against a writer
outside the owner or of immediate physical space reclamation.

The [result](verification.md#bounded-retirement--2026-12-19) supports
releasing the selector, but the reservation still starts too early
to support the required rate with only two outstanding pairs.

## D058 — share one selection for ready disjoint repairs

The [paired trial](research/pair-order.md) keeps [D057's standby
protocol](#d057--verify-before-draining-readers) and changes the
number of prepared targets. Two workers can reconstruct, sync and
verify different slots concurrently. They cannot publish competing
markers. This is a physical selection over one closed history,
not a way to batch or acknowledge transactions.

* [Reserve](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/pair.rs)
  two distinct targets on one live grant. Bind each to the identity
  of its volume's active observer. Include **all** its selected
  holders, not just the three donors. Keep the candidate under its
  own observer through publication. No selector is written by the
  preparation workers.
* One writer can select either ready member or both together.
  A shared cut needs distinct volumes. An unready or damaged
  candidate cannot force the other to wait for it or silently
  join the cut. A cut over two roles advances the marker once.
  Commit neither in memory if publication becomes ambiguous.
* For separate selections the writer must use the new grant
  after the first publication. A preparation survives only on an
  unchanged volume with the very same observer, healthy serving
  state and continuously checked candidate. Neither equal file
  contents nor a recycled bank name suffices. Changing even a
  non-donor on that volume requires fresh work. Explicit grant
  rotation is not permission to reuse a pending repair.
* Check the pending page, drain old readers and recheck before
  publication. Install all selected handles under exclusion and
  deliver one fresh grant before removing displaced files. The
  reservation blocks other writers and cleanup. After interruption,
  reacquire the exact external selection and settle up to two
  outstanding slots before another reservation. The one-slot
  opener still refuses a two-slot backlog.

The [result](verification.md#paired-repair-selection--2026-12-18)
favors one cut when both repairs are ready. It does not justify
waiting to form a pair. The selector is still occupied after
readers resume, while watches, handles and old files are retired.

## D057 — verify before draining readers

Keep [D056's](#d056--transfer-the-verified-replacement) three donors
and single readback. Instead of replacing a serving pathname, give
each role **two fixed slots**. The [experiment](research/overlap-order.md)
compares identical work in two orders. Late verifies under exclusion;
Early verifies the inactive candidate while the old view still serves.
This changes physical custody only, not the transaction or retry path.

1. [Prepare](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/stage.rs)
   the next pack from authenticated donors. On the first three
   roles rebuild the colocated key and root files too. The candidate
   has its own observer covering the next selection. Never rename
   a payload after readback. Damage to a standby alone need not
   invalidate the serving view.
2. The [exchange](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap.rs)
   closes admission before waiting for pinned readers. A reader
   already inside can finish. Recheck the old grant, marker, candidate
   and retained coverage. A slow reader can delay publication; a
   timeout is not evidence that it has released its files.
3. As with the [reference catalog](../crates/reference/src/catalog.rs),
   publish a [specific selection](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/selection.rs),
   not the highest observed number. Sync `NEXT`, check its contents,
   rename to `ACTIVE`, sync the directory and check the installed
   page. Bind the turn, masks and slot bits to the exact domain,
   epoch and ordered roots. Install the checked handles and observer.
   If the preferred key copy changes, it must be the verified one.
4. Make the fresh grant available **before** removing the displaced
   files. Never resurrect the previous grant, even if the slot name
   is reused. One staging lane and at most one outstanding inactive
   slot bound the debt. No new repair until it is cleared. An
   ambiguous publication requires full reopen against an externally
   expected selection; a marker alone cannot grant authority.

The [measurements](verification.md#standby-repair-and-retirement--2026-12-18)
support Early for service interruption but not faster complete
repair. No single lane met the modeled demand. Parallel staging
cannot assume multiple proofs made under one grant will survive
the first selection change.

## D056 — transfer the verified replacement

Keep [D055's withdrawal rule](#d055--fence-the-reader-before-changing-a-volume).
The [custody trial](research/custody-order.md) narrows the physical
change to one pack in a closed 3+2 volume. It neither publishes a
transaction nor changes the selected history. The ordinary store's
[repair path](../crates/engine/src/tier/mirror.rs) checks staging bytes
and installed identity. Here the readback is **after** synchronising
the replacement and renaming it. The reader receives the actual
checked handle, not the name, inode or a saved receipt.

1. Under the live grant, authenticate the selected root and three
   surviving donors. Reconstruct the target page by page without
   using its old contents. Verify each segment, then write, sync
   and close a private candidate outside the watched tree.
2. [Isolate the target](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/custody.rs)
   under the exclusive lock. Overlap a temporary observer for
   retained files with the original one before revoking readers.
   Only then rename the replacement and sync both directories.
3. Arm the final observer before releasing the temporary one.
   Authenticate the complete replacement through its direct-read
   handle. **Full** also reads and verifies the selected key table
   and any surviving pack not already checked as a donor. **Live**
   keeps their original verified bindings, conditional on uninterrupted
   observation, matching stamps and exclusive management.
4. Recheck the alarms and bindings before and after moving the
   verified handle into the ordered set. Issue a new grant only on
   success. A dropped transition leaves service paused; failed
   readback or installation retires the binding. Reacquire the whole
   chain on restart. No readiness or ownership transfers by digest.

The fast path cannot change the selected key/root copy or recruit a
missing donor. A repair with too few other roles or a different copy
requires another acquisition, not a weaker proof. The [result](verification.md#live-repair-custody--2026-12-18)
supports retaining covered files, but rejects serial withdrawal
through readback at the modeled repair rates on this host.

## D055 — fence the reader before changing a volume

Keep D054's `Chain::point` and its full pre/post holder checks.
The [alternative owner](../crates/engine/src/quorum/indexed/generation/sector/volume/fence.rs)
uses the same ordered roots, exact search and authenticated body
reads. What changes is **who excludes a writer**. One custodian must
control every mutation, including permission changes, in a private
local XFS tree. No outstanding writable handles or mappings are
allowed. Read-only modes alone cannot ensure this.

1. Arm each volume before acquisition. Verify the complete selected
   chain, then issue a process-local grant. A reader holds a shared
   lock through resolution, checking its grant, the root binding and
   aggregate alarm both before and after. This includes misses. The
   grant identifies a live view, not a user's right to see a record.
2. A managed writer must take the exclusive lock, draining readers
   and withdrawing the old grant **before** touching the volume.
   Rotation can revoke access without changing any bytes. A switch
   belongs to one owner generation; losing it leaves service paused.
3. To renew, arm a fresh observer for just the withdrawn volume.
   Keep the sibling observers. Require the same root digest and
   verify every segment of every selected pack and key table before
   retaining the in-memory indexes. A failed rebind retires the
   owner. Restart needs full acquisition; no receipt revives a grant.

The [alarm](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/alarm.rs)
also catches unexpected local changes. Never drain and declare a
queue clean. Readiness, overflow, lost observation or a changed root
invalidates the view. Silence does not order a writer, establish
coverage or protect against unmediated writes. There is no timeout
lease, distributed revocation protocol or new authority over commits.

The [trial](research/fence-order.md) supports the local exclusion
rule but [rejects](verification.md#fenced-volume-reads--2026-12-18)
a second acquisition pass on every new volume. Grouping observers
is a cost sensitivity, not an implemented storage layout.

## D054 — index complete volumes and resolve the partial cut

The [column trial](research/column-order.md) splits each retained
D053 history between two four-generation volumes. It does not
change the canonical decisions or publish new ones. The caller
selects the complete ordered roots, not a winning generation or
volume. No evidence crosses domains.

* [Open the chain](../crates/engine/src/quorum/indexed/generation/sector/volume/chain.rs)
  by binding the concatenated roots to the supplied digest and
  checking every segment, including global slot, request and
  predecessor continuity. Reacquire live holders after restart.
  Reject missing or swapped volumes rather than returning absence.
* [Summarise complete volumes](../crates/engine/src/quorum/indexed/generation/sector/volume/prefix.rs)
  with exact per-key time masks. Check the volume containing the
  cut separately, down to its last eligible slot. A complete
  earlier volume must beat the current candidate, not tie it.
  Choose at most one such volume from the earlier prefix and
  verify the selected rank against its actual records. Fall
  back to exact traversal if the span exceeds 32 ticks.
* Give the paid control and adaptive reader the same prefix.
  Keep sparse exceptions where they fit. Otherwise [transpose
  committed ordinals](../crates/engine/src/quorum/indexed/generation/sector/volume/columns.rs),
  storing exact key masks and time residuals once per distinct
  pattern. Charge the key table if a column is not representable
  or its directory exceeds the cap. Authenticate the winning
  body, including reconstructed slices, as in D053.

The [result](verification.md#cross-volume-temporal-columns--2026-12-18)
keeps the representation for suitable workloads. It rejects
extrapolating the full per-query holder walk. Neither summary
nor dictionary grants current authority or audit credit.

## D053 — select across eight generations in one verified volume

The [directory trial](research/directory-order.md) removes D052's
supplied generation, not the externally selected volume. Capture
one continuing Guarded history per variation profile. Every
eight-position quorum window is decided before cold construction.
Do not wait for another group to acknowledge a transaction.

* [Group closed segments](../crates/engine/src/quorum/indexed/generation/sector/volume.rs)
  by concatenating the corresponding 3+2 packs, route tables and
  root entries. Keep original page-stripe boundaries. Bind the
  ordered root sequence, epoch, generation count and domain.
  Slot numbers in receipts, tags, routes and predecessor links
  remain absolute. No later segment supplies missing prefix evidence.
* Reopen from the surviving files, validate every segment and
  reconstruct its original rows. Re-encode in order carrying the
  preceding committed version of each key. Reject reuse of a
  request ID as a new position, a changed prefix, broken carry or
  incomplete selection. Keep a live file binding per available pack
  and the selected key file. Mutation revokes that binding for the
  entire volume, including negative answers.
* The [directory](../crates/engine/src/quorum/indexed/generation/sector/volume/directory.rs)
  contains exact membership, byte offsets, the authenticated header
  and write counts. Reuse a repeated width pattern only after
  checking all positions. Optionally keep a key pattern, per-cohort
  times and a complete list of exceptions. Charge a key-sector
  lookup for each relevant segment where the bounded description
  cannot be built. Never discard an exception to meet the cap.
* Search backward from the cut. Latest can stop at the first
  eligible match. Effective can stop early at the requested time
  itself, not merely at an earlier time in a newer segment.
  Use global order to break ties and fetch only the winner.
  Negative answers require complete checked coverage at the cut.

The [comparison](verification.md#cross-generation-directories--2026-12-18)
keeps the same quorum path, full physical audit and restart checks.
It tests neither inter-volume selection nor a replacement for
current policy, erasure, logical audit or voter recovery.

## D052 — factor temporal routes without changing the history

The [comparison](research/route-order.md) rejects a perfect
single-copy foreground audit tracker as the solution for the
dispersed Guarded effective-time trace. Retain the full audit.
Instead, reduce the cost of **finding** the version in a selected
D051 history. This is an opt-in experimental reader, not a new
publication format or a change to the ordinary store.

* Open the original files under the same external selection.
  Verify the packs, reconstruct missing lanes, restore the ordered
  history and compare the rebuilt root and key file as before.
  Authenticate the source again against the selected header.
* The [resident projection](../crates/engine/src/quorum/indexed/generation/sector/projection.rs)
  accepts only exact repetition of slot widths, publishing bits
  and committed key order. Every repetition must have one common
  effective time among its committed values. Keep the signed
  minimum and pack the exact deltas. No sample, approximate
  membership check or public decoder can authorize a shortcut.
  If a smaller lossless description is unavailable, retain the
  original reader and charge the key lookup.
* Resolve partial final periods at the requested cut. Apply the
  time predicate before breaking ties by position and ordinal.
  Count rejected writes in offsets but not in visible keys. Use
  the same authenticated slot decoder for supplied IDs and chosen
  versions. Only the selected history from genesis is covered.
* The projected path keeps live file bindings, not the full
  in-memory directory or a cache of payloads. Replacement invalidates
  the reader, including negative answers. Reopen from the original
  authority; the emitted description is evidence, not a restart
  token. All stored routes, repair, physical and logical checks
  remain due. No previously read bytes earn audit credit here.

The [result](verification.md#factored-temporal-routes--2026-12-18)
changes the conditional cold-service comparison. It does not
prove the availability of a 512 B service, independent placement,
global key routing or the required decision latency.

## D051 — measure the read boundary and the lifetime of verification

Keep a directly readable indexed log, not a second source of truth.
The [sector trial](research/sector-order.md) consumes D050's
canonical rows. It does not replay new votes or change the current
read barrier, live policy, decision clock, durable ACK or exact retry.

* [Pack](../crates/engine/src/quorum/indexed/generation/sector.rs)
  the text, key, effective time, ordered predecessor and a tag in
  one 512 B unit. Keep rejected writes too, but never index them
  as visible. Share the base only within an eight-position group
  with identical cuts. Protect both values and controls with
  systematic page stripes and two parity roles.
* Replicate the root and the complete per-key route file three
  times. A selected root contains a membership bitmap and a
  write count and visibility bit for every slot. Rank the key
  to read one route sector. Filter by the requested cut **before**
  selecting the latest commit or the largest eligible effective
  time, breaking ties by order. The resulting version ID, or one
  already known, addresses a value via prefix counts including
  non-publishing inputs.
* [Acquire](../crates/engine/src/quorum/indexed/generation/sector/live.rs)
  only the supplied domain, epoch, code, length and root digest.
  Check every live pack and one complete route copy. Reconstruct
  the source rows, rebuild the index and parity and require the
  same root. An absent bitmap bit then proves absence **only**
  within this closed history from genesis. A missing or invalid
  route is not a negative answer.
* [Read](../crates/engine/src/quorum/indexed/generation/sector/read.rs)
  aligned sectors or containing pages on those same files. A
  missing lane requires `k` surviving slices and authentication of
  the recovered output. The tag covers the history, generation,
  type and exact address. Public test keys model tag size and
  computation; they are not a trust boundary. The pin and live
  file checks remain necessary.
* During one audit retain distinct, directly authenticated slots,
  read the holes and verify each surviving pack digest. No donor,
  reconstructed value, unavailable pack or stale handle earns
  coverage. Drop that evidence on restart. A reader that touched
  one sector of a page has not verified the other seven.

The [result](verification.md#sector-reads-and-audit-lifetime--2026-12-18)
separates host bytes, priced media, version lookup and the memory
needed to share verification. It rules out scheduling alone for
independently dispersed Guarded lookups on this representation.

## D050 — separate value access from the verification unit

The [compact generation study](research/value-order.md) builds on
[D049](#d049--mount-a-selected-archive-using-live-custody) but
replaces many short non-overwriting histories with a continuing
history per shape. The ordinary database, current-term reads, ACK
protocol and voter recovery budget do not change. This is an
offline `quorum` + `domain-trial` experiment.

* [Capture](../crates/engine/src/quorum/indexed/generation.rs)
  complete `InlineSeal` outcomes from both responders separately.
  Check the term, configuration, input digests, head chain and
  receipts. Both copies must agree. The published order includes
  conflicts, duplicate-key refusals and read-only decisions. Keep
  their exact inputs. A compact representation must be reversible.
* [Encode](../crates/engine/src/quorum/indexed/generation/format.rs)
  the intent, base commitment, observations, ranges, uniqueness,
  writes, verdict and predecessor version IDs separately from the
  text. Link an overwrite to its **ordered** predecessor, not its
  client's old read. No predecessor update for a rejected write.
  Group one, eight or 64 cohorts into a closed generation. The
  interfaces are bounded to the checked single-branch, fixed-size,
  policy-zero profile. A generation boundary never resets the
  logical clock.
* Place complete pages on systematic holders with two parity roles.
  Write and sync every pack before three root copies. Bind epoch,
  domain, layout, width, first position, count, exact source rows,
  lengths, packs and individual page digests. Never find a current
  generation by selecting the largest file. A trusted caller must
  provide the external selection.
* [Reopen](../crates/engine/src/quorum/indexed/generation/live.rs)
  by verifying the root and all supplied packs. Decode missing
  systematic pages from a verified basis; check recovered pages
  against their own digests. Reconstruct and check the canonical
  outcomes before serving. Exact version reads can then fetch only
  the pages intersecting the chosen value. These are not arbitrary
  current key lookups. Precise routing and digest state still cost
  memory or access traffic.
* Within one physical verification pass, charge each file page read,
  credit its `(role, stripe)` at most once, and check every remaining
  available page. An absent holder is still due. A damaged or
  replaced file invalidates the pass. No persisted bitmap grants
  credit to another restart or to a logical audit.
* [Whole-generation export](../crates/engine/src/quorum/indexed/generation/scan.rs)
  returns the committed versions already reconstructed during
  acquisition, without exposing rejected values or fetching the
  bodies again. It requires the correct domain, epoch, root hash
  and position interval. A checked batch of results is not a new
  policy grant, repair publication, consumer checkpoint or election.

The [result](verification.md#compact-value-generations--2026-12-18)
keeps the bulk path for callers that actually request the data
together. The sparse path and the hot decision gate still fail.

## D049 — mount a selected archive using live custody

[D048](#d048--read-an-indexed-outcome-log-without-reinstalling-it)
could locate a transcript after reading all the record directories.
Give both a full local copy and a shared placement a protected
directory for that **same** bounded archive. The distinction is
where the checked data must remain live when a reader restarts.
This is an offline `quorum` + `domain-trial` experiment, not a
voting mechanism or a switch on the ordinary store.

1. [Protect](../crates/engine/src/quorum/indexed/mount.rs) an
   externally selected archive after complete verification. Store
   three mirrors or split consecutive pages into two, three or
   four systematic roles with two parity roles. Check each
   committed route against its exact original transcript. Sync
   all holder files before writing the three root copies. Preserve
   the trusted root digest and selected generation separately.
2. A [custodian](../crates/engine/src/quorum/indexed/mount/custody.rs)
   verifies a complete pack against the pinned root and retains the
   file handle. Check path identity, timestamps, length and link
   count. A lost handle is **not** renewable from its old hash.
   Changing the generation requires new attestations even when the
   pack bytes are identical. Do not count duplicate roles or files.
3. With at least `k` live roles the reader authenticates one
   [root](../crates/engine/src/quorum/indexed/mount/root.rs) against
   the selection. Check all supplied handles, including on a miss.
   Decode a missing page from a complete basis and authenticate the
   stripe and requested page. Verify each transcript fetched. Check
   the full archive separately; a working point lookup does not
   establish coverage or authorize a repair.

This reader retains D048's restrictions. A root for the first
sixteen positions does not resolve a pending eight. Nor can the
later archive supply a missing earlier selection. A fully verified
older prefix avoids replaying it; an unavailable prefix is still a
gap. The [study](research/mount-order.md) distinguishes the cost
of a fresh reader from reacquiring the storage evidence. It does
not infer arbitrary prefix coverage from one small root.

## D048 — read an indexed outcome log without reinstalling it

The [direct file experiment](research/file-order.md) is a **read-only**
`quorum` component, not a new source of authority. A full outcome log
can use exactly the same directory, linked decisions and direct offsets
as a fused serving run. Keep one encoding. Compare one synchronized
write with two dependent writes of the same bytes rather than assigning
a second copy to the log by definition.

* The [encoder](../crates/engine/src/quorum/indexed.rs) consumes the
  two responders' previously audited D047 inline offers, acceptances
  and closed receipts. Check the term, member, request IDs, input
  bindings, ordered head and event counts. Both must produce the
  same records and anchor. Keep all transcripts, even those without
  delivered changes. No second projection or separate text copy.
* Each eight-position record has one 4 KiB directory, followed by
  canonical inputs padded together to 4 KiB. The directory binds
  configuration, term, prior head, tip, prior directory digest and
  previous majority labels, plus a whole-body hash. It maps request
  IDs to transcript spans, digests and verdicts and committed keys
  to event times, slots and ordinals. The external anchor pins the
  final directory, length and selected head. Labels and hashes
  alone do **not** establish a vote or the current term.
* The [reader](../crates/engine/src/quorum/indexed/reader.rs) opens
  all directories against that anchor. It checks the body on a hit
  and verifies exact input bytes on a retry. Directory completeness
  comes from the original checked construction, not a checksum
  invented by a builder. Full verification separately reads every
  page and every padded body, including rejected commands. An
  intact directory with a missing body is insufficient for recovery.
* The [offline repair probe](../crates/engine/src/quorum/indexed/recovery.rs)
  verifies a complete donor before copying. Charge the union of all
  damaged record positions and the unresolved suffix, including
  positions with no writes. Refuse before changing a target if the
  union exceeds eight. Otherwise copy only the missing regions,
  sync and independently reopen and verify the whole target. This
  assumes exclusive, disposable copies of the same selected cut.

This profile is limited to one through three groups of eight, actor
and branch zero, policy zero and no overwrites of committed keys.
It covers exact retries, latest and effective point reads and
transaction feeds. It does not support current authorization,
physical erasure, arbitrary historical overlays or indefinite
growth. Do not route client operations to it. A mutable authority
would also need election and fencing, a protected root, agreement
on coverage, retention and bounded lookup across generations.
The [device result](verification.md#indexed-outcome-files--2026-12-17)
rejects both tested schedules here even before those costs.

## D047 — preinstall private catalogs and release one window at a time

The [wave experiment](research/wave-order.md) uses the same inline
Complete Carry voters as [D046](#d046--publish-a-checked-cut-over-bound-frames).
It separates three events: installing an addressable catalog, deciding
its contents and naming it as the recovery root. Only the second
event can make a private history public.

* The [leader](../crates/engine/src/quorum/service/wave.rs) accepts
  up to three already supplied windows of one to eight fresh interactive
  transactions. Bind configuration, term, exact starting head and
  ordered lists of input digests under `quorum/waves/v1`. No repeated
  request ID across windows. No future cut or inferred caller choice.
* Each [voter](../crates/engine/src/quorum/replica/wave.rs) forks its
  installed catalog. One local worker checks each window on its
  actual predecessor, builds the linked commands and receipts,
  installs the private catalog and shared owner fragments, then
  verifies retries. Fork the next catalog **before** releasing the
  predecessor handle to its possible writer. Prepared successors
  cannot answer queries, vote out of turn or reserve a request ID.
* [Forking](../crates/engine/src/quorum/replica/wave/catalog.rs)
  uses a fresh directory, an exclusive file and `FICLONE`. Copy
  exactly on `OPNOTSUPP` or `NOTTY`, not after an arbitrary I/O
  error. Sync the file, directory and parent. Pin directory and file
  descriptors and check path identity, link count, length and
  modification time. Refresh the recorded file state after legitimate
  writes, including recovery replay. These checks detect accidental
  changes, not a hostile filesystem. They do not replace ledger
  verification or a logical audit.
* `publish_wave` releases only the next window. Recheck the parent's
  head, policy and application pin, the queue identity and ordinal.
  Persist the complete accepted chain and commands. The leader checks
  majority agreement and every receipt against the linked chain.
  On learning, each voter [rechecks the actual vote frame](../crates/engine/src/quorum/replica/closure/vote.rs)
  and the private root before switching its view. An ACK still
  requires majority application. Reads still require current authority.
* At this point serving installation debt is zero but the last
  **decision proof** is held. The next acceptance atomically stores
  that proof and the previous catalog's ID, tip and pin alongside
  the new vote. Explicit flush stores them without another vote.
  A process that dies first leaves its previous selected catalog and
  the full accepted run, never a dependency on speculative files.
  A new term forgets the queue and witnesses. Reopen the named root,
  check the recorded pin in its history and recover from ordinary
  durable evidence. An older selected file may legitimately contain
  a later ordinary suffix. Never scan for the longest private history.

The eight-position limit covers replay, catch-up and adoption together.
If two active members run ahead while the third is absent, losing
another may leave too few eligible survivors. Refuse that election
rather than raising the limit. Offline replacement copies the selected
catalog, not the original `view` or abandoned successors, and changes
generation. This experimental layout is not the fixed-layout reference
backup format. There is no claim of indefinite garbage collection.

The [measured result](verification.md#preinstalled-waves--2026-12-17)
rejects this schedule for throughput. Neither earlier installation
nor delaying up to three handle closes removes the cost of installation.
The ordinary store, wire service and default layout are unchanged.

## D046 — publish a checked cut over bound frames

An opt-in `quorum` experiment over installed, inline Complete voters
with Carry. Use [D045](#d045--reuse-observations-not-transaction-decisions)
as the original control. Separate **when a payload becomes durable**
from **how a voter verifies it at activation**. Neither a prepared
handle nor a frame witness proves a majority decision.

* The [leader](../crates/engine/src/quorum/service/cut.rs) names one
  completed window by configuration, term, mode and ordered input
  digests. Each voter independently prechecks it and holds at most
  one such window. In the reference layouts it also writes the inputs
  together under a batch-specific namespace. That keeps overlapping
  offers and older deposits from replacing one another. A repeated
  identical deposit can reuse storage. Unselected deposits are not
  reclaimed in this experiment.
* `publish_cut` sends the handle identity and current parent only to
  voters that accepted the offer. Require the matching term, policy,
  contiguous coverage and exact input set. Recheck the deposit if
  present. Recompute the ordered decisions on the final parent, never
  assume the preliminary verdicts. A missing window cannot vote.
  The leader checks agreement and reconstructs each step using the
  previous head, the input digest and final verdict under the
  `quorum/cut/v1` domain tag. The input binds actor, ID, old cut,
  predicates, uniqueness and writes. Verify receipt positions, store
  and event counts.
* [Voters](../crates/engine/src/quorum/replica/cut.rs) atomically
  persist the full linked commands or references with verdicts and
  the complete accepted head chain. Both build a private suffix from
  the same checked order. The linked encoding is explicit on replay;
  old commands keep their original hash. Recovery expands referenced
  bodies, authenticates each input and derives the chain again. A
  survivor can transfer complete commands to a peer without a deposit.
  Do not mix old executables with this experimental encoding.
* The optional [frame witness](../crates/engine/src/commit/witness.rs)
  captures the digest of the actual encoded frame on write, or the
  verified stored frame on exact replay. It is returned only after
  success and a healthy store. At activation, verify the store and
  request identity, ordered entity and history entries, predecessors,
  latest endpoints, length and a fresh hash of the stored bytes.
  No decompression, command decoding or content substitution. This
  check is specific to the ordinary local ledger, not tiered storage.
* The private suffix and witnesses are bound to that acceptance and
  member. Verify them before switching the serving cut; otherwise
  resolve the full accepted run on the control path. A failed check
  cannot fall through to activation. An election discards temporary
  state, not durable obligations. Preserve majority acceptance, majority
  application, current-term reads, exact retries, the eight-position
  recovery bound and proof sealing before catalog installation.

The [comparison](research/cut-order.md) favors keeping witnessed
inline activation as a control. It does not justify an additional
durable deposit or a change to the ordinary store's publication policy.

## D045 — reuse observations, not transaction decisions

An opt-in path for the inline Complete voters of
[D044](#d044--validate-the-order-at-the-voters). Keep the same durable
commands, chain, read barriers, accepted-run recovery and majority
application. No new ledger format, trust boundary or public server
endpoint. The [trial](research/incremental-order.md) compares the
two existing draft controls with three single-use proof paths.

1. `precheck_window` validates a completed window at the current
   installed parent. Each voter privately keeps at most one set of
   exact transcripts, observations and provisional request bindings.
   This checks historical pins, actors, current policy, request IDs
   and uniqueness. The caller gets work counts, not a position or
   receipt. An abandoned precheck creates no durable reservation.
2. The [voter](../crates/engine/src/quorum/replica/recheck.rs) tracks
   contiguous **applied** commands from that parent. Record key,
   branch, effective time and version only for actual writes. A
   refusal still advances the interval and consumes a request ID.
   Frozen branches ignore subsequent parent edits. Invalidate on
   policy change, a reused ID, missing coverage, more than eight
   intervening positions, loss of the voter or a new promise.
   This volatile observation history is not extra recovery credit.
3. At `certify_prechecked`, match configuration, term, exact head,
   full serving pin, policy and every input by ID. A missing or
   changed set forces ordinary validation. `Full` always starts
   there. `Probe` rechecks affected selectors against storage.
   `Delta` instead chooses the latest recorded version or the
   greatest eligible `(effective time, position)` from the observation
   and later writes. Both run the ordered dependency check anew;
   only earlier **committed** requests contribute writes. Reuse a
   provisional binding only when input and final verdict match.
4. A [single-use permit](../crates/engine/src/handoff/branches/tx/plan/reuse.rs)
   binds that voter's final validation to its parent pin, policy,
   exact ordered commands and receipts. Consume it only in private
   construction. Check parent, command equality and each actual
   receipt, without repeating the same predicate reads. The leader
   compares the canonical decisions, never an optimization hint.
   Activation still resolves and checks the accepted run. Election
   and recovery have no permit and replay normally.

The [result](verification.md#incremental-certification--2026-12-17)
supports the reuse mechanism, not a throughput or production claim.

## D044 — validate the order at the voters

An opt-in `quorum` path for one to eight **fresh, completed** interactive
requests. Keep [D043](#d043--stage-interactive-inputs-without-reserving-positions)
and direct Carry as controls. This changes where the ordered validator
runs, not the durable command, position, retry key or read barrier.

* The [leader](../crates/engine/src/quorum/service/vote.rs) sends
  `Ballot` to all three members instead of inspecting the membership,
  calling a separate planner and then sending checked commands. There
  is no new authority to answer reads. Each participating voter must
  hold the current promise and match the whole parent, not just its
  slot. Require inline Complete, Carry and a fully installed frontier
  with no unresolved vote. Validate the supplied order against that
  frontier, including intra-window writes, predicates and policy.
* A voter persists all checked commands, intermediate heads and the
  final acceptance together. Only then can it return the tip and
  decisions. Require at least two responses, agreement among successes,
  and the leader's reconstruction of the command chain and receipt
  positions, domains and event counts. As before, a second round must
  apply the chosen run on a majority before ACK.
* Optionally [build a private suffix](../crates/engine/src/quorum/replica/closure/vote.rs)
  while the ledger commits. `DirectDraft` gives the separate planner
  the same overlap as `BallotDraft`. Neither publishes the draft at
  vote time. Learning resolves the durable commands and checks the
  accepted value, parent, term and distinct votes before activation.
  Check the resulting serving cut and return the applied receipts.
  A failed publisher cannot serve. A higher promise discards the
  private suffix, **not** the durable acceptance.
* After uncertain dispatch, fence the leader and elect a fresh term.
  One surviving acceptance can still bind recovery. Reuse ordinary
  adoption and exact retries, never the in-memory suffix. Carried
  certificates and an uninstalled serving suffix cover the **same**
  positions. Keep the eight-position combined recovery limit and seal
  evidence before installing the catalog.

The [matched trial](research/vote-order.md) found a local ACK gain,
not a viable serialized ingest schedule. Ordinary service, membership
and failure assumptions are unchanged. These are cooperating peers,
not a Byzantine agreement protocol.

## D043 — stage interactive inputs without reserving positions

An opt-in `quorum` experiment, not a change to ordinary publication.
An ordered draft in [Span](research/span-028.md) binds its parent
early. Here the client finishes each interactive transcript before
staging. No clock, predicted read set or imagined next operation
supplies a decision.

* In an inline Complete voter, `stage_intents` checks scope, writes
  the supplied transcripts under content addresses and reads them
  back. Each digest binds the actor, request ID, base, witnesses,
  ranges, writes and uniqueness checks. The handle contains addresses,
  configuration, term and responding members. It assigns no position,
  outcome or grant. A caller can stage separate groups concurrently.
  Unchosen inputs remain on disk. There is no physical purge or
  reclamation protocol for this experimental ledger.
* `order_intents` intersects the current ready voters with **all**
  deposit sets. One common voter is insufficient. Re-read inputs at
  a matching current head; use the supplied group order, not arrival
  order. Recheck policy, reads and uniqueness, preserving exact prior
  decisions without charging another slot. Fresh requests get an
  ordered verdict each, including conflicts and read-only decisions.
* Each voter checks every referenced input, derives the same tip and
  independently validates the decisions before voting. The durable
  acceptance contains the complete intermediate head chain and
  references with verdicts, not a second copy of each input. Rebuild
  the ordinary command and check its parent-bound digest on resolution.
  A missing or mismatched input fails closed. The original recovery,
  adoption and learner paths transfer complete checked commands.
* The existing majority vote, majority application and uncertain-reply
  rules apply. [Carry](research/closure-014.md) now supports both direct
  and late eight-position windows. Only the learned certificates may
  wait for the next vote or explicit flush. The complete acceptance
  is already durable. The combined uninstalled and unresolved suffix
  remains bounded by eight positions, not eight handles. Re-election
  invalidates handles; retry the original inputs, never a reservation.

The [matched study](research/late-order.md) keeps the ordinary quorum
and old prepared Log path. The local timings reject promoting the
additional write/read cycle on the strength of smaller packets.

## D042 — pack extents without changing their commitments

Keep [D041](#d041--bound-device-recovery-inside-each-group) as the
unpacked control. In a private `domain-trial` binding concatenate
consecutive original files **per slot**. Close a container before
exceeding 32 extents, 128 ranges or 8 MiB per group. A single extent
with more ranges stands alone; the byte cap is unconditional. Finish
with the available prefix, without waiting for more writes.

* **Addressing.** `enroll_packed` installs the original directory and
  an address table in one catalog transaction. Key zero holds `QPH1`,
  the original generation, the address tree root and a digest of those
  fields (100 B total). Key `after + 1` holds `QPA1`, the container's
  exclusive start and inclusive end, eight preceding slot lengths and
  eight final slot lengths. The tree binds each address to the extent
  ID, ordinal and original boundary. The 84 B address, ordinal, ID and
  proof cost `120 + 32*ceil(log2 E)` B for E extents, plus an 8 B key.
  The external token pins both generation and header digest. Revoke
  both tables together. Never treat a recovered token as a media check.
* **Publication.** Verify each original file against its enrolled
  witness, then stage and read back the lane files. `QPC1` binds the
  lane count, order, generation, address root and original seal. Use
  D041's synced, no-replace publication. Conversion requires both
  trees to coexist. Neither the routing table nor a packed file is a
  new source of transactional truth.
* **Points.** Look up one authenticated address per requested span,
  including dictionary anchors. `stripe` distributes the concatenated
  slot by residue. For a range occupying `[a,b)` in that slot, count
  the positions of each residue in the interval. `range` assigns
  consecutive symbols in lane order using those exact counts. Each
  lane starts after its count in `[0,a)`. Only overlapping pieces are
  read. Original frame, range, padding and basis checks still apply.
* **Repair.** Gather a whole container and check every member's
  bounds, route, locator and witness. A donor may need two reads where
  the target needed one. Reconstruct missing positions, then hash each
  **original** file. For an unexplained mismatch recompute the rest of
  that member from the donors. Check both target slots before publishing
  any repair in that container. Replace only different lane files. An
  optional private clone writes the interval from first to last changed
  byte, not an in-place patch. Read back the entire replacement, including
  unchanged bytes. Missing files and unsupported clones use full writes.
* **Progress.** A turn and its pacing burst now span a container, but
  budgets and coverage count original extents. Stop at a container
  boundary; reject a limit that splits the first one. A survey examines
  only first-container names and lengths. It and any retry hint confer
  no coverage. Restart at zero, recheck the returned group separately
  and retain the independent logical audit.

The [matched experiments](cell-benchmark.md#packed-containers) reduced
point calls, not full-site repair traffic. The cold-page and slow-helper
bounds rule out adopting this as the general service architecture.

## D041 — bound device recovery inside each group

Keep D039's catalog, four groups, two slots per group and original
range and frame commitments. In a private trial each group has one,
four or eight **lanes**. A lane pairs the corresponding child directories
of the two slots. Number bytes from zero in each original slot file;
byte j goes to lane `j % lanes` at `j / lanes`. A device loss in the
experiment removes one such pair's files. Losing a site still removes
all H bytes of one group. A directory is not evidence of an independently
powered or replaceable device.

* `split_cells` rechecks every source file against the enrolled `QDW1`
  commitments. Stage and read back each nonempty part, sync the tree
  and publish with no-replace rename and parent sync. The private seal
  is `QCL1`, a one-byte lane count, the 32-byte generation and the
  original domain seal. A different generation, layout or binding
  cannot open it. Keep the source separate.
* A point gathers the outward-rounded symbols of the selected roles
  and reassembles them in order. Authentication, anchor selection,
  padding checks and alternative bases are unchanged. This preserves
  the successful payload volume, **not** the call count. A failed
  role may also have consumed earlier lane reads.
* `recover_cells` inspects the actual target, not a list of losses.
  Authenticate each extent's route, witness set and original locator
  layout. For an absent or short part, project only the corresponding
  positions from two other roles. The donor's starting offset generally
  puts it on a different lane. If intact-looking parts do not reconstruct
  the committed file, recompute the other symbols as well, not just the
  suspected part. Reject a mismatch against the original full-file hash.
  Check both target slots before publishing any replacements in that
  extent. Reuse the synced, read-back, identity-checked replacement
  protocol. No individual part, donor or logical audit earns independent
  credit. A fresh pass starts at zero and only writes discrepancies.
* One optional maintenance worker sweeps the attached groups without
  holding the publication lock. Release the catalog read before the
  physical work. Each turn finishes one immutable extent and pays for
  actual file traffic and proof bytes. If foreground tier reads or
  successful hot commits advanced the demand counter, use the lower
  byte rate. Wait only for the unpaid part of the turn, not for future
  work. This is pacing with a one-extent burst, not a hard I/O limit.
  Cancellation wakes a paced worker and cannot publish a partial pass
  as complete.
* Optional priority mode examines presence and lengths for the first
  authenticated extent. Combine detected groups with an external retry
  hint on the first pass only. Issue a receipt for the completed subset
  with an explicit pending mask, then sweep every other attached group.
  The sample verifies **zero** ranges. The hint changes order only.
  Missing mounts require a real replacement or an explicit unavailable
  group. A returning group is reauthenticated separately.

The [matched study](cell-benchmark.md) also tests a full-site outage,
interruption and rediscovery. This does not install automatic placement
in the ordinary service or authorize any correlated-failure assumption.

## D040 — verify the target across a private process boundary

Keep D039's direct path. The optional 4/2 experiment puts a trusted
reader behind an unnamed Unix socket pair. `qoredb-domains` starts
one copy of itself per continuation and passes the socket through
standard input and output. There is no listener, remote worker or
persistent verification token. The reader opens the target's two slot
directories. It does not open the catalog, choose a basis, receive the
expected file hashes or publish anything.

`DomainRepairer::resume_flow` uses the same maintenance lock, suffix
repair, authenticated rows and complete coverage test as `resume`.
The caller must supply a fresh connection to the **trusted** worker.
The coordinator opens each earlier target file, checks its length
and holds the named identity across the exchange. The worker makes
its own identity checks and streams the entire body in bounded chunks.
In raw mode the coordinator hashes those bytes. In digest mode it
checks a response computed from a fresh challenge, the file request
and the worker's computed digest against the corresponding computation
using the catalog commitment.

The closing hash binds the store, generation, challenge, boundary,
mode, groups, both directory identities and every request and reply in
order. Require the exact transcript, EOF, complete counts and a clean
child exit. Failure gives no completion credit. The existing handback
and audit remain mandatory. This detects a stale response or a reader
attached to the wrong copy. It does **not** prove a malicious worker
reread the data: a worker retaining the old hash could recompute the
response. Do not expose this protocol to an untrusted peer.

The [matched test](domain-benchmark.md#target-local-verification)
measures application bytes and process timing. Both processes still
use one host. Moving bytes off the socket is not evidence of separate
device bandwidth, durable media, or a faster local database.

## D039 — bind recovery routes without inheriting verification

The [domain trial](domain-benchmark.md#bounded-recovery) has a second
open path. A private, trusted catalog can enroll one immutable prefix.
The ordinary engine and its publication format are unchanged. Keep the
D037 full-map path for comparison and enrollment. Authenticate every
range and frame, verify padding and regenerate both parity roles before
publishing anything. Enrollment is a whole-prefix operation, not part of
an indexed open.

One catalog transaction publishes the following records. Fields are
big-endian; digests use SHA-256.

* Key 0: `QDI1`, group count, 16 fresh random bytes, the route-marker
  digest, original proof bytes, bytes per group and file count as u64,
  the D037 fingerprint, tree root and digest of the preceding bytes
  (173 B total). The final digest names the generation. The digest of
  the first 109 B binds each record to the same store, census and nonce.
* Key `2*after+1`: `QDR1` with endpoint, preceding range and byte counts,
  extent ID, range count, occupied slots, original lengths and slot
  masks. Bind its checksum to the seed and starting position. Append
  the leaf ordinal, digest of the witness row and authentication path.
  The leaf commits to the starting position, ordinal and both row
  digests. Duplicate an unpaired last node on each level. Separate
  tags distinguish leaves, nodes, routes and witnesses.
* Key `2*after+2`: `QDW1` with the exact occupied mask, two zero bytes,
  one digest per populated file in slot order and a checksum bound to
  the seed, starting position and route checksum. No partial masks.

Require the selected generation, current prefix marker, catalog census
and media seal to agree. Ordinary hot appends do not move the prefix.
Changing the sealed prefix invalidates the binding. Exclusive revocation
deletes the table atomically for that generation only. Re-enrollment
uses a fresh nonce. This is local to that catalog, not a secret bearer
credential, an erasure mechanism or protection against rollback of a
trusted catalog and its owner together.

The trial still caps coverage at 4,096 ranges. Open checks the root and
the usual two boundary objects. Four groups use the original `QFE1`
half-spans directly. Wider reads authenticate one route per requested
frame or anchor and derive offsets within at most 256 ranges. Original
span digests still decide the answer. A bad interior route can remain
unseen until use; the open is **not** a scrub.

Repair reads the original proofs for each selected extent and checks
them against its authenticated route. A positive boundary only orders
work: rebuild the suffix with k donors, then freshly hash every earlier
target file against its committed digest. At the terminal boundary the
entire target must be read again. Require complete range and extent
coverage before issuing a receipt. A missing or changed prefix fails
closed; reopen and repair from zero. The maintenance lock excludes other
repairs, not hot writes. No donor, absent group or logical audit gains
credit from the target recheck.

## D038 — order serial reads and grouped publications at the lock

In the `--serial` control with grouping enabled, an ordinary read
already queued for the writer mutex can lose to a second publication.
Give each such read and the grouped publisher a predecessor channel.
Reserve its place without holding the writer. Wait only for the
preceding acquisition; pass the turn on **after** acquiring the
same exclusive mutex. A disconnected predecessor fails closed.
There is at most one outstanding read per client and one publisher.
This is not a fairness promise across maintenance or other writes.
There is no batching timer and no change to transaction order within
the publication queue, isolation, sync or ACK. Concurrent readers
and width-one publication bypass the admission chain.

## D037 — measure wider codes without changing the authority

`domain-trial` adds `DomainStore` and `DomainRepairer` only on
explicit builds. `qoredb-domains` is a separate experimental binary.
It requires a private copy of a catalog with a nonempty, completely
external, grouped and indexed sealed prefix. Only the hot tail can
grow. There is no production migration, wider publication policy,
or alternate authority. The implementation caps the replay at 4,096
sealed ranges. A full-prefix route map is a measured prototype cost,
**not** a viable restart strategy at multiple PB.

* Keep the same range bytes, frame proofs, extent boundaries and
  four existing slot choices. For n=4,5,6 and k=n−2, role j below k
  holds every kth byte starting at j, zero-padded. The last two
  rows are XOR and the sum weighted by `1,2,4,8` as far as k,
  over GF(256) with modulus `0x11d`. This is conventional systematic
  two-parity coding. Role j belongs to `(digest[0]+j) mod n`.
  Assign extra groups in order by the least descending vector of
  incident link loads, ties to the lower slot, as in the
  [pre-admission model](extent-benchmark.md#compare-failure-domains).
* Write one headerless concatenation per populated slot and extent.
  Use the original D035 extent digest with `.qex`, `.qd5` or `.qd6`
  suffix. Verify the source directory chain, frames and logical
  commitments and read back all new files. Sync the private directory
  tree and publish by no-replace rename plus parent sync. Keep the
  original tier. An interrupted build can leave an unattached stage;
  no names in that stage authorize reads.
* Reconstruct the routes on every open from authenticated `QFE1`
  records and replay the placement. `domain.json` must exactly match
  the derived census and fingerprint: SHA-256 over
  `QoreDB/domain-trial/v1`, n as one byte, the 16-byte store ID and,
  in order, the endpoint, record length (both big-endian u64), record
  and n slot bytes in role order. No path or span supplied by the
  trial directory selects data.
* A sparse point reads only outward-rounded symbols. Try distinct
  surviving bases until the requested span matches its catalog digest.
  Check trailing padding when decoding through the end. A full repair
  decodes all k donors with the target and another group excluded.
  Check every range, frame, chain and logical record before replacing
  any file of that extent. Reuse the existing staged, synced, verified
  atomic replacement protocol. Repair pages end at complete extents;
  return verifies an intact group without writes. Unrecoverable data
  or storage errors poison the shared handle.

The [paired experiment](domain-benchmark.md) measures sparse reads,
restart cost, concurrent appends, retries and physical recovery.
It does not establish that separate local directories survive as
independent fault domains.

## D036 — patch private clones, never published pieces

D035's individually authenticated ranges already delimit the work
needed to correct partial corruption. Keep its direct proof and
immutable publication unit. Splitting a file would add names and
directory reads. In-place writes could expose a torn piece to a
reader. A private file clone instead moves the data copying to
filesystem block sharing. It does **not** reduce range authentication,
buffering, verification reads or bytes from surviving groups.

In both repair paths, decode every range from verifying pairs and
validate it against the catalog before considering any replacement.
For a partially damaged, fully checked file, derive the offsets from
the regenerated layout. Use `FICLONE` from the open read-only source
into an anonymous `O_TMPFILE` in the same slot. Patch complete bad
pieces. Check the old descriptor and binding again. Only unsupported
operations (`EOPNOTSUPP`, `ENOTTY`) allow retry as a whole write.
An incompletely examined helper cannot supply untouched bytes.

The existing repair protocol syncs the new file, links the repair
stage, checks all its bytes against the reconstruction, rechecks
identities under the replacement protocol, renames and syncs the
directory. An interruption before linking leaves no name; a linked
stage can be reused by either path only after fresh validation.
Before rename the old name still points at the original damaged
file. After rename old readers can retain the old inode. No new
catalog records, fallback authority, cross-slot sharing or persistent
verification credits. See [operation and charges](coded-tier.md#copy-on-write-repair).

## D035 — group physical files without merging ranges

Keep D027's code and digest rotation, D032/D033 assignments and
every original partition and frame. Do **not** code a concatenation
of the range bodies. Code and pad each independently, check both
systematic and parity round trips, then append each assigned piece
to that slot's buffer. Publish only populated slots. The file name
is lowercase SHA-256 followed by `.qex`; hash `QoreDB/extent/v1`
then, for each range in order, its 32-byte digest and four one-byte
slot numbers in **role** order. The files have no headers.

An opt-in transfer takes up to 256 already sealed ranges, at most
8 MiB of original encoded objects except for an indivisible singleton.
Compute placement as for consecutive individual transfers on that
snapshot, including look-ahead beyond the current group. Do not
wait for more visibility. Sync and verify every file and hold its
identity witness. Under the publication owner check the binding,
file identities, previous prefix, placement and extent totals, and
every original range. Install all proofs, locators and counters in
one transaction. New seals may extend the snapshot but must not
change the prepared ranges. Staged files are not a routing authority.

### Catalog encoding

* Wrap the previous marker with `QBE1`, width (u32), extent count,
  populated file count and total padded coded bytes (three u64),
  the previous marker and SHA-256 of all preceding bytes. All
  integers are big-endian. The wrapper adds 64 bytes per store.
* Every grouped range carries its 76-byte locator and a `QFE1`
  frame proof instead of `QFP1`. Before the proof checksum append
  the 32-byte extent digest, preceding main endpoint (u64),
  zero-based index, count minus one, populated slots and a reserved
  zero (four u8), then four offsets and four file lengths (u32,
  role order). These 76 extra bytes are covered by the existing
  store-, endpoint- and locator-bound proof checksum.
* Validate the bounds and checksum before using any offset. A
  sparse request reads its original rounded half spans at those
  bases, including any required anchor. A whole-range request
  still authenticates the original digest. Full prefix replay,
  hydration and renewal independently regenerate complete grouped
  layouts; no scan of file names determines ownership. Reverse
  hydration removes the grouping marker from the private copy.

### Bounded work and failure

One work unit is a conventional coded range or all files of one
extent. A turn plans disjoint units up to its configured limit,
reserving room for the next maximum width and size before adding
it. Cap the turn at 256 logical ranges and 32 MiB encoded source.
Run up to eight scoped workers on the common snapshot. They check
the prepared boundaries against verified directory chains. Join and
record in prefix order, not worker completion order. A failed turn
cannot certify a partial sweep. A retry can encounter previously
completed atomic file replacements and must verify them afresh.

Full and three-group sweeps read each required slot file as a
whole. Targeted recovery and return reuse descriptors and select
only the needed pieces. First reconstruct and check **every**
member range of a damaged file. Regenerate the complete file before
atomic replacement. Offline targeting repairs only the named group;
live handback also heals a bad helper discovered while checking
the returning piece. `checked`, `missing` and `damaged` count
logical pieces; write-back counts and bytes reflect real files.
The [comparison](extent-benchmark.md) charges this amplification.

## D034 — share physical verification without sharing authority

The [opt-in scrubber](coded-tier.md#automatic-scrubbing) runs on
the existing maintenance lane. It pins routing for a fixed external
prefix, **not** a read transaction across steps. Each turn checks
one catalog entry against a fresh snapshot, reconstitutes the whole
object, verifies the directory chain, any proofs, all frames and
their index and request witnesses, then compares each examined
piece with its canonical encoding. No point or partial frame can
earn this credit. Active proof backfill finishes before a sweep;
newly placed ranges wait for the next sweep. The writer does not
own reconstruction, staging, file verification or synchronization.

Use the same atomic file replacement as offline repair. Stage and
read back every replacement, recheck identity and directory binding,
rename, sync and verify installation. A per-directory read/write
lock excludes the rename from descriptor/identity checks by coded
readers. It does not cover staging or sync. No catalog transaction,
ACK rule, role, object name or locator format changes.

For one absent group on a paused tier, check all three remaining
groups, repairing missing and damaged assigned pieces. Retain an
in-memory hash chain over store ID, range endpoint and encoded
locator in order. There is **no** completed pass at this point.
An explicit handback must find the same root, the same six bound
directories and two distinct real directories for the missing pair.
The second binding shares the original six handles and replacement
locks and is private to maintenance. It never authorizes a foreground
read. Check the returning role first and add helpers until the
canonical object verifies. Recheck every examined piece, including
rejected helpers. Before completion require identical prefix counts,
endpoints and hash chains. Discard this state on exit, not the
independently durable repaired pieces. No durable health manifest
or per-object receipts are required.

This is a rolling physical scrub, not simultaneous certification of
all media. Already-healthy four-way offline scrubbing has the same
body cost as a healthy automatic pass. Compute any sharing against
the exact two-group outage, return schedule and deadlines, including
the case where the independent work could simply run later.

## D033 — replan only the sealed backlog

The [unequal-size counterexample](verification.md#sealed-window-placement--2026-12-16)
excludes every D032 parity schedule at the example link limit. Keep
the same role in each group, but allow any mask 0–15 to select the
four slot low bits. With `h = ceil(object_bytes/2)`, each assignment
increments six of 24 unordered link totals by h. The opposite directions
have identical volumes. Derive the links from sixteen running sums.

`online` minimizes the descending tuple of the six affected current
totals, then mask bytes, then mask number. `window` compares the same
immediate rule over the visible sequence with a second plan:

1. From the same committed loads, assign heavier **sealed** objects
   first, breaking ties by original position. Minimize the descending
   vector of **all 24** resulting loads, then the mask.
2. Apply at most 32 strict improvements. In that same order try every
   mask, then swaps with earlier assignments in the order. Choose the
   best resulting vector, keeping the first equal candidate. Never
   edit the committed prefix.
3. Use the trial only on a strictly better final vector. Freeze **only
   the chronologically first** assignment. A better horizon score does
   not guarantee a better final placement after future replanning.

The single maintenance lane keeps at most eight volatile end/length
hints. Use a snapshot of the next 1–9 sealed objects, verify the
directory chain and match a consumed hint to its actual object. Never
wait for more visibility. Preparation, coding and verification are
outside the publication lock. Recheck the old prefix, load census,
selected object and file witnesses before the atomic D032 install.
Later seals cannot widen that decision retroactively. An interrupted
stage can leave unreferenced pieces. Only the catalog selects a route.

`QXO1` and `QXW1` retain the 76-byte locator. The byte D032 used
for the row stores the mask in its low nibble and the count of
**later** visible ranges (zero online, 0–8 window) in its high nibble.
The checked `QBO1` and `QBW1` wrappers use sixteen big-endian loads
instead of eight, adding 172 bytes per store. Keep the odd count,
`2H = external_bytes + odd_ranges`, nested marker and SHA-256. Stored
proofs bind the entire locator. Never derive visibility from a later
head or infer placement from an unassigned file.

A forward verifier queues at most nine lengths and codes, confirming
each choice as soon as its last input arrives. Horizons cannot move
backwards. Finish a cut using at most eight more catalog records,
including inline directories if protection is incomplete. A complete
walk must reproduce the committed sums. The [paged verifier](coded-tier.md#inspect-a-schedule)
holds this state, not a transaction, on one connection. The ordinary
audit from zero also uses this replay; an arbitrary partial page is
not a global certificate. Reverse portable hydration subtracts each
charge and reproduces the choice using the now-local suffix.

## D032 — balance coded repair links before publication

Keep D027's role rotation, coding equations, symbol boundaries and
object identity. A slot choice cannot authorize any other data.
For row `b` in 0–7, the slot low bits for groups 0–3 are the low
three bits of `b` in increasing order and their XOR. For any two
groups every combination of slot bits occurs in two rows. This
is the ordinary binary orthogonal array, not a new code.

`cycle` takes the number of previously externalized ranges modulo
eight. `balanced` takes the lightest row, breaking ties by index.
Add `ceil(range_length / 2)` to that row. Let H be the sum of
these weights and M the largest. In `balanced` the spread of row
totals never exceeds M: only a minimum grows and it adds at most M.
Every directed link carries two row totals. If their sum is P then
each of the six other rows holds at least `P/2 − M`, so
`4P ≤ H + 6M`. This bounds skew, not total renewal cost.

### On disk and across failure

The legacy 76-byte `QXL1` locator remains unchanged. A mapped
locator has tag `QXC1` (cycle) or `QXB1` (balanced). The first byte
of the old big-endian length field holds the row; the remaining
seven encode the same bounded object length. The digest and locator
checksum keep their widths. A `QFP1` proof also binds the new
locator. The object hash and `<digest>.q42` names never change.

Wrap the existing external route marker in `QBC1` or `QBB1`,
followed by one odd-length count and eight row totals (big-endian
u64), the inner marker, then a SHA-256 of all preceding bytes.
The extra 108 bytes are **per store**, not per range. Require
`2H = external_bytes + odd_ranges`, nonempty rows consistent
with the prefix and the correct policy on locators. Recheck the
last choice by subtracting its charge. The original `digest`
path has no such wrapper. Mapped stores require a coded binding.

Prepare and verify the four assigned pieces before publication.
Under the writer, recheck the binding, file witnesses, local source,
prefix and assignment. Install the locator, optional proof and
updated totals in one durable transaction. An interrupted stage can
leave reusable files but cannot advance the assignment. Readers never
search an unassigned sibling. Growth and proof backfill preserve the
marker. One audit covering the entire external prefix from position
zero also replays row choices and totals. Partial pages do not claim
that global check. Portable hydration removes assignments newest
first, verifying each reverse step and dropping the wrapper on the
last removal. Reopening and paged repair need no history-length scan
to learn the placement.

## D031 — close the publication group after staging

The grouped service can make productive use of arrivals during
staging. The initial queue drain is still nonblocking under one
writer. After staging that prefix, consume immediately available main
commits in queue order up to the **original** width. Check request IDs
in the open write transaction so neither a retained decision nor
another staged member can be overwritten. The first empty queue
ends admission. There is no additional wait or batching timer.

Write one final header. Only the durable commit releases receipts.
Keep each admitted request and its responder even on rejection or
failure. A known input refusal permits isolation in order only after
rollback; an uncertain publication is never resubmitted. Width one,
guarded decisions, branch writes, and fixed research series retain
their existing boundaries. The trade is more work before the first
reply versus fewer barriers under contention.

## D030 — a proof is scoped to one sparse lookup

Both positions in a one-hop reference are covered by one immutable
range directory. With [sharing enabled](operator.md#share-a-proof-within-a-lookup),
borrow the validated catalog record or hold the exact cache entry
while resolving the child. The anchor lookup can only index that
entry. A miss in its span table is corruption, not a new search.
Each span is independently fetched and authenticated. Normal
reference resolution still checks the anchor hash, predecessor,
entity, size and codec. Neither data nor permission crosses a cut.

Keep the separate path for comparison. One extra catalog or cache
lookup is avoided per proof-served dependent point, not an anchor
read. The guard or cache reference lives longer, but no locks are
held across storage I/O by the proof cache. Accumulate proof and
frame charges together only after a verified read. Whole-object
steps and transient misses pay no sparse charges. The selection
score in D029 stays fixed so sharing cannot change sealed bytes.

## D029 — plan disjoint references for each sealed range

Choosing a dictionary greedily can prevent a more useful reference
one write later. This is a restricted [storage and recreation trade-off](https://doi.org/10.14778/2824032.2824035),
not a new compression algorithm. Keep D028's format, eligibility,
scope and round-trip checks. First prepare all independent winners.
Then test each potential reference against its **independent**
predecessor. These candidates form disjoint paths: a single put
has at most one immediate predecessor and one immediate successor
in the sealed main history. A selected link consumes both endpoints.

For a candidate from i to j let `g` be the bytes saved on j compared
with independent storage. `planned` scores it as `8g`. `adaptive`
uses the following bounded proxy:

```text
proof = 116 + 36 × actual range width
extra = max(0, independent_length[i] + proof - g)
cost = recent_hits[j] × extra
penalty = min(g, cost)
score = 8g - penalty
```

The multiplier prices one local write and transfer read, two coded
copies' worth of writes, read-backs and one audit. It ignores rounding,
CPU, latency and how frequently the history is actually renewed.
The same scoring rule applies even on a local or whole-object binding;
it is not a measured charge for those modes.

For each path, the best prefix ending at j either skips the incoming
link or takes it plus the best prefix excluding i. Compare total score,
then total frame bytes saved, then keep the earlier choice. A reverse
walk reconstructs the chosen links. Both passes take linear time in
the number of records after candidate construction. If the unweighted
maximum saving is G, that matching scores at least `7G` even after all
its penalties. The selected matching scores no less, and scores at
most eight times its own saving. Therefore it preserves **at least
7/8 of G**. Check the bound before installation. This says nothing
about allocation, placement after rehashing, throughput or latency.

An adaptive service keeps a FIFO of at most 4,096 successful main
point positions in memory. Snapshot this signal before preparation,
not under the publication lock. A late read can affect subsequent
ranges only. The observations never select authority, extend history,
relax an integrity check or change an installed route. The existing
durable installation publishes the verified frames and marker together.
No new persistent metadata or training artifact is needed.

## D028 — one verified predecessor, never a dependency chain

Keep the current writer, order, old range boundaries and hot compression
policy. During sealing compare the original with [compact binary](#d026--choose-the-sealed-transaction-representation-before-placement)
and then an independent entropy-coded body. Only `temporal` also
tests a dictionary consisting of a single earlier independently
stored version. This changes the information that must be retained,
audited and reconstructed, not just the choice of helper. The cost
moves to preparation, decompression and an extra dependency on sparse
reads. No previously sealed range is rewritten.

Both new encodings use the existing `QTF1` envelope and charge the
original canonical length. Codec 3 holds **one** Zstandard frame of
the compact binary body. Codec 4 begins with the anchor's big-endian
64-bit position, then the SHA-256 of its entire stored envelope
including its checksum, then one Zstandard frame. The raw dictionary
is `QAD1` followed by the anchor's compact binary body. This prefix
prevents arbitrary store ID bytes being treated as a trained dictionary
header. No separate file, training data or cross-key dictionary exists.
Compression uses level 3. Keep ties in the earlier format.

Require one put on each side, the same entity, and the exact recorded
predecessor with matching ordinal. The anchor must be earlier in the
**same sealed range**, independent, at most twice the child's logical
size, and both must be within 32 KiB canonical. A reference, including
all 40 link bytes, must save at least `max(64, ceil(best / 8))` over
the best independent stored length. Reject a wrong checksum, unknown
or excessive output size, concatenation, trailing bytes, malformed
transaction or noncanonical logical length. The engine verifies each
selected replacement against the original before publication.

Install `QPZ1` instead of `QPC1` only when some packed record wins,
with the same inner marker and outer checksum. It permits earlier
codecs, not the reverse. Preserve it across subsequent writes and
backup hydration. Read the anchor only through the selected range's
own directory or proof. A covered point authenticates both spans;
a full read reuses the verified range. Never chase a second link.
Resolution supplies a transient independent transaction to the existing
read path. No change to branch-local frames, business positions,
request outcomes, page boundaries or subscriber identity is allowed.

The dictionary dependency is physical, not permission to retain or
return the earlier payload. A future physical erasure must also account
for dependents before destroying a required base. This experiment does
not implement that erasure workflow. See [operator controls](operator.md#version-packing)
and [costs and counterexamples](packing-benchmark.md).

## D027 — change redundancy without changing logical locators

The default digest [coded attachment](coded-tier.md) uses the systematic four-group
control from [Topology 019](research/topology-019.md), applied to
the actual sealed object, not an alternate history. The ordered
catalog, immutable `QXL1` length and digest and any `QFP1` proofs
remain authoritative. Attaching a different directory requires the
operator to establish complete matching coverage there. Neither a
directory listing nor a piece checksum can authorize a different
range. No path or extra code-specific metadata is needed per object.

For the range SHA-256 d, place role i in group `(d[0] + i) mod 4`,
slot `2g + ((d[1] >> g) & 1)` for that group g. Each assigned slot
has a file `<64 lowercase digest hex>.q42`. For adjacent bytes A,B
of the full range, including its directory, write `A`, `B`, `A XOR B`
and `A XOR (2 × B)` to roles 0–3. Multiply in GF(256) modulo `0x11d`.
Zero-pad a final missing B. Any two rows are invertible; for the two
parities their XOR is `3 × B`. The engine tests all 65,536 input pairs
on all six bases. This is conventional dual parity, not a new code.

During preparation, check reconstruction of the systematic pair and
the parity pair. Install each file only after writing and syncing it,
then verify each read-back. Existing files must match exactly. Before
changing the route, recheck all four identities under the writer. A
proof backfill from an existing object instead retains both verified
source identities. An interrupted transfer leaves the old local route
and potentially reusable files, not a partially covered range.

Read roles in order, skipping unavailable pieces. Try each new piece
against prior candidates until the expected SHA-256 matches. Never
reread a piece within that lookup. For a proven interval `[a,b)` read
`[floor(a/2),ceil(b/2))` from each source and hash only the selected
original bytes. A successful point does not certify other positions.
Whole-object verification includes the original length and canonical
zero padding. If no pair verifies, fail closed. Full walks still check
the directory, bindings and logical history.

Offline recovery validates the reconstructed original against the
catalog and indexes before regenerating pieces. Use the same staged
replacement and read-back rules as [mirror repair](#d024--share-verified-bytes-between-protection-and-repair).
If the other group is also unavailable, a lost half requires **both**
surviving halves. The [comparison](code-benchmark.md) includes this
read amplification, billed proof metadata and a distinct price for
additional replacement capacity.

## D026 — choose the sealed transaction representation before placement

Keep the hot writer, canonical transaction and range cuts unchanged.
Compare a binary transaction with the stored JSON or LZ4 frame only
when [requested](operator.md#compact-transaction-frames). This is
not a change to the ingest compression threshold or an authority to
rewrite a committed event. A tie preserves the original. A winning
candidate has to decode to the same transaction **and** reproduce
the original canonical bytes. Preparation happens outside the writer.

The existing `QTF1` header carries a one-byte codec and a big-endian
32-bit canonical JSON length. The trailing SHA-256 covers the header
and stored body. Codec 2 is valid only in marked sealed ranges. All
integers are big-endian; string lengths count UTF-8 bytes.

* Body: 16 store ID bytes, 64-bit sequence, 16-bit mutation count,
  then the request ID with a 16-bit length.
* Per event: one flag byte and a 16-bit-length entity. Bits 0–1 are
  put (0), delete (1) or restore (2). Bits 2, 3 and 4 introduce, in
  order, a signed 64-bit event time, predecessor and prior-live link.
  Each link is a 64-bit transaction and 16-bit ordinal. End with a
  32-bit length and payload or delete reason. Event IDs follow from
  sequence and zero-based position.
* Reject reserved bits, malformed lengths or text, surplus input,
  invalid identities, links or event shapes, a bad checksum or a
  different canonical size. Neither hot frames nor JSON metadata can
  opt into this decoder. Logical work limits still use the canonical
  length, not the smaller bytes.

At installation recheck the prepared range digest and original source
bytes. Subtract only the saved bytes from the **current** store header,
preserving tail growth. Publish the range, header and route atomically.
Once a replacement wins, wrap the complete `QPR1`, `QPX1` or `QPX2`
marker in `QPC1` followed by that marker and a SHA-256 of both. Keep
the wrapper through further seals, movement, proof backfill and backup
hydration. Old builds reject the layout. Mixed ranges are valid.

Content hashes determine placement. Never treat an old assignment as
the observed price of new bytes. [Selective repair](pool.md#balancing-donor-reads)
can vary helper order but not membership. Compare both policies on
each immutable inventory. The [experiment](layout-benchmark.md)
separates stored, allocated, replicated and busiest-link costs.

Independently, a clean server drain may [pack free catalog pages](operator.md#reclaim-catalog-space-on-close).
Use the unchanged file identity only as a size check, never to reopen
or select authority. Estimate occupied bytes from allocated pages plus
two header pages. Check the size ceiling **before** a statistics walk.
Release the publisher and writer, require exclusive backend access and
use the existing locked database for physical packing. This is a close
cost on small scan-mode catalogs, not online collection of PB stores.

## D025 — rotate three identical copies across four slot pairs

[The mirror](#d024--share-verified-bytes-between-protection-and-repair)
repairs damage but cannot serve a missing primary. The pool instead
places the existing immutable object on three members before changing
its route. No copy is a new business outcome. The hot catalog is still
the sole source of order and expected digests. Neither the pool nor its
repair command changes the locator or proof format.

For the 32-byte digest `d`, use pairs `g`, `(g+1) mod 4`, `(g+2) mod 4`
in that order, where `g = d[0] mod 4`. In pair `p`, choose slot
`2p + ((d[1] >> p) & 1)`. These fixed names and the catalog locator
are enough to find every copy. No directory listing or path from the
object is trusted. All 65,536 possible leading two-byte values put
one copy in each of three different pairs. Each slot occurs 24,576
times over that space. **This does not bound skew on actual inputs.**

Stage, sync and verify all three files outside the writer. Recheck
their identities at publication. Interruption may leave complete
unreferenced files, not a route to a partially staged triple. Reuse
only after rechecking. In pool mode alone, another assigned copy
may satisfy the same exact whole or positional verification. Count
rejected bytes as well as successful reads. No copy verifying means
failure, not absence. Missing directories at startup require paused
movement and at most two affected pairs. A directory substituted
under a pinned binding is not silently accepted as a replacement.

Selective recovery walks a bounded page of catalog locators, tests
membership first and verifies the target before reading a donor.
Only a freshly verified body matching the catalog, directory, proof
and logical index bindings can authorize replacement. Full scrub
checks all three. Both reuse the mirror's staged atomic replacement
protocol. There is no reverse index per slot; even a small repair
can require a full metadata walk. Charge that cost and all three
copies. See [operator use](pool.md) and [cost controls](pool-benchmark.md).

## D024 — share verified bytes between protection and repair

Keep the [external locator](#d021--publish-an-external-range-before-switching-its-route)
as the authority. A healthy mirror is a second placement of the
**same** sealed bytes, not an independently mutable serving image,
read fallback, recovery vote or alternative history. This requires
no catalog upgrade. Ordinary opening still verifies the primary
endpoints. Only exclusive `repair-tier` can bypass those endpoint
reads: it checks the catalog structure first, exposes no serving
handle and verifies every requested object against its route.

For each range, select its locator from one read snapshot. Open
single-link regular files under two pinned directories. Hash every
expected-length copy, even on a cache hit elsewhere. Missing or
wrong-length objects cannot donate. A donor must match the catalog
length and SHA-256. Check the range directory, position boundaries,
any durable frame proof, every stored frame and the version, time
and request indexes before writing. Both bad means failure. Recheck
directory and file identities; an unsafe entry is not a missing file.

Publish a replacement using a synced unnamed file in the target
directory. Link it under `.qoredb-repair-<object name>`, verify the
bytes through that name, recheck the target and rename atomically.
For a missing target refuse replacement of any intervening file.
Sync the directory and its parent and confirm the installed inode.
This assumes exclusive control of the directories by the operator,
not protection against a hostile process with write access. On
interruption a named stage can be adopted only after verifying it
against a freshly checked donor. Rebinding syncs both directories.
No crash boundary authorizes repair from a stage alone.

The worker runs one object at a time without taking the writer lock.
Its initial sweep has a fixed end. Afterward, when there is a backlog,
it alternates extending protection and revisiting older ranges up to
a fixed sweep target. Continuous arrivals therefore cannot indefinitely
postpone checking old objects. Upon reaching the byte cap, it only
revisits the protected prefix. Progress is observational, not a
permanent promise of health. Restart rechecks; paged offline recovery
can resume explicitly. A process crash and loss of an independent
machine are different tests.

See [operator recovery](operator.md#protect-and-repair-external-ranges)
and [the byte and foreground comparison](repair-benchmark.md).

## D023 — derive a transient proof on demand

For sparse reads, [durable proofs](#d022--verify-one-stored-transaction-at-a-known-external-location)
avoid the first full fetch but can require backfilling a long prefix.
`auto` uses them where present. Elsewhere, on a verified whole read,
it derives the same `QXL1` + `QFP1` record without publishing it.
The key includes store ID, inclusive end position, length and object
digest from the snapshot's trusted route. The record must match the
locator and its own bound checksum. A hit still checks the on-disk
file and hashes the selected stored frame before ordinary decoding.
The cache cannot answer a query or turn a verification failure into
absence. No marker, file or new maintenance job is needed.

Each binding owns its read policy. Cloned snapshots share one cache.
Changing policy retires outstanding movement and backfill preparations
on the old handle. Lookups hold the mutex only for metadata, not
external reads or proof construction. Duplicate misses can both pay
for a full read; only one installs a still-resident record. An in-flight
hit may finish after eviction but cannot promote a replacement. An
already verified whole object stays available within its original
snapshot, not in the shared proof cache.

New records join the probation queue. A verified hit promotes or
refreshes the range. Demote the least recently used protected ranges
until at most three quarters of the byte budget is protected. Evict
oldest probation records first, then protected ones if necessary.
This resists one-touch sweeps but can otherwise keep an obsolete hot
set forever. Keep the most recent probation evictions, at most one
endpoint and eviction timestamp per protected range, indexed by both
age and endpoint. If that endpoint returns and needs space, evict
one oldest protected record instead when it hasn't been touched since
the eviction. The hint affects only replacement: the returning range
still pays the full miss and re-enters probation. Both indexes are
bounded by the same 8,192-record ceiling, separate from encoded proof
bytes. See [the counterexample and comparison](verification.md#automatic-tier-reads--2026-12-15).

## D022 — verify one stored transaction at a known external location

The [whole-object control](#d021--publish-an-external-range-before-switching-its-route)
authenticates all bytes before decoding any single transaction. The
alternative keeps a small directory of hashes in the **trusted catalog**,
not offsets supplied by the external file. A first point read need
not download the object or warm a cache. This trades local catalog
space for fewer bytes fetched from the other filesystem. Unlike a
remote proof tree, it requires no separate external proof request.

For covered ranges, the catalog value is the unchanged 76-byte `QXL1`
locator followed by `QFP1`, a big-endian 32-bit count, one 32-bit
cumulative end offset and 32-byte SHA-256 per transaction, and a final
32-byte checksum. The checksum covers the domain `qoredb/tier-proof/v1`,
store ID, inclusive range key, complete locator and directory excluding
the checksum. The per-transaction hash covers the **stored frame**,
not just payload text. `QPX2` adds a third prefix record after the
sealed and external ones. No proof may cover a position past the
external prefix. Unindexed stores keep the previous marker.

On a covered sparse read, verify the binding, count, monotone offsets,
frame bounds and exact object length including its original footer.
Open the expected content-addressed file under the pinned directory.
Read exactly the selected span, compare its digest and perform the
usual frame checksum, decode, store, position and event checks. Damage
to a sibling transaction can remain undetected until it is accessed
or the whole object is checked. A corrupt covered record cannot silently
fall back. This assumes a trustworthy catalog, not a signature against
an attacker who controls both locations.

The maintenance worker verifies one legacy object, replay bindings and
the previous prefix before preparing the proof. It rechecks file
identity, locator and prior coverage under the writer. It publishes the
new catalog value and marker together without advancing the business
head. For new transfers the same proof is included with the first
locator. Old snapshots retain their own route. Whole reads check the
object hash and any covered directory; audit walks the range chain.
Portable backups verify and strip proofs while restoring local frames.
See [comparison and cost accounting](frame-benchmark.md).

## D021 — publish an external range before switching its route

The control is [the same sealed prefix](#d020--move-a-consecutive-prefix-into-immutable-local-ranges)
inside the catalog. Instead of adding a second writable database or
coordinating two owners, publish an immutable content-addressed file
and order one route change at the existing owner. There is still one
writer and one business history. This permits different filesystems,
not independent write availability or loss of either device.

The worker takes the oldest sealed range still in the catalog. It
checks continuity, frame checksums, identities, history and request
bindings under one snapshot. It releases the snapshot before external
I/O. It hashes the exact range bytes, including their directory. The
name is lowercase SHA-256 plus `.qpk`, relative to an explicitly pinned
directory. No store or backup value supplies a host path.

For a new object, write and sync an unnamed temporary file on the target
filesystem, then link it without replacement. For both newly linked
and already present objects, require a regular file with one link,
exact length and matching digest and bytes. Sync the file, directory
and its parent. Before switching, check the directory binding and file
identity again. These checks assume cooperating operators and storage
that honours sync; checksums are not authentication.

Under the writer, compare the previous external boundary and original
local bytes. New tail commits and later local ranges can coexist with
this preparation. In **one durable catalog commit**, replace the range
with a 76-byte `QXL1` locator (length, object digest and locator checksum)
and install `QPX1` with both sealed and external prefix records. The
layout key makes older operators refuse it. No business position, ACK,
branch edit or delivery is generated.

* A crash before linking discards the unnamed file. After linking but
  before catalog publication the local range remains authoritative.
  Retry verifies and reuses the existing file. Stopping before install
  can also leave an unreferenced file. No directory sweep deletes files.
* After publication, new snapshots must resolve the locator. Older
  snapshots still have their original pages. Query code verifies the
  entire retrieved range, reusing at most its last fetched object
  within one frame reader. There is no cross-request content cache or
  fallback to retired pages. Corrupt or missing data fences the handle.
* [Portable backup](backup.md#stores-with-external-ranges) reverses the
  placement in an unpublished copy only. Restored stores need no path
  from the source machine.

The [cost comparison](partition-benchmark.md#external-placement) charges
both locations, foreground interference and extra bytes fetched for
point reads. This is placement, not erasure, a redundant copy or
distributed rebalancing.

## D020 — move a consecutive prefix into immutable local ranges

Compare a single tree keyed by business position with the same tree
for a recent tail and an ordered tree of sealed ranges for its prefix.
This is ordinary log segmentation with one snapshot and one durability
boundary, not a new distributed decision protocol. External packs or
another owner would also need durable cross-file publication, pinned
reader lifetime management, orphan collection and consistent backup.
The [experimental handoff](research/handoff-007.md) changes that
boundary; this implementation keeps it fixed.

The [worker](server.md#moving-older-main-frames) checks whole frames
against their store, sequence, request binding, recorded predecessor,
entity and event-time entries. It prepares one range from a read
snapshot without holding the writer. By default it copies the original
stored bytes including each frame's codec and checksum. The snapshot closes
before installation. Under the writer it checks the prior marker,
source head, table counts, destination and every byte removed. Newer
commits may extend the tail. A single durable transaction removes the
individual rows, inserts the sealed range and advances the marker.
A crash exposes the old or new route, never an acknowledged halfway
state. No extra business transaction, retry ID or notification exists.

The range key is its inclusive last position. Its footer contains one
cumulative 32-bit end offset per frame, format `QPR1`, store ID,
through position, cumulative range count and frame bytes, width and
a SHA-256 over the directory. Numbers are big-endian. The footer costs
`80 + 4 × width` bytes. The 76-byte checked prefix marker occupies the
existing layout slot so older readers reject the layout. No movement
means no new table or marker.

All main frame consumers, including inherited branch reads, retries,
transaction validation, indexing and subscriber replay, route within
their own snapshot. Above the marker, use the exact tail key. At or
below it, seek the first range ending at or after the position, verify
the directory and decode the selected frame. No fallback to a shadow
row. Open checks table sizes and endpoints; paged audit also checks the
range chain and cumulative byte counts. A point read need not decompress
its neighbours, but can fetch more physical bytes. Old snapshots may
retain old pages until released; this is not physical erasure.

The [matched benchmark](partition-benchmark.md) charges the additional
writer commits and file size. A smaller active tree is not evidence of
less physical storage or reduced decision latency. This design does not
select a tier, relocate branch-local data or rebalance machines.

## D019 — prepare an index prefix online, publish under the existing owner

The [server maintenance worker](server.md#automatic-index-maintenance)
uses the same text tables, ranking statistics and verification records
as the offline commands. Compare it with exact unindexed scans and with
a prebuilt index maintained on each commit. The new capability is to
move from one state to the other while live clients retain their cuts;
it is not a new search algorithm.

One worker reads a bounded, immutable main prefix. It checks recorded
positions and predecessors and computes text tokens and posting buckets
**outside** the publication lock. Only derived updates survive preparation,
not a second payload. Event-time work checks existing history and time
rows against the frames and prepares a new coverage count. The worker
releases the read snapshot before taking the writer. If both jobs have
debt, it alternates batches, beginning with event time.

Installation rechecks source identity and the preceding durable marker.
Newer business commits may extend the head, never the batch's coverage.
One durable transaction publishes the batch and its prefix. No request ID,
business position, subscriber delivery or branch write is generated. Until
the index covers a cut, use the same bounded authority scan or verified
time lookup as before. A concurrent conflicting prefix change, missing
row or uncertain install stops the service rather than certifying a gap.
After catch-up, normal commits maintain the index atomically.

Startup policy is per server, not shared across domains. Selection
uses only aggregate scan observations. The limits bound input work,
not latency, total disk growth or catch-up under sustained load.
Measure [foreground interference and drain](maintenance-benchmark.md)
before choosing a policy. No learned policy has publication authority.

## D018 — share publication without merging application transactions

The server can use the ordinary store's existing consecutive-position
publisher, previously used in the quorum experiments. This is group
commit, not a new ordering algorithm. Compare it with the same open
server, same independent snapshot readers, same inputs, **one** durable
commit per fresh request. Combining mutations into one client batch is
not equivalent: it loses independent outcomes and intermediate pins.

The [bounded publisher](../crates/engine/src/service/publication.rs)
drains only currently queued ordinary main commits after acquiring the
writer. The limit is eight positions per physical publication. No new
retry horizon or limit on unobserved network replies is implied. The
common path stages the frames, ID bindings, history, time and text
updates in order inside one durable transaction. A reader may pin
any position after publication. Only then can workers return receipts.
Subscriber notification names the final position; delivery still pages
whole application transactions. Guarded and branch operations retain
their own validation and publish under the same writer lock.

A known ID, malformed shape or state-dependent refusal can invalidate
the proposed grouping. A staging failure requires an explicit rollback
before scalar isolation. Re-run the members in order only after a
definite refusal, never after an uncertain commit or storage failure.
This trades bounded queue and staging memory, scheduling overhead and
occasionally repeated validation for fewer physical commits. There is
no fill timer. With `C` synchronous clients and width `W`, even perfect
packing of `N` fresh requests needs at least `ceil(N / min(C,W))`
physical commits. With a single client the extra worker can only add
cost. Do not infer multi-site feasibility from this local control.

## D017 — one publication owner and concurrent snapshot readers

The [ordinary service](server.md) adds a persistent access path, not
another authority. Compared with a warm serialized service, it removes
the requirement for a pinned query to hold the publication mutex.
Each short read uses a private immutable facade over the same database
and health fence as the writer. A test reserves the writer and requires
a reader to finish before releasing it. The serial comparison uses
the same wire, framing, validation and durable commits.

The service keeps at most one interactive transaction per connection.
The server records actual main read predicates. It keeps **no** open
database transaction or writer lock while waiting for another client
message. Preparation exports the exact intent; only submitting it to
the ordinary guarded publisher can make a decision durable. Polling
attaches through the writer's notification source, then waits without
the publication lock. Consumer checkpoint writes retain their original
compare-and-persist rule.

One worker per admitted client trades scheduling and memory for simple
ownership and bounded admission. Never hold the writer while doing
socket I/O. A lost response is not an abort. Close and recover on a
poisoned authority, and resolve uncertain submissions by their original
identity. Keep this service local to a single trusted OS user. The
topology is not a multi-PB or independent-failure-domain decision.

## D016 — select temporal versions before filtering a range

`Store::query_range` takes a `BranchCut` (including `Cut::into()` on
main), a `RangeQuery`, an optional cursor and `PageLimits`. The legacy
live `range` API has not changed. See [operator examples](operator.md#enhanced-range-reads).

```rust
let cut = store.branch_pin("returns", None)?;
let query = qoredb::RangeQuery {
    selector: qoredb::RangeSelector::EventChanges { start: 10, end: 31 },
    prefix: Some("order/".into()),
    ..Default::default()
};
let mut cursor = None;
loop {
    let page = store.query_range(&cut, &query, cursor.as_deref(), Default::default())?;
    for item in page.items { println!("{} {:?}", item.origin, item.version); }
    cursor = page.next;
    if cursor.is_none() { break; }
}
```

Each lineage segment contributes only through its inherited cut. Seek
one candidate per segment in the requested order and merge by key and,
for changes, by recorded position or `(effective time, position)`.
Effective state uses the greatest eligible pair, not the last arrival.
Check the selected frame and ordinal before applying the operation or
payload test. Adjacent winners share one decoded transaction **within
one page**, never across snapshots. The cursor records the last consumed
key or version, including a rejected row. A row that did not fit in the
byte budget is not consumed.

An optional main metadata record binds the store, verified prefix and
timed count. New stores maintain it atomically with frames and indexes.
An older writer can leave the prefix behind. If cardinality cannot be
established, verify the relevant recorded versions within the read
budget. `Store::verify_time_index` can instead check the existing
entries once in bounded, resumable batches. Index counts catch gaps,
not arbitrary same-size substitutions; audit still checks individual
frame bindings. No extra durable payload or business event is created.

On main, `OptimisticTransaction::query_range` tracks the whole bounded
interval or prefix, even for a filtered empty page. A maximum-length
prefix denotes one possible key. For one-sided bounds, unbounded reads
or a prefix without a finite successor, use the conservative head guard.
Do not split transaction validation into independent page decisions.

## D015 — writable forks share an immutable prefix

The [ordinary branch API](../crates/engine/src/branch.rs) uses one file
and one exclusive writer. `Store::branch_pin("main", Some(n))` and
`Store::fork(name, &pin)` register a new identity, its parent and a fixed
upper bound. Forking reads catalog metadata, not a replay of the prefix.
For a nested fork each ancestor contributes only the intersection of its
local interval and **all** descendant bounds. Parents can keep writing.

```rust
let base = store.branch_pin("main", Some(4))?;
store.fork("returns", &base)?;
let pin = store.branch_pin("returns", None)?;
let result = store.branch_transact(&pin, &cancel)?;
let now = store.branch_pin("returns", None)?;
let order = store.branch_point(&now, "order/43", qoredb::Selector::Latest)?;
```

The `qoredb.branch.v1` tables store only branch metadata, local transaction
frames, history/time indexes and request decisions. One durable transaction
publishes them together. Decisions are scoped by the target branch, including
conflicts and read-only results. Only successful writes advance the branch
feed. The pair `(observed main head, branch serial)` places each fork and
decision between main commits without renumbering main. A dense position
labels a version **inside** a view; its creator ID distinguishes versions
at the same position on different branches. Reopen checks registry counts;
branch reads verify the selected origin and frame. A branch audit checks
inherited main positions and the local decision, version and time bindings.

Point reads consult each relevant segment's ordered indexes. Effective
time chooses the greatest eligible `(event_time, position)` across them.
Default ranges merge keys, select the visible winner and omit deletions.
Ranked search reuses the bounded authoritative scan, **not** the current
main posting list or its corpus totals. Backup captures the full authority.
All stored versions remain retained. This is local isolation for a trusted
operator, not access control, a merge protocol or cross-branch transactions.

## D014 — a durable consumer checkpoint is not another business event

`Store::subscribe` registers a name and its initial position on `main`.
`Store::subscriber` attaches a worker. `poll` reads bounded whole
transactions using the same checked frames as `feed`. The worker saves
only the outstanding interval, head, random nonce and token before
returning it. The token binds the store, consumer, cut, interval and
actual transaction contents. Redelivery and acknowledgement re-read the
interval and check that binding. A second worker cannot replace a
checkpoint that changed after its read.

`Subscriber::wait` sleeps on commit notifications without holding a store
lease or database snapshot. Notifications are a wake-up hint; the feed
and persistent checkpoint determine the answer. A subscriber must be
reattached after the source closes. `ack` uses the store's immediate
durability path and remembers the most recent ACK to tolerate a lost
reply. One unacknowledged batch limits outstanding work; it does not
bound the age of a lagging consumer.

This adds two metadata commits per delivered page and revalidation on
ACK. It does not add write amplification per subscriber on producer
commits or a second copy of the log. The trusted local profile has no
consumer authorization service. [Subscriptions](operator.md#durable-subscriptions)
do not make downstream side effects transactional with this store.

## D013 — guarded transactions on the ordinary store

`Store::begin_transaction` pins a cut without holding an open database
transaction across application logic. Read through the returned object:
point reads register the key even on a miss, `range` registers the whole
half-open interval even if empty, and `search` registers a head guard.
Reads must precede writes. Use `require` for explicit predicates.

```rust
let mut tx = store.begin_transaction("dispatch/43")?;
let order = tx.point(&store, "order/43", qoredb::Selector::Latest)?;
if order.as_ref().and_then(|v| v.operation.payload()) == Some("received") {
    tx.require(qoredb::Condition::Absent { entity: "shipment/43".into() })?;
    for (entity, payload) in [("order/43", "shipped"), ("shipment/43", "in transit")] {
        tx.write(qoredb::Mutation {
            entity: entity.into(), event_time: None,
            operation: qoredb::Operation::Put { payload: payload.into() },
        })?;
    }
}
let result = tx.commit(&mut store)?;
```

Inputs to application decisions are provisional until the result is
`Committed` or `ReadOnly`. Persist the original `tx.base()` and
`tx.request()` for retry. Resubmit those values with `Store::transact`;
never reconstruct an uncertain operation from new reads. `Store::outcome`
also looks up unconditional commits.

The exclusive writer checks all tracked keys, including write targets,
and compares the range directory to the history index before publication.
A version written after the base conflicts even if it restored the same
bytes. A transaction can therefore serialize at validation despite
unrelated writes. `OptimisticTransaction::range` requires one complete page (256 live
versions, 32 MiB returned, 1,024 keys examined, 64 MiB decoded).
Validation has a separate aggregate range budget. Large predicates refuse.

Guarded decisions share the request namespace with ordinary writes.
One immediate commit publishes the decision, request binding and, only
for successful writes, the existing frame, version and search updates.
The optional `qoredb.guarded.v1` table retains the conditions, outcome
and body digest without another payload. Non-write decisions name the
checked prefix but get no business sequence. They require durable space
and synchronization too. Reopen checks registry counts. `audit` verifies
committed bodies and their decision bindings; `outcome` checks an individual
record, including non-writes. This is not a full scan of all refusal records.
The local profile assumes one trusted store and one writer. It does not
cover untracked dependencies, external side effects or distributed commits.

## D012 — ranked search in the ordinary store

The [search API](../crates/engine/src/search.rs) has two paths on the
same trusted `main` history. Both select versions at a recorded cut
before matching and return the actual matched payload and exact score.
The independent scan derives winners from checked frames, including
effective-time ties. It needs no text tables.

`index` adds four derived tables in the existing authority. Each distinct
16-bit token hash names a posting list of immutable version coordinates.
The reader uses the shortest list for an AND query and rechecks **every
word** against the selected version. Documents with more than 256 distinct
buckets instead enter one always-checked list. The index stores neither a
second payload nor an unbounded dictionary. It is not encryption.

A version row records first-version membership, successor sequence and live
token count. Per-cut statistics cover latest, oldest and retained live
versions, including nonmatches. A guarded manifest records a consecutive
prefix and table sizes. Check record identities, counts and posting order;
`audit` also reconstructs expected entries from the authority. A hash alone
does not authenticate a writer or verify the semantics of unvisited data.

Backfill checkpoints bounded batches without advancing the business feed.
Once caught up, one commit publishes the frame, text entries, version
intervals, statistics and coverage. Older writers can leave a gap; searches
past coverage fall back to a full scan or fail on budget, never serve a
stale result. `--rebuild` replaces only the projection. Neither cursor nor
caller pins a physical table. The index records the Unicode data version;
rebuild after changing it. This is a local product capability, not a
distributed search or data-erasure protocol.

## D011 — separate a ready index from the authority selecting it

The opt-in [`roots` experiment](research/roots-016.md) preinstalls
one immutable candidate on three local copies. Independent witness
stores or a conditional local selector determine how much of it
is irrevocable. Both the fully indexed and planned-tail layouts
verify the covering projection before voting. Unplanned gaps refuse.
Recovery uses the interval of possible prior decisions, with at most
eight positions of replay and adoption together. Reading an old pin
does not restore superseded access. This tests a fresh domain, not
incremental growth, physical erasure or a distributed deployment.

## D010 — separate choosing a value from storing its certificate

[Closure 014](research/closure-014.md) keeps the majority application
and read barriers but allows the next acceptance to include the last
learned proof. A restart can require re-adopting the previous ballot.
The [release-space calculation](research/release-space.md) bounds
this ambiguity under explicit loss sets. It does not supply votes.

## D009 — retain the positions inside a physical serving transaction

The [serving publication experiment](research/serving-013.md) adds
three opt-in serving policies to the Complete quorum path. All stage
immutable objects by owner and keep each position's frame, receipt,
index updates and labelled branch root. `Read::At` selects the root
for one logical position under current authorization. A rejected
predicate is a decision, not a new document.

Pipeline commits one catalog position at a time; Grouped commits a
whole run. Suffix answers from the durable base and a bounded checked
extension, then installs the run separately. A lost extension is
recoverable from already durable voting evidence. The suffix can
refuse fresh work while continuing to serve reads and exact retries.
No mode changes the eight-position recovery limit. Grouped is the
lower-occupation control, not a production selection.

## D008 — certify interactive observations, not a branch-wide guess

The [interactive prototype](research/interactive-012.md) extends
the opt-in Complete quorum path. `Leader::begin`, `point` and `range`
collect actual reads at a majority pin before `Transaction::put` or
`insert` and `Leader::certify`. Bounded intervals include absence and
tombstone witnesses. A later choice can depend on the value returned
by an earlier read. No client rewrite on conflict.

Up to four decisions share acceptance and learning. Each retains its
own identity, original input, receipt and position. A conflict, policy
abort, uniqueness failure or read-only result produces no business
version. Exact ordered checks remain the validation control. A
replacement must replay the decisions, not just the successful edits.
This is a single-branch, reads-before-writes profile with trusted
participants, not general OLTP qualification.

## D007 — measure protection against incoming work

The [protection experiment](research/protection-011.md) reserves
ingress and repair work separately. A nonvoter can install up to
four certified decisions behind a single ordered ledger update.
A new prefix can be pinned while a later vote is open, never across
an unresolved decision. A restart resumes the original window and
replays any missing projection before further work. It does not change
the read quorum, eligibility rule or eight-decision takeover bound.

Keep periodic batched replay as the cost control. Following continuously
reduced exposure on the measured workload. Two parallel stores for
immutable commands still required an ordered seal and sequential
application; the extra stores increased aggregate frame growth.
The `quorum` feature is opt-in. These short tests are not evidence
of stable throughput under arbitrary offered loads.

## D006 — a verified prefix is not a vote

The [online replacement experiment](research/live-010.md) adds
`quorum::live` under the existing `quorum` feature. Bootstrap prepares
a nonvoting base in addition to the three voting copies. The learner
can install verified materialized branch groups or reconstruct them
from certified commands. Command replay remains the control. Durable
progress and the exact applied policy must agree before promotion.

Under exclusive administration, both surviving voters seal the old
generation to one successor before any new vote is possible. Switching
does not copy historical data. This only covers one transition with a
permanently retired member, not general membership management. A short
barrier and a protected spare still cost availability and storage.

## D005 — recover from intersecting durable copies

The opt-in [`quorum` feature](research/quorum-009.md) adds a three-voter
experiment over the branch path. Each voter persists promises,
acceptances and learned positions and installs the chosen decision
in a local serving copy. Each client read requires fresh agreement
on the applied head. Recovery verifies the projection's commitment
against the ledger; a restored index is not voting evidence.

The control keeps whole commands in the voting store. Two alternatives
protect separately addressed parts before voting. The scope is a
trusted fixed configuration with one open slot and externally fenced
offline replacement, not an authenticated distributed service.
No single host, disk or filesystem is made fault-independent by this test.

## D004 — share a writable history, not an unlabelled query result

The opt-in [`branches` feature](research/branches-008.md) adds
`qoredb::handoff::branches::BranchStore` over the Batch publisher.
A fork inherits references from an old verified view. Subsequent
updates atomically publish the branch's directory, version index,
postings and receipt with the same decision as the documents. A
missing projection refuses rather than presenting an empty branch.
Only the scoped interface can reopen this catalog as a publisher.

Select a fixed `Plan::Delta` or `Plan::Roots` for comparisons.
`Plan::Adaptive` remains an experiment, not a selected controller.
`view` binds an authenticated actor's branch to a domain cut and the
current policy. `commit` accepts a fork, a document transaction or an
administrative policy change. `point`, `page`, `feed` and `follow`
recheck access. The bounded ranking and history profile is not an
authorization service, physical erasure mechanism or replicated store.

## D003 — test a recoverable publication across processes

The opt-in [`handoff` feature](research/handoff-007.md) uses three
independent local stores. An exclusive publisher binds immutable
fragments to one ordered group. Versioned directories serve old cuts,
individual receipts and late corrections. A durable copy cursor lets
one route move to the other owner without admitting old-generation
writes. The two alternative ticket placements share the same authority
and failure boundary. Keep ordered Batch as the comparison control.

This is an experimental library and process harness, not a deployment
service. It handles one domain, a fixed two-way split, one move and
a restricted interactive predicate. It relies on trusted peers and
surviving storage; it does not implement consensus or reclamation.
The default store and operator commands are unchanged.

## D002 — compare complete designs before choosing a storage layout

The unit of correctness is the **domain's committed history**, not a machine,
index or storage generation. Physical partitions can split and move; users
must not have to stitch their own timelines together. Durable facts and
outcomes, a closed logical order and the ability to demonstrate a query's
coverage are different responsibilities. The design question is which
must synchronize on each operation.

The [current comparison](domain-history.md) challenges three answers.
It does not endorse a new implementation. Use its falsifiers before
specializing a writer, index or runtime. The local implementation below
remains the reference for the semantics it actually supports.

## D001 — start with a disk-indexed local candidate

The second prototype demonstrated retry/history semantics, but carrying every
historical location in application memory and replaying history into an index at
open are bad defaults for the new floor. Use one `redb` file as the initial
writable baseline. Keep the substrate a replaceable implementation choice, not a
public semantics constraint or a qualified capacity claim.

- One transaction publishes the whole checksummed frame, request receipt, entity
  head and recorded/effective-time indexes with immediate durability. The indexes
  point to the same authority; no independent payload copy is committed to a
  second system. The request digest is derived from the canonical typed intent.
- Linux exclusive writer, filesystem honoring sync, trusted local owner. Store
  creation uses a fresh root and syncs the root and its parent. If commit returns
  an uncertain outcome, close, recover and retry the same ID and intent. A checksum
  detects corruption in checked bytes; it is not authentication or a power-loss
  guarantee. Physical representation never enters logical identity.
- `commit_with_timing` optionally observes backend writer acquisition and
  durable commit elapsed time. It does not change commit or retry behavior:
  a replay does not enter either phase, and a timed error is not a receipt.
  The [audit study](studies/audit-004.md) uses these spans without treating
  them as kernel syscall timings.
- Healthy open reads headers, table roots and the last authority entry. It does
  not build in-memory maps of events, versions or request IDs. Foreground reads
  never rebuild an index. The configured cache is not a whole-process memory cap:
  allocator metadata, frame buffers, OS cache, and workers must be measured.
- Default `Scan` recovery may require the substrate to walk the database after
  an unclean shutdown. Explicit `AllocatorSnapshot` persists allocator state at
  each commit to avoid that walk when valid. It can increase commit work with
  allocated history and is not a full media audit. Both use two-phase, immediate
  commits. Compare them under the same failure and workload profile before
  selecting either at scale; if neither meets the envelope, compare bounded
  immutable segments and a separately recovered active tail.
- Foreground operator opens decline a full repair before the backend's scan
  starts; the explicit `recover` command permits it and reports the backend
  observation and schema-check time. Clean close can record an allocator
  snapshot in either mode. Neither the mode label nor a zero callback count
  certifies verification of all readable bytes. See [R01](studies/recovery-001.md).

Use the one-file path as a reference, not the layout to grow unchanged to multiple PB.
The opt-in [two-unit prototype](two-unit-proof.md) preserves one recoverable
logical history across two payload placements under local process aborts.
It does not change the default layout or establish a bounded catalog repair.

## Serving slice

One trusted dataset with implicit `main` and optional named branches.
Main cuts are labelled by store identity and recorded sequence. Named
cuts also bind the branch name and ID. No network transport or independent replica is
implied. The API offers atomic multi-entity batches and bounded optimistic
transactions for tracked reads. Ordinals are zero-based; version IDs and feed positions are
interpreted in their own store and cut. Any `next` continuation must be used
against the same cut and query, never an advancing "current" alias.

The latest recorded version can be a deletion. `deleted_content` is explicit and
preserves the deletion and live identities. An intentional new put and a restore
both append versions; restore requires the currently deleted state. Retry is
separate and cannot resurrect an earlier version. Late effective-time queries
choose the largest `(effective_time, recorded_sequence)` visible at the pinned
cut. Too many invisible candidates produce `Limit`, not false absence.

Point reads select before decoding; they verify the entire selected transaction
frame even where only one event is returned. Range, history and replay budget
examined entries, decoded frame work and returned row bytes. A filtered empty range
page can still have a continuation. An undersized feed page refuses rather than
splitting a transaction. `audit_page` is explicit: it walks bounded authority pages
and cross-checks the required forward index and retry entries. It does not certify
that unread bytes, unvisited index keys or external media are intact.
An optional in-process audit lease verifies that same cut from one short
snapshot per page while the single writer serves new work. An idle lease does
not hold the authority open. A reported audit corruption poisons the live
store; the reader does not repair or rewrite anything.

## Authority for model decisions

Product compression is the first physical actuator. The policy can request an
attempt, not insist on publishing it. The engine caps inputs and decoded lengths,
requires minimum measured savings and a lossless round-trip, and verifies frame
checksums on read. The learned Burn policy and the rule baseline use the same
transaction and ACK path. [Storage policy](storage-policy.md) has its own
experimental boundary; it is not an autonomous G09 qualification.

The two learning workloads have different update boundaries:

- **Runtime optimisation** chooses among already qualified, bounded physical
  actions. A predictor may suggest compression or a maintenance budget. The
  engine still owns durability, eligibility, publication, refusal and resource
  limits. Do not give transient model state or a learned predictor authority
  over the transaction or the audit frontier.
- **Product refinement** proposes and compares changes to the code, policy or
  research method. Keep useful experience and provenance outside the weights.
  Independently evaluate each challenger on fresh cases before preferring it.
  Pin the validator separately, especially if a proposed change also changes
  the evaluation method.

Iterative reasoning, retaining learning across runs, and changing the learning
method are separate decisions. See [research](research/self-improvement.md).

## Evidence placement

Keep compact reproducible evidence here: source/lock identity, input profile and
seed, run commands, measured outcomes with missing observations, and disposition.
Retain fixture archives separately if needed; never check in user payloads, model
training inputs containing user data, database authorities or private paths.
Review current bounded observations in [verification.md](verification.md).
