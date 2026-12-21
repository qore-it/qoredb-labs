# The integrated QoreDB reference

The [reference crate](../crates/reference) runs the existing Linux
engine as one service. **Use Native as the comparison point.** The
renewable index and learned policy are experimental alternatives,
not defaults. There is no migration of existing databases and no
new external network service.

The [convergence adapter](research/convergence-deployment.md) binds
these controls to a [whole-architecture comparison](research/convergence-062.md).
Use it when the question is which serving costs survived a real
history, faults and restore. It executes the existing three arms,
not simulations of new voters, a production rollout or a multi-PB load.

## Try it

In the project environment, the [example](../crates/reference/examples/service.rs)
commits two keys together, forks, inserts an earlier event on the
private path, reads it and drains that branch's transaction stream:

```sh
cargo run --locked -p qoredb-reference --example service
```

The fork inherits position 1. Its administrative decision at position
2 does not invent an update on the feed. Its private write is at 3;
the correction is visible at effective bound 25, not in the parent.

For the full [generated exercise](research/domain-026.md), use **fresh
paths** on a local sync-honoring filesystem. This deliberately kills
child processes and retires a voter **inside the new run**. It does
not accept a production database as input. In Nushell:

```nu
cargo build --release --locked -p qoredb-reference -p qoredb-goals --bins
let work = (^mktemp -d /tmp/opencode/domain.XXXXXX | str trim)
let run = $work | path join run
let bin = 'target/release/qoredb-reference'
^$bin plan
let receipt = ^$bin run --generated $run | from json
let scratch = $work | path join scratch
^$bin verify $run $receipt.sha256 $scratch
```

Keep the printed SHA-256 **outside** the run directory. An untrusted
copy of the hash next to the package is not an independent trust
anchor. `verify` reconciles all three arms, opens disposable restores
using a fresh term, checks retries and reads, regenerates indexes,
then removes a physical unit from each saved secondary on a private
copy and tests repair. It never elects the evidence stores.

Each verified arm emits a goal worksheet in `scratch`. For example:

```nu
let screen = $scratch | path join Native-screen.json
open $screen | get goals | select goal open
target/release/qoredb-goals assess --screen $screen --json
```

Exit **3** for that last command is expected. The gate refuses synthetic
evidence even if all deadlines passed. `run` or `verify` returns a
failure on an integrity or semantic mismatch. A valid recording of a
missed deadline is still a successful run. Inspect `arms[].mixed.screen`,
not just exit status.

## Measure capacity and replacement together

The [capacity study](research/capacity-027.md) reuses Native's
fault sequence. It runs open-loop demand, a live subscriber, audit,
learner promotion, old-policy checks and a final backup. Start small:

```nu
let bin = 'target/release/qoredb-reference'
let work = (^mktemp -d /tmp/opencode/capacity.XXXXXX | str trim)
let sample = $work | path join sample
let receipt = ^$bin capacity --generated $sample 80000 8 2 | from json
^$bin capacity-verify $sample $receipt.sha256 ($work | path join restored)
open ($sample | path join capacity.json) | get rows.0.bill
```

Arguments are **period in µs, timed groups, warm-up groups**.
Allow 1,000–500,000 µs, at least four timed groups and at most 120
groups total. A sample is not a staircase. To run the full
[profile](research/capacity-plan.json) and its [comparison](research/capacity-cross.md):

```nu
let native = $work | path join native
let crossed = $work | path join crossed
let n = ^$bin capacity --generated $native | from json
^$bin capacity-verify $native $n.sha256 ($work | path join checked-native)
let c = ^$bin capacity-cross $native $n.sha256 $crossed | from json
^$bin capacity-verify $crossed $c.sha256 ($work | path join checked-crossed)
use tools/capacity-study.nu [alternatives resources]
alternatives (open ($crossed | path join capacity.json))
let input = $work | path join resources.json
resources (open ($native | path join capacity.json)) $n.sha256 | to json -r | save --raw $input
nu tools/capacity-fleet.nu docs/research $input
```

Run sequentially on quiet hardware. Allow several GiB of free local
space and time for 150 closed packages and their disposable restores.
New runs have new identities and timings. The printed digest must
be retained separately. `capacity-verify` checks against it, opens
each restored quorum at a fresh term, issues every timed transaction
again and writes `recovery.json` in scratch. The verifier rebuilds
the opaque requests on an isolated copy; it never imports them as
trusted observations. A different or incomplete history is an error.

`capacity.json` binds each cell's trace, history, operational detail,
backup seal, read results and bill. Inspect `reserved`, `timely`,
`service_ns` versus `ack_ns`, and `drain` versus `horizon`. A missed
deadline is evidence, not a process error. `end_debt` counts **all
scheduled** positions not installed at the horizon, including work
not yet acknowledged. The [independent bill](../tools/capacity-bill.nu)
also separates learned-only lag. `promote_ns` is outside the measured
offer loop. The [fleet calculator](research/capacity-economics.md)
also runs without a local benchmark or cloud account.

## Compare protected spans

The opt-in [Span study](research/span-028.md) uses the same binary.
All paths must be fresh. `span-fault` kills real child processes
and deletes a member inside each disposable copy. Keep the two
printed SHA-256 digests **separate** from the stores.

```nu
let bin = 'target/release/qoredb-reference'
let work = (^mktemp -d /tmp/opencode/span.XXXXXX | str trim)
let run = $work | path join timed
let faults = $work | path join faults
let measured = ^$bin span --generated $run | from json
^$bin capacity-verify $run $measured.sha256 ($work | path join checked)
let interrupted = ^$bin span-fault --generated $faults | from json
^$bin span-fault-verify $faults $interrupted.sha256 ($work | path join reopened)
open ($run | path join capacity.json) | get rows | each {|r|
    {case:$r.case timely:$r.bill.timely fit:$r.bill.reserved useful_bps:$r.bill.served_bps}
}
```

`groups` in a `span` packet counts **eight-position pairs**. The
four-position and eight-position candidates see the same inputs.
The measured decision interval excludes prior staging, which is
included in `writer` and all due-to-ACK latencies. `capacity-verify`
regenerates preparation identities and checks both four-position
cuts. `span-fault-verify` makes new copies of the killed processes'
stores and replays each voter loss. It does not time another kill.

For a local experiment use `Leader::certify_window` for direct
ordered publication, or `prepare_ordered(Preparation::Log, &txs)`
or `Preparation::Span` followed by `decide_prepared`. These accept
one to eight **fresh** transactions at an installed Complete
frontier with Grouped or Suffix publication. They are not a new
client wire protocol. Only the latest matching private draft at a
voter is selectable. Dropping it cannot undo a vote. Never return
a result on preparation or infer a decision from a stored body.
After an uncertain selection, recover through a fresh election and
retry the original opaque inputs using ordinary `certify` in groups
of at most four. Flush a pending suffix before admitting a new
window. Unselected staged material is retained in this experiment;
it is not an autonomous reclamation design.

### Already submitted transaction starts

On a Complete leader, `begin_group(actor, branch, &ids)` opens
one through eight distinct nonzero IDs on one authorized view.
The entire slice must be known before the call. It confirms the
current head once and still checks one view answer per ID. Either
all starts return in input order or the call fails. This is
neither a commit nor a reservation. Keep a later caller on
`begin` or a new group; never infer its view from an earlier
confirmation. The [pending-read comparison](research/upstream-064.md#executed-caller-distinction)
measures requests, not throughput. Publication and retry limits
above are unchanged.

### Bounded voter dispatch

For a trusted local experiment, construct `Resident::new(scope, &net)`
inside a thread scope and pass the transport to `Leader::elect`. Keep
the underlying network alive for the scope. The three workers handle
rounds only; individual reads still run on the calling thread. No
second caller waits in a queue. Busy admission or worker loss does
not guarantee that a command never reached a voter. Preserve the
ordinary unknown-outcome and fresh-election retry rules. Shutdown
waits for sends to return. The transport must supply its own I/O
bound. See the [dispatch experiment](research/dispatch-replay.md);
the reference server does not select this mode automatically.

`Owner::new(&net, PollPeers::new(scope, &net)?, limit)` is the
[active alternative](research/owner-replay.md). Pass `&owner` to
`Leader::elect`. The limit must be positive and at most 120 seconds;
the experiment uses five seconds. It bounds collection, not direct
I/O or shutdown. There is one active round and no waiting queue.
For a custom trusted `CompletionPort`, successful submission must
eventually return exactly one `Completion` with the original `Ticket`.
`Ok(None)` from `poll` means no result yet, **not** a missing voter;
return `Some(Completion { ticket, response: None })` for that result.

`start` posts the round. `try_complete` returns the ordered slots only
when all are terminal. Drop the handle before another admission.
After cancellation or error, `drain` discards late completions;
`Ok(false)` means the owner is still busy. A fenced owner cannot
be reused. Draining does not reverse an acceptance. Resolve uncertain
outcomes through election and exact retry, not a new command ID.
Neither the polling transport nor the prepared replay is a server default.

### Bound offer delivery

The opt-in `quorum::parcel::Courier::new(workers, mode, &observer)`
takes a scoped `Resident`, `parcel::Mode::Push` or `Fetch` and a
trusted `parcel::Observer`. Pass the courier to `Leader::elect`.
It wraps three-member Inspect and InlineSeal Offer calls. Other
calls use the underlying transport. An encoded input above 65,536 B
is refused. A missing pull is a terminal absence, not an affirmative
response. The observer is trusted instrumentation, not an external
client: never send its local `missed` record to a voter.

This is a local execution test, not a remote protocol. The
[delivery guide](research/delivery-replay.md) distinguishes logical
attempts from copies and measured work from the planning prices.
Neither notices nor successful body checks confer authority. Keep
the original publication, retry and recovery procedure.

### Online indexed serving

On fresh Complete voters 0 and 1 using `Closure::Carry`, call
`Replica::enable_online_index` with `indexed::Serving::View` or
`indexed::Serving::Index` before starting the generated InlineSeal
history. Both build a term-local index. View retains materialized
serving. Index may read current main-branch Latest or Effective
points and the last complete eight-position Follow directly from
authenticated input slices. Neither bypasses the current-term,
membership or branch permission checks.

This experiment covers up to three windows, actor and policy zero,
and distinct committed keys. General queries still use branch
serving; incompatible writes retire the index. `audit_online_index`
compares actual selected bytes with a supplied reconstruction and
returns measurement stamps, not payload or voting authority. A
reopened store does not trust a previous in-memory directory.
See the [paired workflow](research/online-replay.md).

### Canonical votes and joined current views

Use `Leader::elect_layout(config, term, network, QuorumLayout { slices,
joined })` only with trusted, compatible Complete peers. The switches
are independent and off in ordinary `Leader::elect`. With `slices`,
full eight-position InlineSeal offers deliver canonical inputs for
independent verification. Accepted `Q69:` votes require a reader that
understands that representation, including after election or restore.
Choosing a different leader mode does not rewrite stored values.
Do not downgrade readers or assume a mixed-version rollout is safe.

`joined` requests a fresh, permission-checked current View from the
quorum. Historical reads and explicitly pending groups keep their
existing barriers. An old reply, an offer or a single voter can never
authorize a later read. `Replica::audit_vote_layout` is a bounded
post-run comparison, not a selection or recovery input. See the
[replay guide](research/layout-replay.md).

### Search frontier and activation receipts

`lifecycle-order --generated FRESH` crosses two local switches on
the Base View path. `Replica::enable_search_frontier` omits the
postings of newly written tiles, **not** their version rows or the
documents. Use compatible readers. After reopen the stored marker
still requires a document scan on those tiles; unmarked complete
tiles can use postings. `index_work` reports logical work, not
device reads.

`Replica::enable_activation_receipts` is for observing sealed inline
runs on Carry voters. Call `take_activation` once per voter after
application and before drain. Missing or overwritten marks invalidate
the trace until reopen. They are neither transferable proofs nor
authorization. Both observer treatments retain the full post-read
audit. Neither switch is a new default. See the
[comparison](research/lifecycle-070.md) and [workflow](research/lifecycle-replay.md).

### Adaptive exact search and closed transitions

On compatible Carry voters at genesis, `enable_online_index` also
accepts `indexed::Serving::Native(indexed::native::Policy::Adaptive)`.
`Scan`, `Eight`, `Twelve` and `Sixteen` are separate controls.
`native_queries()` counts successful native rank calls and returns
`None` when the accelerator is absent or retired. A fingerprint only
selects candidates. Exact text, the entire visible corpus and current
permissions determine results. Incompatible writes, policy changes,
unsupported pages and restart retain the ordinary checked path.

`native-order D070_DIR D070_SHA FRESH` is a separate, **offline**
experiment. It reconstructs transitions from the retained control
and exercises the same search mechanism without issuing any new
vote. The supplied closed anchor cannot authorize a current read.
See [format](research/native-format.md) and [replay](research/native-replay.md).

### Compare generated protocols with the real quorum

The [tournament differential test](../crates/reference/tests/tournament.rs)
compares the four controls and the entire verified shortlist with
real ordered certification. It reads a pinned parent and checks
actual effect identities, decisions, complete delivery and retries
after reopen. Missing owner evidence in the models is distinct
from voter isolation in the reference. Only the existing engine
commits. See [what the test establishes](research/tournament-074.md).

The [D075 extension](../crates/reference/tests/tournament/obligations.rs)
checks all 442 recipes against the incumbent on twelve histories with a
changed parent and isolation of each peer. Two more histories choose
different tasks and orders from actual earlier replies. The model's
decisions are compared with the observed verdicts; the incumbent alone
supplies durable history, read views, feeds and retries. These are not
timings of 442 implementations.

The [D076 choice suite](../crates/reference/tests/tournament/choice.rs)
copies a closed three-position prefix, checks the complete pinned reply
and varies only the later action. Positive cases include two external
inputs that differ despite identical replies. On reopen it isolates a
different voter and checks exact retries and changed-intent refusals.
Revocation distinguishes an ordered `Policy` receipt with zero events
from a new write refused as `Forbidden`. A refused write is not payload.

The [D077 custody test](../crates/reference/tests/tournament/choice/custody.rs)
migrates a fresh closed history to a temporary destination. It
checks the full path/length/content inventory, generation and published
selector before retiring the last source, then reopens usable copies
to compare history, feed and retries. It exercises neither a running
queue nor a hardware power interruption.

### Field delivery and current read cost

`address-order --generated FRESH` compares typed View with canonical
View, whole-entry Index and `indexed::Serving::Fields`. Every arm
executes real local View, point and Follow exchanges. Their request,
selection, encoding, consumption and observation phases are measured
separately. `Replica::read_wire` is a trusted peer transport, **not**
a way for clients to skip the leader's current-term barrier.
`audit_fields` is an operator diagnostic for applied extents.

Keep **both** printed digests outside the evidence tree. The v3
`verify-address` receipt requires `--sha256` for the v2 manifest
and `--inventory-sha256` for every closed history store, including
unused file regions. See [results](research/address-073.md) and
[replay](research/address-replay.md).

### Causal construction on the live voter

`causal-order --generated FRESH` runs View and Index controls and
matched late `indexed::Serving::Native(policy)` and early
`indexed::Serving::Stream(policy)` arms. Both native modes retain
diagnostic envelopes at binding, but only applied frames are eligible
for `Replica::audit_construction` and `audit_terminal`. They contain
raw transcripts, including noncommitting inputs. Treat these as
private operator evidence, never client output or proof of a vote.
An outstanding acceptance blocks export. A previous term's private
features cannot survive recovery as authority.

The live study uses two responders and separately tests rotating
pairs. The ordinary ledger and full branch installation are still
mandatory. See [findings](research/causal-072.md) and
[replay](research/causal-replay.md).

## Compare ordering after deposit

The [late-order study](research/late-order.md) exercises the alternative
`stage_intents` / `order_intents` path on the same closed inputs as
direct publication and the prepared Log. The ordering handle is
term-local, not a durable receipt. Preserve the original interactive
transactions for retries. This is a generated, trusted-peer experiment,
not a new server endpoint.

## Compare voter-side ordering

The [vote-order study](research/vote-order.md) compares
`Leader::certify_window_with` in `WindowMode::Direct`, `Ballot`,
`DirectDraft` and `BallotDraft`. Use fresh transactions on inline
Complete replicas configured with `use_closure(Closure::Carry)`.
Flush each serving suffix before the next window. These modes are
not switches on the ordinary `Local` service. `Ballot` moves planning
to the voters; `Draft` overlaps private serving work with acceptance.
Neither shortens the majority application requirement. Keep the
original transactions for exact retries after election. For timings
capture `Replica::last_vote()` immediately after handling the packet
under the voter lock; those instants are local to the process.

## Compare incremental certification

Use `Leader::precheck_window(&txs)` on completed inputs and
`Leader::certify_prechecked(mode, &txs)` after any intervening work
has been installed. `Recheck::Probe` rereads the affected selectors;
`Recheck::Delta` uses the ordered intervening effects. `Recheck::Full`
does the entire check at the vote with no preliminary call. Each voter
can independently fall back to Full. No preliminary response is a
commit or a reservation. Preserve original inputs for ordinary retries
after an uncertain dispatch. The [incremental study](research/incremental-order.md)
separates logical validation work from physical probes and charges
both the early call and the final order.

## Compare verified cut publication

On installed Complete Carry voters, `Leader::prepare_cut(mode, &txs)`
returns a term-local `PreparedCut` over one to eight completed inputs.
`Leader::publish_cut(cut)` consumes it. Flush any intervening work
first. `CutMode::Inline` and `InlineSeal` store complete commands
with the vote. `Reference` and `ReferenceSeal` also require a prior
durable deposit. Both Seal modes check the original encoded frames
before activating the serving suffix. An evicted or stale handle
is not a retry receipt. Keep the original inputs; after an uncertain
dispatch elect a new term and retry them via ordinary `certify`.
See the [matched cut study](research/cut-order.md) for the exact
measurement and crash protocols.

## Compare private installation ahead of release

On installed inline Complete Carry voters, `Leader::stage_waves`
takes one to three groups of already completed transactions. A
`WaveTrain` is bound to one term and starting cut. `await_wave`
waits for the next private installation; it is not a receipt.
`publish_wave(&mut train)` waits if needed and advances exactly
one group after majority application. Construct groups that depend
on an earlier reply only **after** that reply, in a new train.
Preserve the original transactions for ordinary retries after election.

Read `Replica::last_wave()` immediately after the vote packet.
`abandon_waves()` returns unused installation costs, not permission
to roll back an acceptance. `retire_waves_on_flush(true)` batches
at most three old handle closes. It does not delete the files.
Use `flush_projection()` on each voter to seal the last proof even
when the serving projection has no debt. Only use disposable
directories: the [wave study](research/wave-order.md) retains private
files and uses a different recovery layout from `backup::capture`.

## Read a closed outcome file

The [file study](research/file-order.md) consumes an already measured
`wave-order` report and traces. `file-order` writes new private files
only. `verify-file` checks both runner identities, replays the source
history and reconstructs all expected file bytes independently. It
also checks failed and successful repairs on separate copies. The
file reader has no current-read authority, election or client write
path. Neither a device completion nor a warm read here is a quorum
service measurement.

## Mount an independently held archive

Build the reference with `--features mount-trial` for the
[custody study](research/mount-order.md). `mount-order` needs the
pinned D048 files and the original D047 wave traces; it does not run
either earlier benchmark. `verify-mount` checks the complete chain
and both the physical and modeled costs. Keep the exact reference
executable for each stage. Use disposable directories only. The
independent storage domains in the cost model are not supplied by
the local test files.

## Compare compact generations and cold export

With `mount-trial`, `value-order` creates four fresh continuing
histories and compares their protected cold representations.
`scan-values` reads the sealed generations from that trial; it
does not republish the transactions. Keep both runner identities
and both printed pins. [`verify-value`](research/value-order.md)
reconstructs the scalar histories, packed values, parity, physical verification
charges and export answers, then checks the D049 cost control.
Use only disposable generated data. The repair exercise preserves
the damaged copy and does not install its replacement in a live store.

## Compare sector and page reads

`sector-order` under `mount-trial` reuses the pinned `value-order`
histories. It needs a new directory on a Linux block filesystem
supporting 512 B direct reads and reporting alignment. It records
per-thread and block-stack counters; it does not open raw devices.
[`verify-sector`](research/sector-order.md#reproduce) checks the
original evidence chain, the new files, temporal results and the
cost of keeping physical audit evidence live. This is a generated
fixture with public test keys, not an authenticated user service.

`fold-routes` under the same feature reopens those files with a
smaller resident index when their full ordered contents permit it.
It needs the original `sector-order` directory and pin, the D050
value directory and a fresh output directory. [`verify-routes`](research/route-order.md#reproduce)
checks the description and all answers against the earlier trial,
including omissions. Do not use the emitted bytes to reopen a reader.

`directory-order` uses the `fold-routes` report and pin as its
control. It creates two new irregular Guarded histories and compares
paid key lookups with exact exceptions on each eight-generation
volume. [`verify-directory`](research/directory-order.md#reproduce)
reconstructs the rows, physical files and cross-generation winners.
The caller selects the volume, not the winning generation.

`column-order` uses the pinned `directory-order` files without
republishing their transactions. It splits each history into two
volumes, builds an exact index of earlier times and compares paid
key lookups with a column dictionary. [`verify-columns`](research/column-order.md#reproduce)
checks both halves, all winners and the separate cost of the prefix.
This also requires `mount-trial` and a fresh output directory.

`fence-order COLUMN_DIR COLUMN_SHA256 FRESH` compares the full
holder walk and a fenced local owner on private copies of those
same files. Use `mount-trial`, a fresh local XFS destination outside
the input tree and the retained `column-order` report pin. The
runner exercises changes only on the copies. Keep the earlier files
and binaries for [`verify-fence`](research/fence-order.md#reproduce).
Neither the report nor the file modes establish exclusive ownership.

`custody-order FENCE_DIR FENCE_SHA256 FRESH` uses the same prerequisites
and new private copies. It compares full-volume verification with
retaining continuously observed holders during a one-pack repair.
Both reconstruct from three donors, charge the synchronised replacement
and test reads after the handoff. Keep the complete fence chain for
[`verify-custody`](research/custody-order.md#reproduce). The ordinary
store and its repair protocol do not use this experiment.

`overlap-order CUSTODY_DIR CUSTODY_SHA256 FRESH` runs two repair
schedules on separate private XFS copies. It changes the preferred
key copy, delivers a fresh grant before reclamation and tests
recovery and cleanup with an externally selected marker. Use
`mount-trial` and retain the entire custody chain for
[`verify-overlap`](research/overlap-order.md#reproduce).
Neither `ACTIVE` nor the trial receipt is a transaction decision.

`pair-order OVERLAP_DIR OVERLAP_SHA256 FRESH` starts from the
verified Late files of the standby trial. Under `mount-trial`,
prepare two roles concurrently on fresh local XFS copies and
compare a shared selection with two serial selections. Preserve the
complete earlier chain for [`verify-pair`](research/pair-order.md#reproduce).
One ready role can publish without its peer. The experiment does
not enable concurrent repair in the ordinary store.

`retire-order PAIR_DIR PAIR_SHA256 FRESH` uses the retained separate
arm of `pair-order` to compare inline and queued cleanup with the
same shared publication. Use `mount-trial` and fresh private XFS
copies. The runner tests delayed cleanup and name reuse separately
from timing. Keep the earlier files, reports and executables for
[`verify-retire`](research/retire-order.md#reproduce). Never replay
a cleanup ticket from a receipt.

`admit-order RETIRE_DIR RETIRE_SHA256 FRESH` compares the original
two reservations with a three-pair pool and a three-pair owner
limited to two cleanup jobs. The `mount-trial` runner copies the
settled inline arm, holds claims across a third preparation and
tests the selected files after interruptions. Retain the full chain
for [`verify-admit`](research/admit-order.md#reproduce). Timing for
the planning comparison comes from D059, not the forced incidents.

`readback-order ADMIT_DIR ADMIT_SHA256 FRESH` uses `mount-trial`
and copies D060's combined arm. Compare two individual selections
with a held or released read lease and one selection after both
members are ready. The trigger is a completed block read, not
thread launch. Preserve the original admission chain for
[`verify-readback`](research/readback-order.md#reproduce).
A completed readback is not a publication grant.

## Execution boundary

| Responsibility | Existing component and integrated use |
|---|---|
| Authority | [Complete quorum](../crates/engine/src/quorum.rs), three members and a nonvoting learner. An ACK follows majority application. The [local transport](../crates/reference/src/local.rs) retains term, generation and head checks. |
| Transaction | `Local::service_mut()` exposes the same leader `begin`, `point`, `range`, `put`/`insert` and `certify`. Read before writing. The four-position ordered validator preserves individual decisions, including aborts and reads. |
| Native reads | `view` obtains a current or recorded `View` from the quorum. `Read::Point`, `Read::Page` and `Read::Feed` keep the exact branch, cut and policy. The native latest-text path uses indexed blocks. |
| Subscription | [`Subscription`](../crates/reference/src/stream.rs) advances only when the handler accepts the entire page. Empty filtered pages count. Drain before `follow`. Persist the state with an independently protected consumer checkpoint. |
| Optional projection | [`Catalog`](../crates/reference/src/catalog.rs) installs a [two-unit mirror](../crates/reference/src/mirror.rs) from authorized deliveries. Its separate local sequence never replaces a domain position. An indexed translation preserves older cuts across replacement. |
| Maintenance | The replica ledger's audit reader runs in the existing audit lane. A mirror refresh advances pack, move and audit cursors. At 12 deliveries a worker builds a range-split replacement from a bounded snapshot. A later refresh catches up and verifies it before selecting it. |
| Recovery | The [live protocol](../crates/engine/src/quorum/live.rs) copies verified windows while the surviving majority serves. Promotion is an exclusive operator barrier. [Closed packages](../crates/reference/src/backup.rs) bind membership, domain, head, policy and all store digests to an external seal. |
| Physical decisions | The same bounded [compression policy](storage-policy.md) can decide whether to try compression on projection fragments. The engine still verifies the round trip and minimum savings. Calibration is explicit and synthetic. |

### Using the library

Use an authenticated actor supplied by the caller, not a value
from an untrusted serialized request. `Local::open` needs the
enrolled configuration and a unique increasing term. External
membership and access control are assumptions, not things an
actor number, term counter or file hash can provide.

`Catalog::create` starts at an authorized view. Call `refresh`
from the owner as commits proceed, then persist a trusted copy of
`selection()`. `open` requires that selection, not the highest
directory number. `recover` builds a fresh generation from a
matching authorized lineage and leaves the old material alone.
Treat failure to authenticate, incomplete coverage, stale policy
or interrupted selection as unavailable. Only a new authenticated
read of the same logical cut may replace a refused read. Never
substitute a stale result, missing hit or older live document.

The mirror changes key placement from parity to a split at key 16.
Every physical delivery stores metadata on both units. All mutations
of one delivery, its local-to-source map and source identities commit
together. A seal advances the covered prefix; unsealed tail rows are
checked for exact reuse, not treated as published. A changed policy
requires a fresh authorized rebuild. A page cursor is a logical
continuation, not a lease on old data. There is no automatic physical
erasure or unbounded-generation garbage collection here.

### Limits

This is a single-operator, local, trusted-peer reference. The stores
share a host and failure domain. Genesis and restores must never be
enrolled alongside the original cluster. The tested membership path
replaces member 0 once. The inline backup accepts only those two
membership shapes, closed stores and an aggregate 256 MiB per package.
Verify uses private scratch copies because opening a writable database
can change its bytes.

The reference keeps the existing small-key, bounded interactive and
replay profiles. The split builder buffers at most 256 deliveries.
Projection response pages are bounded but ranking can scan and sort
the entire selected study corpus. It is not an unbounded search
index. Operator-level fencing, independent media recovery, real
authentication, representative load, energy and deployment limits
remain [qualification requirements](baseline-multipb.md).
