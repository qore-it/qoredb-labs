# Verification record

## Catamaran: paired source and recovery writes — 2027-01-02

Findings: catamaran

[Results and pins](research/catamaran.md) · [Replay](research/catamaran-replay.md).
One generated 100 GB base, eight release trials in both orders and
host conditions. All recovered after writer loss. All four Twin
arms first rebuilt from the local base, checked index and pending
window with the selected tip as a fence. The independent full
walk of arm 2 matched 27,112 transactions, 104,224 events and
100,001,206,313 B. Checked all 40 trace digests. No pair met all
foreground requirements. No higher-throughput or production claim.

144 library and 98 integration checks per profile. The 21 child
exits covered a four-member publication, an ACK/write pair and a
pending delivery, including divergent files, lost replies and
torn records. A separate rollback control reproduced a cold stale
choice outside the trusted-freshness assumption. Sixteen structural
reports matched across profiles. Workspace formatting and strict
all-feature/all-target Clippy passed. No product path or pin changed.

## Convoy: ordered guarded groups over four key ranges — 2027-01-01

Findings: convoy

[Results and pins](research/convoy.md) · [Replay](research/convoy-replay.md).
Eight release trials from a fresh generated 100 GB logical base.
All restored after source loss; the independent walk of arm 2
regenerated 27,112 transactions, 104,224 events and 100,001,206,313 B.
Verified all 32 trace digests, selection chains, manifests and
the pending delivery. Both host conditions had measured coverage
in both orders. Only arm 7 (One, off) met the operating gates.
No complete matched throughput claim.

Per profile, 129 engine library and 94 integration checks passed,
including scalar equivalence, split budgets, lost worker, four
interrupted source commits and five interrupted selections.
Fifteen structural reports matched across builds; three variable
detail records carry per-store data and are not structural pins.
Workspace formatting, all-feature library check and strict
workspace all-target/all-feature Clippy passed. Test-only path;
no new public format, production source or installation decision.

## Outrigger: bounded receiver overlap during protected writes — 2027-01-01

Findings: outrigger

[Results](research/outrigger.md) · [Replay](research/outrigger-replay.md).
One fresh 100 GB logical base, 16 ordered release trials and a
preselected arm 5 regeneration. All 16 recovered with the original
retry outcomes and pending token. The full walk matched 103,072
events and 100,000,849,208 B. Verified all 48 trace digests,
ledgers, inventory and structural pins before removing the owned
trial. All four Overlap copies finished within 60 s and the
unconfirmed span never exceeded 128 MiB. None met the caller
limit. Retained the busy entry in 7 and device counter decrease
in 15; no full-panel performance claim.

Per profile, 94 engine library and 110 integration checks passed,
including worker failure, short reads, exact sync boundaries,
reordered waits and late credit. Fourteen structural reports
matched across profiles and against the protocols. Workspace
formatting and strict all-target, all-feature Clippy passed.
The receiver is test-only. Production remains at `2eecb191`
with no new installation, qualification or source decision.

## Lookout: live audit placement on the shared host — 2027-01-01

Findings: lookout

[Results](research/lookout.md) · [Replay and pins](research/lookout-replay.md).
All eight cells on a fresh generated 100 GB Scan history entered
below the pressure thresholds, and all four on cells delivered
the extra workload. Each audited 99,744,000,000 B before timing.
Separate ended with zero live audit debt in all four cells. It
had two raw p99 improvements over 20% but no comparison met all
foreground and audit conditions. No receiver met 60 s. All eight
recovered; the full arm 2 walk verified 103,072 events and
100,000,849,208 B. The timeline and page digests for every arm
matched before trial retirement.

Per profile, 82 engine library and 99 integration checks passed
across the audit, backup and related targets. Thirteen library
reports matched across profiles and their protocols. Formatting
and strict all-feature, all-target workspace Clippy passed.
Tests include sync failure without publication, future cuts,
late verification credit and malformed traces. The scope is
generated protected-write research only. Production stayed at
`2eecb191`: the statistics checker records a declared policy, not
provenance, and no authorized field workload or new operating
decision followed from these measurements.

## Crosswind: host activity during 100 GB recovery — 2026-12-31

Findings: crosswind

[Results](research/crosswind.md) · [Replay](research/crosswind-replay.md).
Eight release-only trials on one new generated history crossed
normal and injected load with deferred and paced transfer in both
orders. Valid counters and achieved load in all four pairs; only
one pair entered under low contention on both sides. Higher p99
and more source stalls together in 1/4, below the 3/4 rule.
All four paced runs had a source stall during receiver data sync.
None met all reserve conditions. All eight restored. The loaded
arm 2 walk matched 103,072 events and 100,000,849,208 logical B.
We checked ledger and timeline digests, selected files, inventory
and the independent audit before retiring the private trial.

Both profiles passed 52 backup library checks and 90 tests across
15 integration targets. Twelve structural library reports matched
across profiles and their protocol hashes. Workspace formatting
and strict all-target, all-feature Clippy passed. Separate from
that new evidence, a [review of earlier decisions](research/host-retrospective.md)
flagged contested rankings without rewriting historical results
or counting any old measurement as a new experiment.

## OPS-009: test with co-resident processes — 2026-12-31

Infrastructure: require both host conditions for new performance claims.

Reviewed production `44162a26` and `2eecb191` and acknowledged
[OPS-009](handoff.md#ops-009-performance-on-a-shared-machine).
All 20 proposed case IDs, owners, safety coverage, modes and metrics
matched the earlier inventory. Six cases now require separate
low-contention and representative concurrent-work evidence. The
full-restore case explicitly rejects an offline drill as evidence
for this application. Proposed inventory SHA-256:
`8edc146d6e0264a6ada87c14a4b0ecd7ea00f0dae49c5e69b368d0ada2273dbc`.
Production passed 167 checks per profile, strict lint, formatting
and operator verification. Readiness remained `not_frozen` with no
coordination blockers. No approved limits, source or installation
changed. Labs now requires [both conditions](shared-host.md) at
experiment admission, not only when a tail problem is suspected.

## Basin: carry the outstanding changes in the selection — 2026-12-31

Findings: basin

[Results](research/basin.md) · [Interruption controls](research/basin-exits.md)
· [Replay and pins](research/basin-replay.md). Ten process exits
selected four old and six new prefixes, with no half-pair. The
release-only six-arm comparison on a new 100 GB logical base
returned 2,556, 2,709, 4,096, 3,580, 4,065 and 2,721 timely
replies. Only arm 2 met both deadlines; none met the reserve
test. All six restored after writer and original first-index loss.
The independent audit checked the ledgers, all four binary
selections and the full arm 2 feed: 103,072 events and
100,000,849,208 logical bytes. We verified the three pins and
trial identity and removed only the generated trial.

Per profile, 40 backup library and 83 integration tests passed.
Eleven library reports matched across profiles and their protocols.
Formatting and strict all-feature, all-target workspace Clippy
passed. These are generated process and workload checks, not
evidence of multiple storage failure domains or a 1 TB run.

## Production mixed collector — 2026-12-31

Infrastructure: stream latency output and reread evidence for final pins.

Compared the 18 production surface files at `f006812f` and
`b7be4fbc` against both coordination digests. [Reviewed the sole
shared change](handoff.md#streaming-the-collectors-final-writes-and-reads)
and its mixed-only caller. Differential checks cover bytes, mode,
pre-existing destinations, serialization failure before and after
buffered output, and changed input while reading. Production
passed 166 checks per profile. The separate release test matched
2,188,648 latency values and the old file digest with 73,728 B
observed additional peak RSS for the streamed write and reread,
excluding the existing vectors and the legacy comparison. The
100 GB runner ceiling and the field qualification gap remain.

## Fairway: selection cost and one switch through a full transfer — 2026-12-31

Findings: fairway

[Measurements](research/fairway.md) · [Replay and pins](research/fairway-replay.md).
All six arms on one new 100 GB logical base recovered 4,096 replies
including the pending delivery after removing each generated primary
and first archive. Timely replies: 3,190, 2,528, 2,534, 4,096, 4,096
and 3,255. Arms 3 and 4 met the combined deadlines; none met both
the deadlines and reserve. The independent release audit of arm 2
matched 26,536 transactions, 103,072 events and 100,000,849,208 B.
We checked protocol and structural pins, ledgers, selected layer
digests and scratch identity before deleting the generated trial.

Debug and release each passed 34 backup library tests and 82 tests
across 15 integration targets. Nine library markers and Lockgate
matched across profiles. Formatting and workspace Clippy with all
targets, all features and warnings denied passed. The load, six
comparisons and full audit were explicit release-only tests. These
are same-host generated results, not production qualification.

## Lockgate: interrupt a change of backup at the same event head — 2026-12-31

Findings: lockgate

[Checks and replay](research/lockgate.md). Both profiles matched
the same report. Each removed the generated primary, held an old
reader through eleven child exits and recovered the selected
package after deleting the local pointer. Four local pointers led
the selection. All eleven recovered the correct decisions, feed
and pending token. A missing selected package refused rather than
serving an earlier generation. Cooperative locks and same-host
syncs do not prove independent failure survival.

## Production telemetry reader — 2026-12-31

Infrastructure: avoid loading the entire service trace to verify or restore.

Reviewed production `f006812f` against `8ef3e4bc`: both consumers
share [line-by-line telemetry verification](handoff.md#streaming-the-existing-mixed-evidence)
with unchanged file cap, final LF, pinned bytes, identity and
resource checks. Debug and release each passed 162 tests, plus
the separate opt-in release check of 60,000 generated rows
(97,805,547 B; observed increase in peak RSS 237,568 B).
This is neither a bound for arbitrary accepted lines nor a larger
database run. Production readiness remains blocked on field inputs.

## Sluice: paced and unrestricted recovery under the same arrivals — 2026-12-31

Findings: sluice

[Results](research/sluice.md) · [Replay](research/sluice-replay.md).
The six release trials on one new 100 GB generated base returned
512, 431, 512, 512, 512 and 512 timely protected replies. Both paced
arms wrote over 3 GiB within the offer window and finished the
checked restore in under 60 s. The unrestricted arms finished sooner,
but one missed 81 replies. The two deferred-copy controls were not
eligible for the combined result. All six reconciled after source
deletion. The preselected arm 2 full walk verified 100,384 events
and 100,000,105,789 B. The load, six arms and audit were explicit
release-only runs. We checked the phase and coverage ledgers before
removing the generated scratch.

Each profile passed 30 backup-library checks and 80 checks across
14 engine integration targets. Eight library reports matched their
protocols and were identical across profiles. Workspace formatting
and strict all-feature/all-target Clippy passed. The six measured
arms used the same pre-service package; they did not run a full
transfer's worth of sustained arrivals, or establish a 1 TB result.

## Quay: the newest complete pair is not necessarily selected — 2026-12-31

Findings: quay

[Evidence and replay](research/quay.md). Ten real child exits
interrupted a slot publisher before or after the local operation,
slot writes, retained selection and reply. Two latest readable
pairs were unselected. All 248 exposed replies matched after
removing the generated primaries and recovering from protected bases.
Selected outcomes were checked before retry, including a same-head
read-only result. The separately retained file was on the same host.
This was not a device loss or a measurement of selection latency.

## Production mixed evidence reader — 2026-12-31

Infrastructure: integrate streaming checks into the legacy verifier and restore.

Reviewed production `8ef3e4bc` against `7b0fa874`. Both consumers
now [stream the original receipts and latency arrays](handoff.md#streaming-the-existing-mixed-evidence).
The 31,250-cycle generated input checked 2,000,000 positions,
24,000,000 receipt bytes and 15,355,336 latency bytes. The order
digest matched the earlier 100 GB shape. This was not an ingest
or restore of that much application data. The existing gates,
selection and shared files did not change. Production passed 158
checks per profile plus the opt-in release reader test. Readiness
still lacks a frozen installation and workload and a pinned run.

## Capstan: matched 100 GB recovery during transfer — 2026-12-31

Findings: capstan

[Matched runs and limits](research/capstan.md) · [Replay](research/capstan-replay.md).
One new generated 100 GB base supplied five fresh trials in order:
ordinary, files, slots, slots, files. By the deadline they returned
512, 229, 234, 512 and 264 replies. **The repeatability gate failed.**
Every protected source disappeared with a nonempty partial receiver
smaller than the base. All four recovered the outstanding two records
and reconciled the newer actions. The independent full walk of arm 3
checked 25,192 transactions, 100,384 events and 100,000,105,789 B.
No 1 TB database run or device-level guarantee is implied.

Both profiles passed 24 backup-library tests and 80 checks across
14 integration targets. All six compact library reports matched
across profiles and the frozen protocols. The release-only load,
five measured arms and full audit ran separately. Verified the
phase sums, time overlap, selections and scratch identities before
retiring generated files. Workspace formatting and strict
all-target/all-feature Clippy passed.

## Jetty: primary loss before the receiver exits — 2026-12-31

Findings: jetty

[Evidence and replay](research/jetty.md). A real restore child
reported its first full buffer and waited. The parent verified a
1 MiB partial file and no published target, removed the generated
primary, checked the child was still alive and released it to exit
73. The partial stage was unusable. A fresh restore from the retained
base and archive recovered all eight replies, including the original
pending token. Seven damaged or missing dependency cases refused.
This is process interruption on one host, not independent media.

## Joint statistics verifier — 2026-12-31

Infrastructure: review OPS-008 and mixed-statistics.

Reconstructed the 18 production surface hashes at `7799b5a2` and
`909e81e2`. Only a help line in `src/main.rs` changed in the shared
inventory. Reviewed the separate command, receipt reuse, tokenizer,
rank bounds and `7b0fa874` policy cases. [OPS-008](handoff.md#ops-008-checking-receipt-and-latency-statistics-together)
and the exact surface were acknowledged. Production passed 151
checks per profile. The opt-in release stream test handled a
2,400,000,000 B receipt file and 2,601,757,820 B latency file
together for the 10 TB schedule. It did not run a database at
that size. P001, existing gates and field prerequisites did not move.

## Mooring and Watchpost: recoverability versus timely replies — 2026-12-31

Findings: mooring, watchpost

[Mooring](research/mooring.md) · [Replay](research/mooring-replay.md)
· [Watchpost](research/watchpost.md). The release run loaded a new
100,000,000,000 B generated history and transferred a verified
pre-service base. **Service failed:** 218 of 512 scheduled requests
were issued and 217 replied by the deadline. The worker kept up
with issued calls. All replies eventually completed before the
transfer returned. The generated source was deleted after transfer.
The fresh recovery walk verified all 100,384 events, 25,192 business
transactions and 100,000,105,789 B. We checked identity, the final
receipt and empty outstanding queue before retiring the owned trial.

The separate selector's 36 combinations admitted the current state
and the indistinguishable simultaneous rollback of all evidence.
It refused the other 34. Nine controlled stops checked persistence
ordering without claiming device loss or power-failure safety.
The tests used separate same-host paths, not independent custody.

Both profiles passed 18 backup library tests, 79 checks across 13
engine integration targets and the Watchpost integration test.
Workspace formatting and strict all-target/all-feature Clippy passed.
After sharing the existing scratch checks between test modules,
the four library pins were unchanged. Watchpost matched its pin
across profiles. The ignored release load, transfer and recovery
walk ran separately. No user history or service change.

## Production receipt-stream review — 2026-12-31

Infrastructure: review OPS-007 and the standalone mixed-receipts validator.

Reconstructed all 18 production surface hashes at `1e4c6b4f` and
`0fb170b8`. The only shared change was a help line in `src/main.rs`.
Reviewed the dispatcher, stricter per-lane arrival check, packed
order reconstruction, pin and file-identity checks, and follow-up
`7799b5a2` including same-size replacement and in-place truncation.
Acknowledged [OPS-007](handoff.md#ops-007-validating-large-receipt-streams)
and the exact reviewed surface. Production passed 142 checks per
profile. Its opt-in release test validated generated 24 MB, 240 MB
and 2.4 GB receipt files, not the databases those schedules describe.
Both project checks were ready. P001, configured target and missing
installation evidence are unchanged; no approval or deployment.

## Breakwater and Lifeline: live-copy boundary and post-cut recovery — 2026-12-31

Findings: breakwater, lifeline

[100 GB comparison](research/breakwater.md) · [Replay](research/breakwater-replay.md)
· [Recovery controls](research/lifeline.md). The release-only opt-in
run appended 25,000 four-event transactions in one history with one
intermediate close/reopen. It retained 100,000,000,000 logical bytes
before growth. We verified both packages, restored the short-read
image, checked every event and audited 100,000,000,017 B at position
25,002. A separate comparison of the two closed packages matched
every key and value in all 266,402 rows. The original had advanced
to 25,003. Retired the generated scratch after verification.

The separate small reply-gate test captured four suffix records,
deleted the source and recovered exact outcomes and the delivery
checkpoint. It withheld all four replies until the base was ready.
The eager control lost an acknowledged effect. A capture error
also blocked new admissions. Six loss cases used controlled stops,
not power or device loss. Both structural markers matched across
debug and release and the release scale result matched its protocol.

Each profile passed 15 distinct backup-library checks and 79 checks
across 13 engine integration targets. The five opt-in scale tests
(including both load invocations of one test) were separate from
that panel. Workspace formatting and strict all-target/all-feature
Clippy passed. No source pin, production command or format change
in Labs. No user data or field qualification.

## Production scale preflight — 2026-12-31

Infrastructure: review OPS-006 and the shared production interface.

Reconstructed all 18 committed production file hashes at `2aa14cb7`
and `e0316dca`. Only `src/main.rs` changed in that inventory, adding
one usage line for `mixed-plan`. Reviewed the separate dispatcher,
capacity calculation and the follow-up `1e4c6b4f` for whole-cycle
rounding, store admission and backup-volume independence. Verified
the exact [notice and surface](handoff.md#ops-006-capacity-planning-is-not-a-run)
before acknowledgement. Both peer checks were clear. Production's
134 checks passed per profile. Readiness remained blocked on the
unfrozen field inputs and absent pinned run; P001 still requires
the offline backup window that the intended application cannot use.

## Towline: recover post-backup decisions — 2026-12-31

Findings: towline

[Evidence and replay](research/towline.md). Matching the entire
feed and counters lost three of six guarded decisions and changed
a read-only retry to a conflict. Re-reading a separate ordered
fixture preserved every result after an interruption and replay.
Deleting the last nonwrite did not change the expected business
head but failed the independent inventory check. No capture
mechanism or delivery-checkpoint recovery is implied.

## Stillwater: copy a single live snapshot — 2026-12-31

Findings: stillwater

[Protocol, evidence and replay](research/stillwater.md). In Scan and
AllocatorSnapshot the copier held position 10, the writer reached
12 and the recovered image matched the earlier state. Taking the
consumer row from a later state instead gave a package with a valid
checksum, matching event feed and an impossible combination of
durable outcomes. The single-snapshot path did not produce that mix.
The empty-image and negative tests exercised changing table inventory,
unsupported layouts, mid-copy cancellation, a source audit failure,
an insufficient package cap and truncation.

Reviewed [OPS-005](handoff.md#ops-005-no-planned-writer-shutdown-for-backup)
against production `325f3b57` and `2aa14cb7` and the ordinary
backup lock. Acknowledged the exact notice, not resolution of the
capability gap. P001, the package format, the public service and the
field plan remain unchanged. No representative data was accessed.

Across these two studies each profile passed 161 distinct checks:
11 backup library tests (seven Stillwater), four Towline tests,
74 engine integration controls, 67 CLI service tests and five
release-audit tests. Both structural reports matched their protocol
and report pins in debug and release. The live snapshot and the
post-cut inventory are separate fixtures, not a combined drill.

## Twill: price the changes against every eligible base — 2026-12-31

Findings: twill

[Decision and byte ledger](research/twill.md) · [Replay](research/twill-replay.md).
The compact paid control reproduced 1,542 decisions and both access
signatures. All 43,761 eligible recipes matched their predicted
lengths and decoded. Enumeration checked three objectives on 98,304
small histories. The three full wire schedules matched cold reads,
verified output and original nodes through 517 publications.
No schedule paying for complete literal items fit the dispersed
budget, even without recipe headers and tags. The two independent
wire minima were incompatible.

The first parallel regression runs reached their time limits during
Skein. Both stopped. We retained the 110 debug and 123 release passes
and ran the interrupted and unstarted cases by exact name, one
profile at a time (35 debug, 22 release). With the separate 15 Twill
checks, both sets matched the full 160-test library inventory. The
negative controls included inconsistent child pins, unavailable
bases, impossible ages, interrupted writes and order damage. No
ordinary store, production source or release interface changed.

Workspace formatting and strict all-feature/all-target Clippy passed.
Both profiles passed 206 checks: the 160 library tests, 19 reference
integration checks, one API doctest and 26 ordinary engine controls.
All nine structural reports matched byte for byte across profiles.
The reports and frozen protocols matched their respective pins.

## Eyelet: carry a checked address or pay for compact selection — 2026-12-31

Findings: eyelet

[Decision and limits](research/eyelet.md) · [Replay](research/eyelet-replay.md).
All four Paired arms verified the same 1,542 decisions and both
copies of every pack. Direct eliminated 13,878 order reads while
checking all prior packs. A damaged non-root order leaf separated
the guards: direct still planned the write, while the paid control
refused. Neither plan published. Keep the compact paid control.

The mixed history covered widths 1–8, forks, nonwrites, old cuts,
retries, repeated moves, acknowledgments and reopen. Seven child
exits tested move and cutoff selection. Corrected the initial
cutoff test to check physical revisions, not a format change the
helper does not make. The stored format experiment is test-only;
no P001, ordinary store or release interface changed.

Workspace formatting, strict all-feature/all-target Clippy and 191
checks per profile passed: 145 reference library tests, 19 reference
integration checks, one API doctest and 26 ordinary controls. All
eight structural reports matched across debug and release and
against their pins.

## Skein: verified reuse and the last order leaf — 2026-12-31

Findings: skein

[Evidence](research/skein.md) · [Replay](research/skein-replay.md).
All five Paired arms checked the same 1,542 decisions and 4,626
dispersed predecessor references. Shared triples made 1,170 real
pack reads; all 256 intervening caller boundaries required the
previous ACK. Even the ideal renewal calculation missed in every
arm when it retained the required terminal order leaves.

The 1,792 static loss cases distinguished mixed copies and skipped
neighbours. File tests separately exposed loss during one call.
Four process interruptions recovered either all three split packs
or none of them. No public cache, split policy or production change.

Formatting, strict workspace Clippy and 178 checks per profile
passed: 132 reference library tests, 19 reference integration checks,
one API doctest and 26 ordinary engine checks. All seven compact
reports agreed byte for byte across debug and release and matched
their pins. The three input-rejection panic tests were expected.

## Clasp: guard coverage versus readable predecessors — 2026-12-31

Findings: clasp

[Results](research/clasp.md) · [Reproduction](research/clasp-replay.md).
Three real, generated Paired histories agreed on the complete
normalized 1,542 decisions, including 5,654 events. All 514 packs
per arm were verified after reopen. A stamped live predecessor
avoided position and payload reads on the dispersed interval.
After both older copies were removed, only the covered preview
still planned a commit. Neither preview published. Reject that
substitution; keep full validation outside the experiment.

The generated tests covered a same-group phantom, missing guard,
first conflict order, old pins, branch isolation, delete/restore,
retry, delivery, relocation, malformed state, erroneous construction
and the exact guard byte and range limits. No ordinary-store format,
public guard option, production candidate or qualification change.

Workspace formatting and strict all-feature/all-target Clippy
passed. Debug and release each passed 157 checks: 111 reference
library tests, 19 tests in six reference integration targets, the
API doctest and 26 ordinary engine checks. Six structural reports
matched across profiles and against the documented pins.

## Pleat: one verified base and one replacement differential — 2026-12-31

Findings: pleat

[Two intervals and input bounds](research/pleat.md) · [Layout and
failure cases](research/pleat-layout.md). The replay reproduced both
of Tuck's Keel access signatures through 517 publications. On the
dispersed interval, 9,814 additional base fetches helped reverse a
53.3% output saving at the 4 KiB tariff. Even with free recipe bytes
the best renewal schedules missed if only one class of input was
free. Compare which predecessor facts guarded writes must fetch.

The model checked the reconstructed pages, interrupted staging,
retirement after repeated edits, split paths, wrong bases and address
exhaustion. The real Paired control, not a new on-disk differential
engine, handled transactions and reopened. No change to a deployed
format, production candidate or qualification.

[Replay](research/pleat-replay.md) passed workspace formatting,
strict all-feature/all-target Clippy and 120 checks per profile:
100 reference library tests (18 Pleat), 19 checks across six
integration targets and one doctest. All five structural reports
matched between debug and release and against their pins.

## Tuck: sharing verified blocks across changed paths — 2026-12-31

Findings: tuck

[Comparison and limits](research/tuck.md) · [Reuse rule](research/tuck-layout.md)
· [Replay](research/tuck-replay.md). The Paired and Darn stores
agreed on logical accesses through 517 publications and 1,542
decisions. The in-memory layout checked each replacement and
independently audited the 336 then 950 reachable pages. Old pins,
fork, pending delivery and sampled retries survived real control
reopens. A sibling counterexample lost a still-selected leaf.
Changed-set checks did not attest to untouched history.

The first interval fit the 4 KiB planning screen under the model.
The dispersed interval changed at least 20 leaves per triple.
Charging only a write and check per leaf already missed by
14,486,568 B. Pivot from host choice to changing which bytes must
be replaced. No engine setting, independent custody, field evidence
or production selection changed.

Workspace formatting and strict all-target, all-feature Clippy
passed. Both profiles passed the reference library, six Keel,
Weft and Darn integration targets and the API doctest. The final
five Tuck tests passed in both profiles, including the additional
untouched-child corruption check. All four structural reports
matched byte for byte across profiles and against their replay pins.

## Darn: partial writes with complete verification in Keel — 2026-12-31

Findings: darn

[Mechanism](research/darn.md) · [Costs](research/darn-cost.md) ·
[Replay and pins](research/darn-replay.md). Five file-backed
comparisons preserved the same 771 decisions, exact and changed
retries, four moves and 770 remaining transactions. Each also
ran two sets of 40 relocations at fixed population with a restart.
Against Weft whole pages, prediction wrote 56.8% fewer index
bytes but submitted 1,841 more spans. The 4 KiB sensitivity
reversed the total traffic advantage. Keep v3 opt-in.

The small model checked 625 histories and 1,875 switches. The
group and relocation matrix exercised 76 child exits across four
layouts. Additional tests interrupted repairs and extent growth,
reused an abandoned revision, measured the abandoned work separately
and rejected damage to selected pages, including an older request
leaf on both hit and miss. Two stale pages in one extent shared
one corrective sync. No host power-loss or device guarantee.

Workspace formatting and strict all-target/all-feature Clippy passed.
Debug and release each passed **235 checks**: 131 in 48 integration
targets, 77 reference library tests (53 Keel), 26 ordinary-store
controls and one API doctest. All **52** compact reports matched
across profiles and against their pins, including all 51 earlier
reports. No change to the ordinary store, P001 or deployment.

## Weft: paired index publication in Keel — 2026-12-31

Findings: weft

[Matched results](research/weft.md) · [Reproduction](research/weft-replay.md).
The original JSON layout and both opt-in v2 layouts passed the
ordinary-store comparison. All three replayed the same decisions
and changed-intent refusals with four physical moves. Changed
pages went from 3,837 individual file syncs to 486 extent syncs,
at the cost of higher allocation. The final bank address was
widened after the first capacity check; tests crossed the old
limit and accessed the highest address in separate sparse files.

The group and relocation matrix covered 50 child exits over
three layouts. Additional exits exercised corruption, retained
roots, metadata-only changes, abandoned revision reuse, recovery of
non-root changes and a 2,048-mutation extent crossing. Review moved
root and tip verification ahead of retirement and added accounting
for logical pages retired during recovery and abandoned extent bytes.
No cloud access, hardware timing, ordinary store format change or
production action.

Workspace formatting, strict all-target/all-feature Clippy and the
API doctest passed. Each of debug and release passed 125 checks in
46 integration targets, 64 reference library tests including 40 Keel
checks, and 26 ordinary-store controls (215 per profile). All 51
compact reports matched including the 50 earlier pins. The paired
project check stayed ready on P001.

## Keel: first integrated next-generation engine — 2026-12-31

Findings: keel

[Guide](keel-engine.md) · [Evidence](research/keel.md) ·
[Reproduction and pins](research/keel-replay.md). The new Labs
engine accepts real requests using its own durable format. Compared
guarded decisions, pinned versions and inherited and private feeds
against the ordinary engine before and after reopen. Tested mixed
outcomes within groups, failed last-member admission, exact retries,
NUL-containing keys, logical deletion, stale consumer ACKs, missing
or altered files and exclusive writer locking.

Fourteen child exits interrupted group publication or relocation
at seven boundaries. Four more damaged a selected switch and
required refusal. The original cursor replayed all 770 remaining
transactions after growth to 257 packs, four moves and fresh opens.
The first debug run wrote 15,045,775 B of index and control metadata
for 771 decisions. Keep the checked transition; this is not a
competitive throughput or multi-PB service result.

Workspace formatting, strict all-target/all-feature Clippy and the
Rust API doctest passed. Debug and release each passed 120 tests
across 44 integration targets, 46 reference library tests (22 in
Keel) and 26 ordinary-engine controls: 192 checks per profile.
All 50 compact reports matched byte-for-byte, including the 49
earlier pins. The paired check stayed ready on P001 without
changing any shared release surface or source selection.

## Shared membership packets and routing renewal — 2026-12-31

Findings: needle, twine, loom, selvedge

[Reproduction and pins](research/needle-replay.md).
[Needle](research/needle.md) grouped three full origins into one new
512 B membership page. Review caught intermediate page reads, a
scope byte occupying caller ID space, and incomplete recovery and
global admission checks. The final trial covered identical full IDs
in both scopes, withheld intermediate pages, stale cached negatives,
re-sealed false sources, interrupted selection, and a 1,089-position
capacity and replay run. The trusted gate stays live.

[Twine](research/twine.md) checked 83,090 probes and found that
even two repeated coordinates can take a miss through 128 edges.
[Loom](research/loom.md) checked a cumulative retirement bound on
9,975 labelled prefix optima and a longer six-arena control.
[Selvedge](research/selvedge.md) priced folds and timely publications
without billing the first page twice, including older additions on
repeated drains. The [two online profiles](research/selvedge-tiers.md)
distinguish stored seals, paid retrieval and cache refill. No provider
or physical trial, permission, production change or qualification.

Workspace formatting and strict all-target, all-feature Clippy passed.
Debug and release each passed 112 checks across 42 targets. All 49
compact reports matched byte-for-byte, including all 45 previous
pins. The four new protocol digests and synthetic-only flags matched.
The 194-entry catalog had no open plans. The paired check remained
ready on P001 with no new candidate or installation.

## Promoted boundary records and online tiers — 2026-12-31

Findings: tenon, lintel, rake, apron

[Reproduction and pins](research/tenon-replay.md).
[Tenon](research/tenon.md) checked 107 ordinary decisions, exact
retries, changed intents and replay with all membership files offline.
Review found a missing independent set comparison, insufficient
post-switch verification of a retained pivot, and an admission check
needed on the staging path. The final trial refused those faults
and a 65th leaf, then reopened 513 decisions across two prefixes.
The seven-update comparison measured 35 versus 23 record changes
and 4,088 versus 644 membership file bytes before readback.

[Lintel](research/lintel.md) tested 129,536 combinations of small
cut and position vectors, plus 2,260 mixed-width block shuffles.
[Rake](research/rake.md) checked 171 batch partitions, 144 small
buffer cases and all 61 scale certificates. [Apron](research/apron.md)
replayed the prior stock and placement rows. The [two profiles](research/apron-tiers.md)
reconciled the same baseline before rounding, separating local
workspace, protected block work and immutable online object traffic.
No cloud or device trial, monetary quote or production change.

Workspace formatting and strict all-target, all-feature Clippy passed.
Four new tests and 104 earlier checks passed per profile. All 45
compact reports matched across debug and release. All 41 previous
pins, including the shared Fret population calculation, held.

## Factored names and the cost of moving a boundary — 2026-12-30

Findings: spool, heddle, fret, notch, welt

[Replay and pins](research/spool-replay.md).
[Spool](research/spool.md) recovered 107 ordinary decisions, replayed
all with the membership files offline, refused 107 changed intents
and returned 107 exact retries without writing. A width change kept
old positions and tape bytes; after six further submissions to narrow
and wide owners, 29 decisions matched both ways. Review found incomplete
interrupted tape verification and noncanonical padding acceptance.
The final trial refused both. Sharing proof reads reduced one
populated negative's proof from 10,752 to 640 B.

[Heddle](research/heddle.md) checked 574,340 byte-allocation
transitions and real neighbor-preserving updates. [Fret](research/fret.md)
checked 3,600 nonempty allocation maxima and the finite alphabet
limit. Keeping fractional information reversed the apparent 28-slot
fit at 32 prefix bits. [Notch](research/notch.md) priced the same
weekly moves on simultaneous sparse stock. [Welt](research/welt.md)
tested the uniform padding relaxation with 232,920 skipped-slot
checks. Separate literal cut changes failed even at the direct-read
price. This is conditional on the update, placement and scan rules.

Formatting and strict all-target, all-feature workspace Clippy passed.
Four new tests and 100 regression checks passed per profile. All
41 compact reports matched across debug and release. All 36 earlier
pins held; the shared input, placement and population checks agreed.
Generated evidence only. No new production source or qualification.

## Range carries and resident routing — 2026-12-30

Findings: shuttle, pitch, cleft, thimble, clamp

[Reproduction and pins](research/shuttle-replay.md).
[Shuttle](research/shuttle.md) recovered 107 decisions by both keys
and positions. Review exposed copyable authority, reliance on unpinned
tape seals, a prefix scan, scope conflation and a disconnected
reservation guard. Final checks covered old readers and proposals,
actual ninth-admission refusal, re-sealed tape and journal faults,
both interruption cuts, and all-zero and maximal IDs on two scopes.
Eight two-step carries changed 576 data bytes with 308 two-way
rechecks. The full file trial hit the 64-leaf limit at position 513.

[Pitch](research/pitch.md) exercised 69,345 rank transitions and
matched 300 small maxima after accounting for the first leaf.
[Cleft](research/cleft.md) compared marked-block counts and 18,711
packed-cut lookups per scale. [Thimble](research/thimble.md) checked
31,320 byte layouts and the original service prices. The separate
screens disagreed on which widths could fit. [Clamp](research/clamp.md)
kept the future offers fixed while varying old adjacent pairs.
All 234 small histories preserved the intended moves. At 2 PB none
of the 1,250 extended grid points survived both resident routing and
the seven-transfer drain price. This is not a general database bound.

Workspace formatting and strict all-target, all-feature Clippy passed.
Six new and 94 earlier tests passed per profile. All 36 compact
reports matched across debug and release, including 31 prior pins.
Protocol and model inputs, population hashes and control rows agreed.
Synthetic only. No new production source or qualification.

## Causal receipt hints and forced movement — 2026-12-30

Findings: rivet, vise, ballast

[Reproduction and pins](research/rivet-replay.md).
[Rivet](research/rivet.md) recovered the same 107 ordinary decisions
under two arrival-time policies. Taking an open slot before moving
old members eliminated 55 corrections on that fixture. The movement
arm checked 4,400 decisions in both directions across relocations.
Review found insufficient staged identity checks, a possible allocator
collision on rollback and uncollected predecessors after selection.
The final trial rejected six re-sealed substitutions, fenced stale
readers and proposals, recovered two superseded files after an
interrupted switch and accounted for all 343 blobs.

[Vise](research/vise.md) checked 16 and 65,536 early assignments
against six feasible suffixes. All 24 corresponding file runs
displaced exactly half the early choices. [Ballast](research/ballast.md)
enumerated 1,835,184 small assignments, checked 33,110 backlog maxima
and exercised four forced writes to four separate leaves in files.
The 36-slot majority case missed the 2 PB budget even with free
queries and old input. The [dense controls](research/ballast-service.md)
tested 60,016 layouts, including 42,284 compatible paired choices.

Workspace formatting and strict all-target, all-feature Clippy passed.
Four new checks and 90 regression checks passed per profile. All
31 compact reports matched between debug and release, all 28 earlier
pins held and protocol, common input, placement and pressure rows
agreed. Generated evidence only. No production or release change.

## Mixed membership sectors and replay handles — 2026-12-30

Findings: inlay, crowding, tandem

[Reproduction and pins](research/inlay-replay.md).
[Inlay](research/inlay.md) matched 6,694 two-direction rechecks
per clean arm on the same 107 ordinary decisions. The split translated
all 51 old handles without changing the original tape prefix. Mixed
outputs reduced successful membership writes from 47 to 24. Review
found that trailing padding was counted as dead slots and that
unsealed later answers and stale selectors needed explicit protection.
The final run separated nine dead and 24 unused slots, refused damage
on both dependent lookups, and rejected four staged split substitutions.
All 76 negatives reached populated owners and used no tape bytes.

[Crowding](research/crowding.md) checked 1,344 joint high-load
placements. Accounting for both boundary and final waiting matched
all 125 offline optima, with 1,762 exemption comparisons and 70
feedback games. Even the separate old/new price excluded the 28-slot
fixed input at 2 PB. [Tandem](research/tandem.md) checked 622,496
permutation cases, 594 one-page arithmetic controls, all 40,320
orders in an eight-name cover and 262,144 packed handle round trips.
The final grids require enough prefix bits for every original group.

Workspace formatting and strict all-target, all-feature Clippy passed.
Seven new-target tests and 83 earlier checks passed per profile.
All 28 reports matched across debug and release; all 25 prior pins,
common control rows, protocol and planning inputs agreed. Generated
files and conditional bounds only. No production or release change.

## Regional refresh and reversible cold receipts — 2026-12-30

Findings: bobbin, toll, recompose, dogleg

[Reproduction and pins](research/bobbin-replay.md).
[Bobbin](research/bobbin.md) matched 7,129 live two-direction
rechecks and 107 decisions after cold reopen. Three relocations
preserved the ordered tape. A changed region published while a
different leaf was withheld; the affected lookup refused. Loss of
the second sector of a straddling answer blocked both directions.
Review uncovered a global file census in peak tracking and unchecked
retirement lists. The final publisher counts bytes incrementally,
validates the difference of the two affected paths and refuses
forged and stale cleanup. A separate final census found all 41
blobs reachable.

[Toll](research/toll.md) checked 3,366 exact small games with paid
cache refills, including 960 partial-clearing comparisons. Free cache
relocation invalidated the bound on both retained counterexamples.
The fixed-input proof checked 829,530 local cache inequalities and
132,843 consecutive schedules. A second review checked the use of
consecutive intervals, singletons and integer thresholds.

[Recompose](research/recompose.md) recovered the Slot and Folio
controls, compared all 60,016 split placements per capsule width at
both sizes and checked the two sides of the affordable input share.
Changing from 104 to 88 B makes a second direct read affordable at
2 PB in isolation. It still cannot fund full regional reconstruction.

[Dogleg](research/dogleg.md) verified 921,600 sector results in
460,800 paired cases. The worst linked read fell from six sectors to
four. A further 12,096 map-driven queries reached the same maxima.
All 155 placement-mask/loss-class pairs agreed with the price model.
Dispersed whole-sector changes still failed the 2 PB price.

Workspace formatting and strict all-target, all-feature Clippy
passed. In each of debug and release 18 checks across five new
targets and 63 prior checks passed. All 24 compact reports matched
byte for byte; all 19 previous hashes matched the published pins.
No physical qualification, production change or deployment.

## Temporary membership and permanent settlement — 2026-12-30

Findings: ferry, prefix-route, landing

[Replay and pins](research/ferry-replay.md).
[Ferry](research/ferry.md) checked 38 target-size profiles against
permutations, 15,318 calendars, and 2,163 thresholds each for exact
dynamic programming and greedy closure. With 230 cold days, every
calendar has an adjacent pair of complete global prefix maps requiring
at least 2,763,602,556,113 B at the tested cell price, even with free
page selection.

[Prefix route](research/prefix-route.md) replayed 1,079 outcomes across
live cuts. All 107 cold outcomes and 76 negatives matched after reopen.
Review found that checking only drained roots missed a front-lookup
gap. The final test checks unswitched and missing capsules, a page
with two slots left, interrupted publication after one or both renames,
cleanup after a partial write set, a rejected re-sealed omission,
revocation and a reader spanning page withdrawal. Of 25 pages written,
12 were retired, six abandoned and seven selected.

[Landing](research/landing.md) checked six page shapes, 124 controls
and 2,700 compressed versus expanded prefix costs. At the mature 2 PB
exposed tariff no whole-batch closing limit meets the ideal routing
requirement. Smoothing conversion changes the question.

Workspace formatting and strict all-feature, all-target Clippy passed.
In debug and release, 11 new-target and 52 prior checks passed per
profile. All 19 compact reports matched across profiles and all 16
prior hashes matched their pins. Calendar rows, protocols, planning
inputs and repair-code parameters agreed. No physical qualification,
production change or deployment.

## Unordered membership batches — 2026-12-30

Findings: shoal, thinnest, youngest

[Reproduction and pins](research/shoal-replay.md).
[Shoal](research/shoal-files.md) matched all 107 generated decisions
and rejected changed intents. Each cold hit used one membership
sector; 76 misses read no outcome sectors. A read-only handoff
invalidated the old miss. Re-sealed substitutions failed at the
publisher; the earliest retry survived losing one root home.
Of 36 written pages, seven remained selected after 27 superseded
and two abandoned pages were removed.

The [waiting-area check](research/shoal-finite.md) never exceeded
the optimum in 1,600 cyclic cases. The [feedback game](research/thinnest.md)
matched the immediate-choice formula in all 1,056 cases. An
independent review checked the 2 PB routing arithmetic and the
[youngest-member argument](research/youngest.md). The latter
checked 5,143 balanced chronological assignments and 168 small page
moments. Do not charge a cumulative bound to one replacement week.

Workspace formatting and strict all-target, all-feature Clippy passed.
Each profile passed 12 tests across the three new targets and 36
earlier target checks. All three new and eleven earlier compact
reports matched in debug and release. No physical qualification,
production changes or deployment.

## Detached membership and repair — 2026-12-30

Findings: slot, spoke, line-share

[Replay and pins](research/slot-replay.md). The [file trial](research/slot-files.md)
matched 52 ordinary outcomes including eight non-writes and rejected
changed retries. The 76 misses used 74 directory sectors and no
capsule reads. A stale splitter, a re-sealed overlapping key range,
an omitted member, a valid reference to a different decision and
changed bytes before release failed closed. The earlier 5,304 B
of capsules survived extension without rewrite.

[Spoke](research/spoke.md) checked 814 small graphs and 979,200
rotation/loss observations. All 8,790 restored sectors matched.
For all 13 star widths, the rotation counts and worst probes
matched the inputs used by the [joint price](research/slot.md).
The interval bound checked 11,510 words and 1,294,114 buffer
choices. [Aligned packing](research/line-share.md) matched an
independent small search and actual byte layouts for all 21 fills.

Strict all-feature, all-target workspace Clippy and formatting passed.
In each of debug and release, six tests across the three new targets
and 37 prior target checks passed. All three new and ten prior reports
matched across profiles. The generated files, packet checks and rate
screens are separate evidence, not qualification of one installation.

## Growth under concurrent obligations — 2026-12-30

Findings: keyspace, clock-page, path-lease, stripes, score-bands

[Reproduction and pins](research/second-growth-replay.md).
[Striped votes](research/stripes.md) matched the mask oracle on
37,376 arrival masks and 109,074 surviving-pair cases. Per-stripe
majorities could leave no complete voter. A poisoned unavailable
site did not change recovery; inconsistent application contents
and masks could not authorize service.

[Request-key partitions](research/keyspace.md) matched all 52 outcomes
including eight non-writes, 52 changed intents and 76 misses under
each of 120 storage loss pairs with one serving home removed. A
read-only decision arrived during staging; stale absence, a competing
split, changed bytes with fresh hashes, revocation, missing files
and overflow failed closed. The packing oracle matched independent
enumeration on 180 histories. The separate scattered-week proof
was checked against 15,008 old/new splits, 1,554,448 cold subsets
and 20 moment identities. Even re-optimizing all 961 placements
after removing receipt read costs did not fund the 2 PB case.

[Adaptive temporal selection](research/clock-page.md) matched a
separate scan on 3,706 probes, with 1,268 more comparisons against
materialized clock vectors and complete and partial volume cuts.
Missing pages and fresh checksums over incomplete navigation did
not authorize absence. The 2 PB pricing screen failed with just
one more direct read and a monthly audit of one navigation copy.

[Path borrows](research/path-lease.md) retired 175 of 189 superseded
pages while four physical handles still held 14. Releasing the
handles left exactly 90 reachable pages. The first increase in height
was also checked with room for two staged files, not the required
three. The append refused before writing and succeeded after cleanup.
Losing an ACK and reopening redelivered one whole transaction with
the same three members from inside a storage unit.

[Grouped posting updates](research/score-bands.md) matched covered
search and independent reranking on 107 model calls and 492 score
components. Missing middle snapshots, including an override, refused
rather than selecting an older group. Denied tails did not produce
empty continuations. Full-class rewrites and cold verification remain
unbounded with growth.

Workspace formatting and strict all-target, all-feature Clippy passed.
Per debug and release profile: 18 tests across the six new targets,
20 earlier expansion tests, 14 Folio tests and 10 catalog unit tests.
All six new and nine earlier compact reports matched across profiles.
These are distinct fixtures and shared arithmetic, not a measured
integrated service. No production change or physical qualification.

## One event source across capacity changes — 2026-12-30

Findings: rollover, run-labels, page-colours, rank-bridge

[Reproduction and pins](research/expansion-replay.md).
The [radix directory](research/rollover.md) passed four height
increases. The first pin and serialized cursor survived relocation,
format replacement and retirement. The cursor resumed after the
first transaction and checked the remaining 770 in 257 pages.
Replaying a stale publication, overwriting an existing unit or
omitting a sibling from a newly hashed path failed.

The [run-label comparison](research/run-labels.md) exercised five
routes in two loss classes. Every pass checked all 52 receipts and
changed intents, 76 misses and 36 branch probes. An independent
arithmetic check confirmed the run assignment, exception and heavy
base bounds. The [two-axis test](research/page-colours.md) checked
388,800 offline grouping/cut combinations and 1,024 finite model
lookups. The [ranked join](research/rank-bridge.md) agreed with the
ordinary store and an uncovered scan, including 398 score components;
missing postings and tombstone overrides refused.

Workspace formatting and strict Clippy on the new targets passed.
Each debug and release profile passed 20 new target checks, 363
earlier selected checks and two opt-in retained-file checks. All
five new and 33 prior reports matched across profiles. Reuse of
Folio's log arithmetic and sector packing preserved its report pins.
These are generated tests and bounds, not a deployment or capacity
qualification. The models do not change the ordinary storage format.

## Parallel research memory — 2026-12-30

Infrastructure: index existing evidence and coordinate new work; no new database experiment.

The [shared lookup](research-memory.md) covers 148 historical records
and searches unstructured public reports separately. The test suite
uses a disposable catalog to exercise planned work, completion, changed
assumptions, stale predecessors, competing owners and missing records.
The lookup ranked Folio first for “retry misses”. Reviewing
`whole-run-receipt-compaction` returned the existing decision and
exit 3. The selected goals library, findings, archive, discovery,
research, retrieval and registry tests passed in debug and release
(282 checks per profile), as did workspace formatting and strict
Clippy for the goals tests and lookup.
This is a discovery and recording check, not a new performance result,
review of every claim, or substitute for private evidence verification.

<!-- Pre-programme verification history below; keep this boundary. -->

## Archived selection and the cost of a retry miss — 2026-12-30

[Findings](research/folio.md) · [Pricing](research/folio-service.md) ·
[Reproduction and pins](research/folio-replay.md).
Four local file passes each matched 6,858 latest points, 2,106
additional selectors, 74 outcome probes and 162 range predicates.
The ordinary requests alone never required three receipt reads.
Fresh absent IDs covering every receipt bucket exercised that path.
Recomputed file seals on an incomplete directory still allowed a
stale winner under the weakened installer; source comparison refused.

The sector model checked 1,416,960 addresses across paired losses.
At 2 PB with 3× range traffic, 105/961 placements passed the
full-occupancy rate screen for every pair, none at 90%. The weekly
model agreed across labelled and size partitions: five additional
run-days of reads and three rewrites minimized the pooled cost.
Its 111,970,743 B/s exceeded the optimistic margin even before
charging merge inputs. These are conditional model results, not
timings, physical independence or release evidence.

Formatting and strict Clippy on the new targets passed. Each profile
passed 14 new tests, 349 selected earlier checks and both opt-in
D071 archive tests. Four new and 29 prior compact reports matched
between debug and release. Prior controls and both retained archive
payloads also matched their published pins.

## Retained payload custody and joint replacement — 2026-12-30

[Findings](research/triad.md) · [Charges](research/triad-service.md) ·
[Replay and digests](research/triad-replay.md).
Four **local** file trials each removed B and one cold role.
Every pass at C after loss and A after repair matched 6,858 ordinary
points, 74 outcome probes and 162 range predicates. All 16 zone
rebuilds matched the original
file seals. A substituted directory without version 27 produced 18
when trusted; the selected binding rejected it.

The separate interruption matrix left 2,112/4,224 observations pending,
not negative. One of 896 retirement checks allowed deletion. The
storage bound was tight at 28 packets for 12 equal inputs. The local
variable-size prefix took 30,757 B for 12,117 B of values.
Independent arithmetic reproduced the four-zone cost floors and
the direct-access metadata ceiling of 338,669 B per useful MB in
the unlimited-zone 2 PB private stress case. No timing, durability,
fault independence or field qualification follows.

Workspace formatting and strict Clippy on the new targets passed.
Debug and release each passed 14 new checks, 335 earlier checks
and both opt-in retained D071 archive checks. Six new and 23 prior
compact reports matched between profiles. The prior reports and
both retained archive payloads also matched their published hashes.

## First-change routing and home repair — 2026-12-30

[Findings](research/freeze.md) · [Replay and pins](research/freeze-replay.md).
The three-target model checked 262,144 routing, history and copy-mask
combinations. Independent arithmetic confirmed the lower bound for
a late key and pin: some 10,200-change schedules need more than
12,800 whole boundary values at the replacement even with 20,736
common bits. This excludes a paid target-aware lookup.

Four generated placements were each checked split and at both
restored homes. Every pass matched 6,858 points, 74 outcomes, an
additional pre-final retry miss and 162 range predicates. A valid
proof from an incomplete suffix gave a false negative; comparison
against the common replica rejected it before admission. A partial
copy or the original file substituted for a replacement did not
authorize withdrawal. The files share one host; no live quorum,
physical fault independence or throughput evidence follows.

Workspace formatting and strict Clippy passed on the selected work.
Debug and release each passed 335 selected goals/reference checks
plus both opt-in retained-file checks. Five new and eighteen previous
reports matched byte for byte. Generalizing the shared bank's layout
calculation preserved both original crossbar report digests.

## Reserved bucket addresses after writer loss — 2026-12-30

[Protocols and results](research/anchor-rank.md) ·
[Reproduction and pins](research/anchor-rank-replay.md).
The rank model checked 5,832 three-group histories and 1,049,760
interruptions of a successor. The file comparison discarded the
writer and reopened each surviving pair against the same selected
cut. All 20,574 latest lookups, 222 receipt lookups and 486 range
predicates matched the generated ordinary history. Ranges paid for
complete applicable bucket scans. No distributed authority was built.

All six deliberately unsafe counter restarts exposed a phantom;
fresh terms exposed none. All nine attempts to reuse a promised but
unselected term refused. Torn metadata caused unavailability; a
silent rollback to authentic old bytes produced a false absence in
the weakened control. These are not production regressions.

Independent checks reproduced the selector limits and structural
prices. Workspace formatting and strict Clippy on selected targets
passed. Each profile passed 325 selected goals/reference checks and
both opt-in archive checks. Five new reports and thirteen earlier
reports matched exactly between debug and release.

## Selective delivery and the next admission — 2026-12-30

[Protocols and results](research/delivery.md) ·
[Reproduction and digests](research/selective-delivery-replay.md).
In the finite model the common grant, targeted marker and directory
agreed on 2,754,909 owner checks. The 1,520,202 incomplete cases
refused; 842,376 complete cases could answer despite a lagging
confirmation. This requires trusted non-rollback holders and complete
routing. A bad relevance set can still hide a real change.

The [reopened fixture](../crates/reference/tests/selective.rs) used
170 addressed updates in place of 884 all-owner deliveries. Withholding
each post in turn blocked its owner and the conservative range reader;
the 2,720 unaffected owner comparisons remained exact. Current and
pinned views were tested separately from permission renewal.

Independent arithmetic matched the finite coverage counts, both
size boundaries and the takeover comparison. Of 39,366 stopped-owner
cases, 38,342 were within eight missing positions after the fact.
Only 37,830 could reserve each position before proceeding. A single
uncovered position still prevented admission of a new group of eight.
Keep that failure as a control. No live fencing, power safety or
joint throughput is established.

Each profile (debug and release) passed 303 selected goals/reference
checks plus two opt-in retained-file checks. The six new compact
reports and seven prior crossbar/resident reports matched byte for
byte across profiles. Workspace formatting and strict Clippy on the
selected targets passed.

## Direct routing across a branched history — 2026-12-29

[Comparison](research/crossbar-protocol.md) · [Findings](research/crossbar.md) ·
[Reproduction and pins](research/crossbar-replay.md).
The exhaustive test enumerated 2,627,625 balanced placements of a
dense 4 × 4 payload matrix. Only 45 attained worst width two for
both lines. An ordinary rectangular partition attains that bound.
It does not apply to a point with a paid per-cut address.

Three layouts before and after file relocation agreed with a reopened
ordinary store on 45,192 queries across branches. All 410 injected
failures or invalid contexts refused. An incomplete column concealed
version 27 behind a valid proof of 18. Reusing a request miss by
business feed heads alone missed a read-only decision. The test
assumes a trusted current selection; it does not implement that fence.
The binary proof representation misses the conditional multi-PB
capacity bound. No measured throughput or serving change follows.

Workspace formatting and strict Clippy on the selected targets passed.
Each of debug and release passed 287 selected goals/reference checks
and both opt-in retained-file checks. The two new and five prior
resident reports matched byte for byte across profiles.

## Resident transactional history — 2026-12-29

[Protocol and controls](research/resident-protocol.md) ·
[Additional contact challenge](research/resident-contact-protocol.md) ·
[Findings](research/resident-history.md) · [Replay and pins](research/resident-replay.md).
In the three-window recovery model, 244,944 fenced survivor views
required at most eight unresolved positions **given direct access**.
The same rule lost access to selected history in 272,160 of 489,888
single-direction interruptions. Tests also exercised a second
interrupted adoption, missing backing records, stale evidence, and
premature or mismatched application claims.

The separate file check alternated backing copies across retained D071
windows. The one-contact variant returned 96 verified request bodies,
and rejected 576 incorrect contexts or replies. Twelve window-local
misses were present elsewhere. The 6,525 B maximum response left
323/1,316 ns unpriced at 16/32 GB/s under the model. Independent
arithmetic reproduced both adjacent failure boundaries and the D077
control. These are not measured service times. The retained files
were already selected, not a three-site election or a live installation.
No serving policy, release or mandatory qualification verdict changed.

Each of debug and release passed 282 selected goals and reference
tests plus both opt-in archive checks. The five compact reports
matched across profiles. Workspace formatting and strict Clippy on
the selected targets passed.

## Shared sale on the ordinary service — 2026-12-29

[Run it](session.md) · [Client](../crates/cli/src/session.rs) ·
[Business inputs](../examples/one-sale/02-checkout.ndjson).
Separate release CLI processes ran the six input files against one
disposable service with the store ID pinned. Receiving, checkout,
simulated confirmation and packing committed at positions 1–4. The
competing checkout returned a conflict (exit 3), leaving neither an
order nor a payment. An indexed read found the packed job. After
shutdown the verified backup restored the same four transactions,
ten events and ordered feed digest. The warehouse checkpoint was
still at 1, with the page through 3 outstanding.

The automated walkthrough reopened the restored service, verified the
identical pending page and token, reconciled the later packing event
and acknowledged through 4 with zero lag. In a separate live race
two sessions both read the available unit before either submitted.
Exactly one committed; the other received a retained conflict. The
[session tests](../crates/cli/tests/service/session.rs) also covered
exact prepared retries across reconnect, restart, an empty-range
phantom, branch conflicts, truncated submission, dropped clients,
input limits and a mismatched store ID.

This is a working local client and application fixture, not evidence
of independently authenticated applications, a real payment, a
customer migration, a service rate or a qualified release.

## Cross-application verdicts — 2026-12-29

[Frozen comparison](research/verdict-protocol.md) ·
[Pattern challenge](research/verdict-challenge.md) ·
[Decision, checks and pins](research/verdict-window.md).
The independent interpreter agreed for 33,866 small fixed-order
cases. The checker accepted exactly one proposal per case across
1,065,508 guesses with the last request read-only. The ordinary
store independently decided 312 generated requests on 31 histories.
Removing an empty-range dependency made the wrong proposal consistent
**only in the incomplete model**. No proposal was applied by the engine.

An independent reconstruction matched the 48 decision digests and
both report inventories. One favourable ideal-depth case was explained
by an alternating pattern. Six tree cases exceeded the signature budget
and used the ordered fallback. Debug and release reproduced both reports
byte for byte. Each passed 273 selected goals and reference tests,
including the earlier pre-order checks. Workspace formatting and strict
Clippy on the selected targets passed. No new operational limit, engine
policy, physical evidence or qualification is claimed.

## Post-ACK text reuse — 2026-12-29

[Decision protocol](research/handoff-reuse-protocol.md) ·
[Measurements and pins](research/handoff-reuse.md) ·
[Replay instructions](research/handoff-reuse-replay.md).
The optimized test ran nine dense boundary cases and two contended
pairs. All 4,800 scheduled writes committed. The two paired writer
checks passed; **no live handoff** occurred. The exact-fit extension
covered position 3 at a locked head of 65. A separate 32-turn test
reproduced the last-read race without exhausting the row or byte cap.
The trial changes no production policy, interface or approval.

`verify-handoff-reuse` returned **3** (`prefix_only`). Independent
calculation matched all three p99s, arrival and ACK counts, gaps,
coverage, counters and per-pair decisions. All 15 adverse inputs were
rejected, including a false closure with consistent final counts but
impossible ACK clocks. The prior failed cost review and four original
live reviews reproduced byte for byte. The failed timed refresh was
not rerun.

Workspace formatting and strict Clippy for the engine, CLI and goals
test targets passed. The selected suites passed **1,601 tests** each
in debug and release, excluding three opt-in harnesses. In addition to
the reuse comparison, a four-second service smoke exercised the shared
preparation path on the new build. Both 2,400-offer arms replayed; the
smoke did not exercise closure and is not a timing comparison.

## Dense text handoff — 2026-12-29

[Decision protocol](research/handoff-cost-protocol.md) ·
[Measurements and pins](research/handoff-cost.md) ·
[Replay instructions](research/handoff-cost-replay.md).
The correctness matrix covered three vocabularies and three decoded
byte boundaries in both arms. At exactly 8 MiB refresh closed all three
gaps. One byte over, both policies installed only the first transaction.
All 20 generated histories including the timed pair passed reopen, ordered
feed, frame audit, exact retries and ranked checks. Explicit refusals were
preserved. No production path changed.

`verify-handoff-cost` returned **3** (`refuted`, `added_p99`). A separate
calculation from the 2,400 raw slots matched the three latency clocks,
queueing, hold, ACK gaps and horizon counts. The 66.41 ms extra scheduled
p99 ended timing at the first pair. The reviewer rejected all 11 adverse
inputs: wrong pin, truncation, missing offer, repeated publication,
shifted due time, premature ACK, false coverage, omitted refresh, altered
payload framing, shortened hold and incomplete matrix. The four retained
live-handoff reviews reproduced byte for byte.

The selected engine, CLI and goals suites passed **1,580 tests** in
each of debug and release. Workspace formatting and strict Clippy for
all three packages' test targets passed. Both ignored harnesses ran
separately: the cost experiment above and a four-second `bench-handoff`
compatibility smoke test on the new binary. `verify-handoff` accepted
both smoke arms (2,400 offers each); the smoke did not exercise closure
and does not count as another comparison.

## Live text handoff — 2026-12-29

[Decision protocol](research/handoff-live-protocol.md) ·
[Measurements and pins](research/handoff-live.md) ·
[Replay instructions](research/handoff-live-replay.md).
The test-only server used the same fixed 16/1 policy and engine in
both arms. Only one arm could replace an overtaken preparation under
exclusive access. Two held-out schedules and both orders gave four
useful handoffs, **zero** uninterrupted read results. All 153,600
scheduled transactions eventually committed and every final audit
matched its independent feed. This is a generated single-host result,
not a release recommendation.

The strengthened replay matched all four original reviews byte for byte,
including the adverse outcomes. Repinned mutations of clock accounting,
work, coverage, a fresh pin or a scheduled ACK failed closed. The
original four populated-store reports replayed unchanged. The test
server was run explicitly by the harness; it is not a normal CLI mode.
The selected engine, CLI and goals suites passed 1,567 tests in each
of debug and release. The one ignored server entrypoint was exercised
by the two smoke arms and eight measured arms. Formatting and strict
Clippy passed for the changed targets.

## Populated-store backfill — 2026-12-29

**LABS-001.** [Protocol](research/backfill-protocol.md) ·
[Measurements and pins](research/backfill.md) · [Replay](research/backfill-replay.md).
Four generated comparisons, three arms each, ran in both orders at
600 and 1,200 scheduled transactions/s. Every arm verified its restored
prefix and final feed. Both fast arms at 600/s kept up with writes,
but coverage was first observed **after** the 24-second horizon.
At 1,200/s between 5,300 and 7,144 scheduled writes still awaited ACK
in the fast runs. Only the already covered control at 600/s met the
combined service checks. A short per-request timer is not a bound on
caller waiting time. No result is representative or deployment evidence.

The independent post-run check replayed all four reports. On copies,
wrong hashes, truncation, missing ACKs, shifted slots, a missing probe,
an edited tail and altered combined debt were rejected. The
[handoff test](research/backfill-handoff.md) separated snapshot races
from service time. An exclusive refresh was tested only in a
deterministic interleaving, not the measured service.

Both debug and release passed 432 engine library, 226 goals library,
774 goals command and 5 interval CLI tests. The engine and goals
checks included strict Clippy; workspace formatting passed.

## D078 interval replay — 2026-12-29

The [verification-only experiment](research/intervals-078.md) kept
the [predeclared protocol](research/intervals-078-protocol.md) and
the 56 direct outcome rows of D076, checked against regenerated prices.
The three complete generated traces produced `timing_fit_only`,
`timing_refuted` and `incomplete`. Wrong pins, missing records,
impossible command order, wrong byte classes, changed setup or caller,
and crediting a missing voter were rejected. Endpoints include the
8,669/8,670 ns model boundary and the 800 ms device busy limit.
No hardware trial, power test or candidate was admitted. All 49
mandatory product checks remain unverified by this experiment.

Debug and release produced identical pins for all three traces and
reports. Each profile passed 226 goals library tests, 5 interval CLI
tests and 7 protection integration tests. The 6 release-mode portfolio
protection checks included regenerating the pinned control. Workspace
formatting and strict all-target Clippy for the goals and CLI packages
passed.

## Mixed service compatibility

**2026-12-29 · OPS-002 / OPS-003.** Against production
`af36ed216aa199887fd9514fcaf758623ccfb575`, Labs reconstructed the
previous and new inventories of 18 shared files from the committed
revisions. Only the three mixed command usage lines in `src/main.rs`
changed in that inventory. We also examined the unmonitored runner and
checked both notice hashes with the issuer and domain included. The
source, verifier, plans and product interface did not move.

The [contract tests](handoff.md#ops-002-and-ops-003-mixed-workload-and-index-catch-up)
exercise three selective scans at cut 16, current and historical indexed
answers after further publications, and the alternative empty-store
index. All 63 service and 5 release-audit integration tests passed in
each of debug and release. The separate feed fixture covers signed and
absent times, predecessor and prior-live links and exact framing.

Production's `qualification/mixed.md` reports an 11-minute writer pause.
At the measured boundary 159,376 transactions remained. The
[scheduler](../crates/engine/src/service/maintenance.rs) delays the next
batch until 25 ms after the previous installation, at most 8 transactions
per batch by default. Even with a free first batch, 19,922 batches imply
at least 498.025 s of inter-batch delay. The ideal ceiling of 320
transactions/s is below the reported initial 1,174/s. This explains why
backfill cannot keep up under those defaults; it is not a measurement of
the device's maximum speed or a reason to change the durability contract.

**Search while behind.** A production rehearsal stopped with a generic
service error on a ranked read at cut 139,593. The later health sample
showed text coverage through 39,352. That cut contained 279,186 versions:
an uncovered `all` scan could not finish under the default 100,000
examined limit even ignoring its 64 MiB decoded ceiling. A separate
production probe at that cut reported `limit: limit exceeded: search
exceeds decoded byte budget`. That probe demonstrates the failure mode;
the original call did not retain a specific wire code.

Labs isolated the failure mode without a large timing trial. With
backfill paused at 8 of 16 transactions, a search finding its two hits
in transaction 1 still needed the full 32-version corpus. At 31 examined
versions the service returned `limit`, **not a partial ranking**.
At the same cut the full scan and the indexed result after catch-up
agreed. The identical 31-version request then succeeded on the index.
See `ops_003_uncovered_cut_refuses_partial_ranking_until_backfill`
in the [service tests](../crates/cli/tests/service/ops_mixed.rs).

**OPS-004.** Labs checked the paired production tool at
`0927993221811ca6c2dacfad6d964e9a273665b7` and its 18-file inventory.
Only the CLI usage for `mixed-prepare` and `--index-policy`
changed on the watched surface. The prebuilt regression checks null
status before preparation, complete empty coverage afterwards, no
background batches and exact indexed results. All three mixed service
cases passed in both profiles after adding the preparation checks.

The separately pinned 10 GB control and prepared store had the same
P001 binary, runner, configuration, 200,000 transactions,
408 exact retries and query counts. Each restored all outcomes and 131,584
current entities and matched its own ordered feed. The successful pair
compared three early and two final ranked searches, **not** a repeat of
the failed uncovered search. The production record is in
`../qoredb/qualification/mixed.md`. The test host was not isolated.

| Policy | Write phase | Debt at boundary | Catch-up | Total including index setup | Commit p50 / p99 |
|---|---:|---:|---:|---:|---:|
| On demand | 167.48 s | 160,064 | 637.41 s | 804.89 s | 5.423 / 15.855 ms |
| Prebuilt | 176.63 s | 0 | <1 ms | 176.66 s | 6.544 / 13.445 ms |

The control admitted about 1,194 transactions/s during the write phase.
Even doubling the batch to 16 while keeping the 25 ms delay can cover
at most 640/s before doing any work. With full 16-row batches, one
**whole cycle** must average under 13.40 ms just to shrink debt at that
arrival rate. This bound includes preparation, writer contention,
installation and delay. It is not a prediction that a shorter delay is
safe. Shared service and partially filled batches can make it stricter.

## Private service compatibility — 2026-12-29

**OPS-001.** The production-side [handoff](handoff.md#ops-001-private-service-compatibility)
is bound to owner commit `1ed8b08e30009a0595ab75ad5add08d45817dced`.
Labs recomputed both versions of the 18-file inventory. Three monitored
files changed: existing `rustix` features, the CLI command routing and
private release directory permissions/review lookup. No product, plan,
verifier or source pin changed. Acknowledgement records compatibility
review, not permission to activate a writer.

* The [service tests](../crates/cli/tests/service/lifecycle.rs) now exercise
  the exact readiness and probe sequence with automatic maintenance.
  **60 service** and **5 release-audit** tests passed in both debug and
  release; **18 backup** tests passed in debug. An obsolete test executable
  had retained the pre-rename absolute path. Rebuilding it against the
  correct checkout fixed the launch failure.
* Production reports **100 tests** passing in each profile. Its disposable
  trials compared a repetitive body with varying ASCII payloads: each
  retained 10,000,000,000 logical bytes in 10,000 transactions. Backups
  measured 140,513,280 and 11,275,341,824 bytes respectively. Both
  restored feed digests matched their own sources; three sampled cuts on
  the varied history agreed with generated values and the restored copy.
  See `../qoredb/qualification/operations.md` for pins and exclusions.
* Both reviews remained incomplete, 2,990,000,000,000 bytes short per
  domain. Neither proves an application workload, independent backup
  placement, real hardware failure survival or a field service level.

## Independent production project — 2026-12-21

The two local repositories now use [reciprocal checks](handoff.md).
Labs compared all 18 monitored owner files to production commit
`5928956a01b241f8919d70aa9cc1968ea09ff362`. Production independently
pinned P001 for the database and `32ea0c7139120e63ebe1297d11172194ea4406bb`
for the verifier. The initial unset baselines blocked the check. A
disposable exchange confirmed that an altered source selection, missing
peer, truncated anchored history and unresolved critical notice failed
closed. No rehearsal deployment or approval was recorded.

The production build recipe `d560608c914cf4c42ec831a9de468d9026e5b0be`
removed inherited linker paths and used short private socket directories.
Two builds reproduced the same bytes under different ambient linker
settings. This executable **differs** from the earlier Labs binary, so
the prior drill was rejected and the owner repeated the drill on a
disposable copy of the generated history. All 231 store checks and 18
benchmark pairs passed. The restored 1,027,276,800 B history matched
the source. This is still an incomplete review, not 3 TB qualification.
The owner records the build details in `qualification/rehearsal.md`.

The all-feature `qoredb-goals` suite passed 1,481 tests; the release-mode
registry library suite passed 17. The production project passed 36 tests
in each of debug and release. Formatting and strict Clippy passed.

## QoreDB Labs source handoff — 2026-12-21

**P001 is a source proposal, not an approved release.** The first
[registry entry](../registry/00000001.json) identifies commit
`05d236057dd7b16a537d02e0b50945ea3f3e03ca`. From a separate directory,
registering the same revision in a fresh journal reproduced the complete
entry digest. Verification compared 2,811 tracked files by path, mode and
object ID, and checked the committed manifests and verification record.
Substituting the tree or evidence digest, even with a new entry pin, failed.
A nonexistent revision also failed.

* Materialized that revision in an empty local workspace and built the
  ordinary executable with an isolated target directory and locked
  dependencies. Its SHA-256 matched the [earlier rehearsal](#single-node-release-rehearsal--2026-12-21).
  This used the local VCS and toolchain, not an independent build service.
* The v2 packet had **43 files, no executable**. The existing 44-file v1
  packet still replayed read-only. Both replayed the same 231 store checks,
  18 benchmark pairs and generated recovery drill. Using the fresh external
  build produced the identical v2 review. Both reviews returned **incomplete**
  (exit 3), with no approval and a 2,998,972,723,200 B shortfall.
* A disposable owner history accepted the matching manifest and incomplete
  review, refused to record it as eligible, and rejected approval. An
  incremental read returned only the new simulated regression and no new
  source entries. The Labs registry was unchanged. No production history
  or private evidence was added to the repository.
* **3,142 tests** passed in each all-feature workspace run (debug and
  release), none ignored. Formatting and strict Clippy passed. Fixtures
  cover conflicting writers, unsafe entries, stale heads, chain truncation,
  review and approval invalidation, deployment and rollback. They are
  not installation or field evidence.

## Single-node release rehearsal — 2026-12-21

**P001 · staged for testing, not approved for production.** The
[3 TB starter plan](../examples/release-single-node.json) is a
configurable planning target. There is no owner-approved workload,
installation or limit set. This is a new release decision, not a
lower threshold for D077 or `qoredb.multi-pb.v1`.

* The ordinary executable with `release-audit` passed **231/231**
  checks on both the built-in and alternate plans against the retained
  D077 control, with no lost coverage. The built-in fixture accounts
  for only **399 B**. It cannot establish release capacity.
* The pinned [paired plan](../examples/release-performance.json)
  compared different package digests at the same group size (8).
  Both concurrent gates and both serial diagnostics were unchanged.
  Concurrent commit p99 medians were 7,363 → 7,369 µs and
  7,791 → 7,713 µs. The release verifier replayed all 36 original
  benchmark reports. These are regression comparisons, not user SLOs.
* A fresh generated 32× cell imported 96 chunks, stopped at 220
  transactions and resumed without replay. All 96 ordered feed checks
  matched the generated inputs. The [full-history audit](operator.md#offline-release-audit)
  independently reconciled **18,432 transactions, 19,776 events and
  1,027,276,800 logical bytes** at the source and after offline backup,
  verify and restore. Each release audit used 288 audit and 288 feed
  pages. The 1,077,940,224 B backup stream matched the independent
  file checksum. The three-copy charge at this size is 3,233,820,672 B
  before headroom. This is a functional drill on generated data, not
  an extrapolation or a terabyte test.
* The matching packet verified after relocation. Review correctly
  returned **incomplete** (exit 3), 2,998,972,723,200 B short, with
  unfrozen operating limits and no field evidence. All 26 negative
  CLI cases failed, including a changed manifest claiming approval
  with a new digest, mixed binaries, omitted bindings and changed
  audit or recovery reports. Positive tests at the modeled 3 TB
  boundary use synthetic **unit fixtures only**. They establish
  verifier behavior, not a real workload result.

The [release process](production-releases.md) requires a separate
decision and rollback plan for the exact bytes tested. The prior
multi-PB decision archive and D077 receipt still replay unchanged.
Both debug and release passed **3,096 tests** with all features and
zero ignored. Formatting and strict Clippy passed. An isolated rebuild
after the workspace suites reproduced the ordinary executable digest
`48aa57554bfb9138cda4e7b615636952d342c39bbbac8d519192a7c7c72097a0`.
The retained rehearsal used that executable for both audits, backup,
verification and restore. Changing the target to 5 TB in a separate
plan produced a distinct manifest and a different shortfall, not an
override of the original review.

## Coupled protection and custody — 2026-12-21

**D077: no matched physical service.** The [inverse comparison](research/protection-077.md)
requires the same installation to handle the verified predecessor,
indexed vote and terminal proof, plus drain if queued. No uniform
16 µs startup fit. The joined append allows at most 8,669 ns with
free transfer and 7,919 ns at 32 B/ns. These are conditional
requirements, not achieved latencies.

* The [independent timing oracle](../crates/goals/tests/portfolio/protection.rs)
  checked 96 price profiles: 38 had some startup allowance, 58
  failed even at zero. Of the 38, ten rely on free byte transfer.
  The busiest device set two limits, the interval clock 36.
  An audit caught a 49,871 ns/s undercharge at 5 B/ns from pooling
  device transfer bytes. **3,216 ns failed; 3,215 ns passed** after
  rounding each local slot. The pilot is retained as a negative case.
* At the fixed cold allocation, the append first fit at 297%.
  The local and detached queues each failed entirely shared capacity
  at 300%. Moving 95% and 99% of their respective additional rates
  to separately paid services first passed the seven calendars.
  At the preceding percentage branch drift failed in both. A faster
  detached ingress also requires fully separate traffic. No evidence
  establishes that such equipment exists at an acceptable cost.
* The [interruption and backlog tests](../crates/goals/tests/protection.rs)
  checked covers, queue exhaustion and 201,960 survivor observations,
  including 175,176 post-ACK cuts and 2,802,816 retry comparisons.
  Losing the entire detached tier denied recovery of at least one
  required vote at 116,640 post-ACK cuts. These are finite state
  counts, not failure rates or a proof of arbitrary crash histories.
* A [fresh physical control](../crates/reference/tests/tournament/choice/custody.rs)
  compared nine destination states with source present or absent.
  The recorded run used 768 reflink copies and no fallback. Each cut
  was checked against its own run's 16-file closed inventory, not a
  constant directory size. Six of eight complete-copy cuts lacked a
  valid publication. Exactly one last-source retirement was allowed;
  eight losses of both usable copies were refused. Eleven reopen
  checks verified the receipt, feed and held/current point responses.
  This is not an engine implementation of the simulated queue.
* [Replay](research/protection-replay.md) rejected **55/55** challenges:
  43 independently rehashed changes, the superseded pilot with its own
  hash, and eleven bad inputs or pins. The local XFS archive kept all
  49 entries and appended [D077](research/protection-077.json) as
  `observation-dfa88eb6151aa5aa694d3b3f8c2f7e3fad303d4846af59cab2d8957fa8e52cfe`.

Formatting and strict Clippy passed. The all-feature workspace passed
**3,037 tests** per profile, zero ignored. After giving D077 its own
protocol pathname, the original D011 pin was checked and both debug
and release receipt tests passed again. Both release checkers reproduced
the D074–D077 receipts. Both ordinary plans passed **231/231** without
regression or lost coverage. Concurrent nine-pair gates were unchanged:
commit p99 medians 7,454 → 7,367 µs and 8,094 → 8,713 µs. Both serial
diagnostics were unchanged in this run; D076's adverse result stands.
The compared ordinary binaries were byte-identical.

The [source review](research/protection-sources.md) does not establish
the required joint timing, power survival, topology or cost. All 49
mandatory checks remain unverified by the experiment.

## Post-choice durable evidence — 2026-12-21

**D076: a smaller vote did not fund the decision.** The
[conditional bounds](research/choice-076.md) recover D075's 18,894 ns
joined outcome ceiling. After two half-size fragments complete, the
final vote needs only half the independent payload. The two serial
protections together get 15,676 ns and exceed the hot reservation by
4,992 B per voter. Only the two direct controls fit at the hypothetical
16 µs step. The observed 646,641 ns persistence step fails even with
everything else free.

* The [independent channel tests](../crates/goals/tests/choice.rs)
  checked 3,375 placements × eight completion masks × three loss models
  × three voters. All 243,000 generated alphabets matched the minimum.
  There were 3,523,500 decoder checks including 737,910 required
  refusals. Joint-order tests exercised all 64 four-state collision
  patterns. Packed reconstruction checked 216 cases at three sizes.
* Of 115,200 survivor observations, 84,480 saw an acceptance.
  The 23,040 ACK cases covered exact retry, including 11,520 ordered
  negative receipts. All 69,120 changed retry attempts were refused.
  This tests one continuation after a verified predecessor, not
  elections or arbitrary application histories.
* [Real-engine control](../crates/reference/tests/tournament/choice.rs):
  15 histories, 240 reflinked files and no copy fallback in the
  retained run. All began from one byte-identical prefix and equal
  full replies. Every isolation mask was exercised and changed after
  reopen. A policy rejection can have a position but no event. No
  generated fragment placement issued a real vote.
* [Independent arithmetic](../crates/goals/tests/portfolio/choice_clock.rs)
  matched all 896 prices, CPU and time boundaries, cold inputs and hot
  deficits. The [replay](research/choice-replay.md) rejected **45/45**
  adverse inputs, including 34 reports with recomputed external digests.
  The XFS-cloned archive preserved 48 previous decisions and appended
  [D076](research/choice-076.json) as
  `observation-c94557b5b9dab062d9c0a3e8c018464bdfbf201a8def792a152afecd315b6950`.

Both release checkers reproduced the D074, D075 and D076 receipts.
Formatting and strict Clippy passed. Debug and release each passed
**3,016 tests**, zero ignored. Both ordinary plans passed **231/231**
without regression or lost coverage. The two nine-pair concurrent gates
were unchanged, commit p99 medians 7,354 → 7,681 µs and 7,649 → 7,795 µs.

**Retain the adverse diagnostic:** on `mixed-4x64-1024` serial point p95
rose 2,216 → 3,566 µs, outside 10% tolerance. Six of nine pairs
regressed, three in each execution order. The frozen plan gates
concurrent mode only. Both ordinary binaries had identical bytes;
the result shows variability in this control, not the cost of an
installed choice algorithm. Do not rerun to erase it. No new device
measurement or product qualification follows.

## Obligation graphs and protected service — 2026-12-21

**D075: a ranking reversal, not a database speedup.** The new
[comparison](research/obligations-075.md) recovered the exact D074
joined prices and both limiting clocks. Before generating proposals,
two specified controls traded places when the protected vote could
overlap validation. The transcript first won at 2,678 ns hidden.
It won one of eight complete resource profiles. The most generous
protected-service limit was 18,894 ns; one ns more failed.

* **442 recipes × eight profiles.** Six new transaction graphs covered
  36,088,416 bounded trials and 127,296 mandatory refusals. The D074
  `mixed` collision remained a separate negative control. Each profile
  had 150 distinct operation graphs before key-placement demands.
  100 recipes had a price somewhere. The independent-backup subset
  contained 48. Across all recipes 3,359,232 paused-primary cases
  recovered and 1,796,256 waited. All 5,155,488 shared-loss cases waited.
* **Recovery and sharing.** The simulator checked 477,360 four-slot
  crash observations and 504,576 private-validation races.
  [Independent witnesses](../crates/goals/src/tournament/obligations/proof.rs)
  compared two projections of a shared predecessor and the effects
  images with ordered history in 559,872 cases each. The eight-key
  comparison exercised 559,872 paired compositions, all 70 interleavings
  on selected orders and all 40,320 permutations on one pair.
  Of 261,632 union transitions, 19,171 attempted to open a ninth
  position. All were rejected without partially admitting the change.
* **Real-engine oracle.** [Fourteen additional histories](../crates/reference/tests/tournament/obligations.rs)
  checked 6,188 recipe/history pairs, four successful decision modes
  and two refusal modes per pair. Isolation rotated across all three voters. In two
  histories the actual pinned reply selected a different task and
  order. Only the incumbent accepted, applied and supplied retry,
  feed and reopen evidence. This does not test new storage hardware.
* **Price audit.** Independent arithmetic matched all 3,536 quotes
  including total CPU, limiting row, margin and joint fit count. It
  confirmed both neighbors of all 450 feasible recipe/profile vote
  ceilings. The arithmetic consumes the pinned inventory and calendar
  verdicts. Separate tests reconstruct requests and template passes.
* **Replay.** Both [release builds](research/obligations-replay.md)
  reproduced D074 and D075. **40/40** altered CLI inputs failed
  for the expected reason, including 29 changed reports with recomputed
  pins. The XFS-cloned archive retained all 47 entries and appended
  [this decision](research/obligations-075.json) as
  `observation-d4c3c2b12cac4c2198d9aace1521855cc7fa054937ff43c242d5ffebe0d2b882`.

Formatting and strict workspace Clippy passed. Debug and release each
passed **2,999 tests**, zero ignored. Both ordinary store plans passed
**231/231** without regression or lost coverage. Both nine-pair
concurrent gates were unchanged. Commit p99 medians were 7,208 → 7,244 µs
and 7,600 → 7,556 µs on identical executable bytes. These are noise
controls. No mandatory product check was qualified by this study.

## Protocol discovery tournament — 2026-12-20

**D074: tested a generator, not a new production voter.** The
[tournament](research/tournament-074.md) compared enumeration, a
constructive heuristic, evolution and an offline neural proposer.
It froze 192 proposal slots before the challenge. Among 182 distinct
programs, 104 passed both bounded suites and 26 also fit one or more
joint hypothetical service prices. The four controls were separate.

* Each full suite exercised 40,824 validation attempts and 144
  mandatory refusals. The crash checker examined 216,720 survivor
  observations across eligible task prefixes. It checked adoption,
  protected order and parent, application, exact retry and no ACK
  before both applications. This four-position model presupposes
  D072's completed handoff. It is not a proof for arbitrary histories.
* The [independent checker](../crates/goals/tests/tournament_semantics.rs)
  also used off-menu tasks and partial changes, including late-to-visible
  corrections. The [reference suite](../crates/reference/tests/tournament.rs)
  ran 27 local histories per profile. The four controls and **all 26**
  [shortlisted programs](../crates/goals/tests/fixtures/tournament-074.json)
  were compared with real decisions using pinned reads in 24 histories,
  three with voter isolation. Two more changed an external choice
  after a read; one changed policy. The incumbent alone voted and
  supplied receipts, feed, reopen and retries.
* Independent arithmetic reproduced all 294 observed prices and
  showed the incumbent's advantage by construction across all 534
  attainable charge vectors. This checks accounting, not service.
  [The separate intervention](research/tournament-intervention.md)
  removed both primary state paths. 11/26 could reconstruct the
  parent, none with correlated backup loss. Keep the simple paid
  shadow as a control. No hardware inference from the crossover.
* Both the pinned and final builds [reproduced](research/tournament-replay.md)
  the report. **35/35** adverse CLI cases failed, including 31
  altered reports with recomputed digests. The earlier address-v3
  physical control matched, and the local archive preserved 46
  entries and recorded the [pivot](research/tournament-074.json) as
  `observation-744bd1edc040bcf7428ac55681ca645567cc9444cbb29a0fe89a6b541fe839ea`.

Formatting and strict workspace Clippy passed. Debug and release
each passed **2,983 tests**, zero ignored. Both isolated ordinary
store plans passed **231/231** without regression or lost coverage.
Both nine-pair concurrent gates were unchanged with byte-identical
ordinary packages. Commit p99 medians were 7,372 → 7,245 µs and
8,402 → 7,595 µs. An ungated serial file-size diagnostic improved
on the first workload. These are noise controls, not evidence of a
new database speedup. All 49 product checks remain unverified here.

## Discovery reset — validation before order selection

The [finite search](research/preorder.md) compared generated
transition programs against an independent event interpreter over
17,496 cases: three shapes, three balanced splits, 81 private state
pairs and 24 orders. All matched. In 48/72 cross-owner order/split
combinations the two independently executed local verdict sequences
were insufficient for **any** merger. The two unreplicated generated
messages were not sufficient under arbitrary loss of one message.

The [differential checks](../crates/reference/tests/preorder.rs)
read pinned state from 158 generated local histories per profile,
checked all three logical splits, and compared with actual ordered
certification, feed and exact retries after reopen. Five histories
included temporary voter isolation. The control made every durable
decision. No generated voter, throughput result, neural training
or product qualification is claimed.

Formatting and strict workspace Clippy passed. The goals and
reference library suites plus the two `preorder` test targets
passed 204 tests per profile, debug and release, none ignored.
The [archive decision](research/preorder.json) is a research pivot,
not a passing D074 architecture.

## Addressed reads and physical inventory — 2026-12-20

**D073: the field reader fetched less, not a whole-window win.**
The [comparison](research/address-073.md) kept all four rotated
arms, 48 histories, 144 windows, 1,104 fan-outs and 3,024 attempted
jobs. Local requests and responses matched across arms for all 864
reads. The checker reconstructed 2,112 selected edit extents, 1,200
prefixes, 2,304 reopened vote values and 288 reopened rank probes.
All windows fit the bounded byte tier. None fit the complete clock.

* [Independent pricing](../crates/goals/tests/address_prices.rs)
  checked 20,736 early/late thresholds and tested each surviving
  byte margin by substitution. Materialized View and owned Fields
  fit only at 100 Gbit/s, 16 µs protected vote and 1 µs additional
  local stages. Fields can pay for 64 more pass-bytes, not 65.
  Neither a local copy nor an extra input pass fits.
* The first transport pinned the source but copied all three bodies.
  Its v1 run is diagnostic only. The v2 producer shares the original
  segments with member 0. Identity tests check each segment. Rewriting
  the old header is rejected on the copied mask. Both remotes are
  charged, even the nonresponding member.
* The [recovery tests](../crates/engine/src/quorum/tests/causal/intersection.rs)
  exercised all six changes of responders with a competing acceptance.
  The joining member alone, the common member alone or both accepted
  the successor before loss of the common member. Only a visible newer
  acceptance superseded the older surviving proposal. Exact retries,
  actual stored Q69 values, feed, pinned reads, overwrite, authorization,
  erasure, repeated and escaped edits and missing coverage were checked.
* The v2 checker **accepted one changed unused byte** at offset
  140,000. It reported a different inventory but had no expected
  digest. [v3](research/address-replay.md) requires the independently
  retained pin. A separate enumeration of all 768 whole files matched
  it. The original and XFS clone reproduced the same v3 receipt,
  including 16 seed stores, 4,848 history frames and 29,165,108 stored
  frame bytes. **119/119 adverse cases rejected** across the address
  verifier and price CLI, including two unused-byte changes, wrong
  copy masks and opcodes, physical Q69 changes, fields and read clocks.
  Only v3 is authoritative. Neither supplied pin attests to origin.
* Nineteen historical receipts and D062–D072 verification matched.
  The cloned archive retained all 44 earlier entries and added the
  [D073 pivot](research/address-073.json) as
  `observation-3c9298dc184ec9550725c0b3e4da607111d3bfea769ac96efbd8152628c1ba78`.

Formatting and strict all-feature Clippy passed; debug and release
each passed **2,939 tests** with none ignored. A first comparison
used the all-feature workspace artifact `1c59137c…` instead of the
ordinary package. Both store plans passed but the 8×32 concurrent
throughput gate failed (1,351.28 → 1,219.12 transactions/s, also
the corresponding useful-byte rate). Retain this different-build
result. No tolerance or plan changed.

Building and pinning `qoredb-cli` separately after workspace testing
reproduced D072's `3c7bd05a…` package exactly. Both ordinary store
plans passed **231/231** without lost coverage. Both nine-pair
concurrent gates were unchanged at width eight: commit p99 medians
7,376 → 7,248 µs and 8,398 → 8,250 µs. This is an identical-binary
noise control, not a measured product improvement. No change to
the 49 joint checks or representative two-PB floor.

## Causal construction and changing responders — 2026-12-20

**D072: 432 matching voter frames; no complete deadline met.**
The [eight-arm comparison](research/causal-072.md) ran 192 generated
histories, 576 windows, 4,416 timed fan-outs and 12,096 member jobs.
All 4,800 prefixes, 9,216 reopened vote values and 1,152 passive
voter marks checked. Separate post-window searches verified 384
current probes (288 natively routed) and 1,152 reopened probes.

* The independent evaluator reproduced 96 changing-pair cases at
  nine cuts and three surviving pairs for each of four schedules.
  Only transfer before voting avoided post-vote failures. Even then
  48 entry observations were unavailable. Parent, term and value
  together distinguished every required result in 1,440 majority
  cases. Actual Complete stores recovered the newer full run after
  losing the common voter in [all six changes](../crates/engine/src/quorum/tests/causal/intersection.rs).
* The [pricing suite](../crates/goals/tests/causal_checks/replay.rs)
  checked 2,304 paired prices, 13,824 thresholds, 31 model mutations
  and ten CLI rejections. The sole joint stream price at 100 Gbit/s
  requires a 16 µs vote and 1 µs local stages. The 50 Gbit/s route
  failed the growth calendar. No measured hardware inference.
* The [checker](research/causal-replay.md) read 16 seed stores and
  3,072 history stores containing 19,392 frames. It reconstructed
  all 864 live native envelopes, independently matched terms,
  bytes and score fractions and checked fresh current read barriers.
  Early won 144/144 binding comparisons, 135/144 construction
  comparisons and 69/144 complete intervals. Neither process
  timing nor these exports establish fused durable publication.
* The engine tests include stale and reordered preparation, split
  voting pairs, lag, lost learning, skew, repeated terms, changed
  verdicts, current and historical scope, erasure and exact retries.
  **87/87** adverse CLI cases were rejected, including rechained
  frames, stale rank exchanges and coordinated physical undercounts.
  A full XFS reflink copy reproduced the receipt byte for byte.
* Nineteen historical receipts matched. D062 deployment restore,
  D063 physical recapture, D064 routes and D065–D071 verification
  passed. The archive preserved 43 entries and added the
  [D072 pivot](research/causal-072.json) as
  `observation-db482a7e36ad1969d415303d3f4dc9ab760e087e2b35f373a996fb79ec1756d0`.

Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,915 tests**, none ignored. Both ordinary store plans
passed **231/231**, with no regression or lost coverage. Both nine-pair
concurrent gates passed unchanged. Commit p99 medians were 7,291 →
7,325 µs and 7,984 → 8,253 µs. The second ungated serial throughput
diagnostic improved from 668.77 to 741.18 transactions/s. Both
ordinary binaries were identical; this is not a causal product gain.
No change to the 49 joint checks or representative two-PB floor.

## Native transitions and exact search — 2026-12-20

**D071: the new record answered the bounded history. A live
single-write path has not qualified.** The [experiment](research/native-071.md)
reused the physically verified D070 v2 controls. Twenty independently
reconstructed files contained 60 transitions and 20 terminal seals.
The [checker](research/native-replay.md) matched **147,000** point
queries, 500 prefixes, 480 exact retries, 100 recovery cuts and
**55,040** ranked probes, including candidate identities and bytes.

* At the final cut, counting one copy per shape, scan examined
  117,312 groups. Adaptive examined 7,164, against 7,162 for the
  same-cap oracle and 5,281 for the larger 16-bit control. The
  packed adaptive payload never exceeded 1,536 B per voter/window.
  No reconstruction timing is a live ingest or device measurement.
* Five of 21 programs passed 378 bounded crash cuts each. Independent
  checks reproduced the 32,000 release worlds, 128-row table,
  51,840 price thresholds and all 60 price groups. The price and
  synthesis suite rejected 33 mutated reports and nine CLI inputs.
  Fixed-pair enumeration does not establish a safe quorum change.
* Engine tests covered packed boundaries, exact allocation, collisions,
  interrupted appends, an old reader across a private extension,
  altered metadata with repaired digests, selection, authorization,
  pagination, policy changes, overwrites, loss of learning, lagging
  voter repair, exact retries and reopen. Native search requires the
  existing voter path; an archived result cannot grant permission.
* All **61** adverse CLI cases failed closed, including 56 repinned
  reports, repaired envelope chains and compensating false charges.
  An XFS reflink copy of all 21 report and record files reproduced
  the receipt exactly. Nineteen older receipts matched byte for byte;
  D062 restore, D063–D064 checks and D065–D070 replays verified.
  The archive preserved 42 prior entries and appended the
  [decision](research/native-071.json) as
  `observation-38b7031f8052de1e4ad5b2f150a151295b3348e85ee24b713e1a706c30075e89`.

Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,886 tests**, none ignored. Both ordinary store plans
passed **231/231** without lost checks or regressions. Both nine-pair
concurrent gates passed unchanged. Commit p99 medians were 7,281 →
7,219 µs and 8,933 → 7,795 µs. The first ungated serial throughput
diagnostic regressed from 642.29 to 571.55 transactions/s, median
paired change −33.45. The second was unchanged. The ordinary binaries
were identical; the diagnostic does not establish causality. The 49
joint checks and the representative two-PB floor remain unchanged.

## Projection and proof lifecycle — 2026-12-20

**D070: smaller projections, higher retrieval work, no live fit.**
The [comparison](research/lifecycle-070.md) ran 48 generated histories,
144 windows, 1,104 fan-outs and 3,024 attempted member jobs with two
live Complete voters. All 1,200 prefixes, 288 voter records, 1,152
retry positions and **2,304** reopened vote values matched. The
[independent checker](research/lifecycle-replay.md) reconstructed
tile and posting work and checked all **288** ranked probes at three
reopened cuts. Missing postings required exact document retrieval.

* The [price oracle](../crates/goals/tests/lifecycle_prices/replay.rs)
  checked 112 Base View rows, 2,304 cells, 6,912 protection thresholds
  and the adjacent failing prices. It rejected 20 altered model
  reports and five changed CLI inputs. The cold calendars use the
  existing independent conservation and failure checks. Only one
  100 Gbit/s Frontier price survived both losses for the scalar
  caller, at a 16 µs vote and three 1 µs local stages.
* Projection growth fell from 11,480,624 to 5,485,248 stored B
  with ledger growth unchanged at 2,615,544 B. All 72 Full windows
  fit their frame caps; only 56/72 Frontier did. The last Reply
  projection grew **88,516 B** against **81,920 B**. Search group
  fetches rose from 120 to 2,160 for the same answers. These are
  generated stored frames and logical group fetches, not device I/O.
* The 144 passive voter marks and 144 synchronous voter marks
  agreed with the full post-read inspections. Maximum evidence
  charge was 1,744 B per window. Across 48 later pairs, median
  post-ACK gap fell from 186,278 to 290 ns, but only 22 complete
  intervals improved. All 144 windows missed their time budget.
* Engine tests checked overwrites, mixed tiles, historical views,
  branch ownership, denial, erasure, missing documents, paused
  installation, lost learning, adoption and exact retry. An
  eight-position lag recovered; sixteen were refused. Receipt tests
  covered missing, overwritten, stale and duplicate observations.
* **Two false accepts corrected.** The [logical-only checker](research/lifecycle-logical-070.json)
  rejected 88/90 adverse cases but accepted a substituted genesis
  digest and a coordinated one-byte vote undercount across 16
  Guarded histories and their traces. The [v2 checker](research/lifecycle-replay.md#why-the-physical-replay-is-mandatory)
  independently read 16 seed stores and 768 closed history stores.
  It checked 4,848 history frames, including 288 acceptances and
  288 proof seals. It rejected **90/90** original mutations and
  **8/8** additional storage faults. A full XFS reflink copy
  reproduced the corrected receipt exactly. The raw run, checked
  measurement rows and decision did not change.
* Nineteen historical receipts matched exactly. D065–D069 replays,
  D064 routing, D063 physical recapture and a new D062 deployment
  restore passed. The archive preserved all 40 prior entries, the
  initial observation `observation-cc3224989af8f7c087574a3fc560740145a8695a01490802292f4afe0f0e69d9`
  and the [physical recheck](research/lifecycle-070.json) as
  `observation-d19d2480e36e70ccc54cb73cc0d5422622b5728fe6676e5ed76e0ab7eb96830e`.

Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,848 tests**, none ignored. Both store plans passed
**231/231** with no lost checks or regressions. Both nine-pair
concurrent gates passed unchanged. Concurrent commit p99 medians
were 7,733 → 7,715 µs and 8,987 → 8,617 µs. The first ungated serial
file-size diagnostic improved from 495,616 to 462,848 B. The second
was unchanged. Ordinary executables were byte-identical; these
diagnostics do not establish a product improvement.
No change to the 49 joint checks or the representative 2 PB floor.

## Shared layout and fresh views — 2026-12-20

**D069: smaller values, larger ledger, no joint improvement.**
The [four-treatment study](research/layout-069.md) executed 96 live
histories and 288 windows with 2,208 fan-outs and 6,048 attempted
member jobs. It checked 432 joined grants, 880 local View calls,
576 indexed records, 2,400 prefixes and 2,304 exact retry positions.
All **4,608** vote values were resolved after reopen. No live
window met the planning budget.

* An independent reconstruction from the raw transcripts agreed on
  192 voter readbacks, 864 grant replies, input hashes, verdict
  lengths and selected record bindings. Slices cut aggregate vote
  values 14.48% and serialized ledger requests 12.99% but increased
  stored ledger growth 1.81%. The separate View and Grant treatments
  had identical storage charges at fixed vote representation.
* [Independent pricing](research/layout-replay.md) agreed on 896
  rows, 9,216 cells, both force counts and every integer boundary.
  Both peak reservations preserved nine cold fits and eleven failure
  witnesses. At one 16 µs force, across the two links, serving paths
  and caller schedules, the fit counts were Base 115, Grant 53,
  Slices 87 and Both 37. None added a price over Base.
* Eight engine tests covered malformed or missing slices, changed
  verdicts, wrong scope or nonce, split ownership, revocation,
  erasure, lost replies, adoption, exact retry and the combined
  recovery limit. Seven model and twelve additional verifier tests
  passed. All **84** CLI challenges failed closed, including 45
  rehashed reports and 30 repinned traces. A required XFS reflink
  copy of all 97 evidence files reproduced the receipt exactly.
* Nineteen earlier receipts matched byte for byte. D065–D068 replay,
  D064 routes, D063 physical recapture and a fresh D062 deployment
  restore verified. The decision archive retained 39 entries and
  appended the [D069 pivot](research/layout-069.json) as
  `observation-2d91f8f5993ce2980e855282144d254885799e97b57b6683768d7aa77caeea83`.

Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,827 tests**, none ignored. Both ordinary store plans
passed **231/231** without regression or lost coverage. Both nine-pair
concurrent gates passed unchanged. Commit p99 medians were 8,027 →
8,157 µs and 8,343 → 8,094 µs. The first ungated serial point p95
improved from 3,591 to 2,267 µs. The second serial throughput
diagnostic regressed from 743.85 to 677.05 transactions/s; median
within-pair change was −13.07 (four regressions, four unchanged,
one improvement). Both sides used identical ordinary executables.
The diagnostics do not show a causal product change. The 49 joint
checks and 2 PB representative floor are unchanged.

## Online indexed serving — 2026-12-20

**D068: the selected bytes served real subsequent calls; no live
window met its budget.** The [comparison](research/online-068.md)
ran 36 histories, 108 windows, 828 fan-outs and 2,268 attempted
member operations in those rounds. The two voters independently
constructed 216 records (5,111,808 B including repeats). All records
matched the reconstruction. The [checker](research/online-replay.md)
validated 900 prefixes and 864 exact retry positions, including 72
controls, with matching reopened views and outcomes.

* A second reconstruction from the logical traces reproduced the
  padded input bodies, directories, predecessor links and whole
  record digests for all 216 records. It independently matched the
  57,240 input bytes read for 24 dependent points and 932,868 B
  for 54 complete-window Follow calls. Indexed scalar Observe fell
  from 373,090 to 81,464 ns median. Combined Observe and Follow
  won 33/36 later pairs, but through window end only 11/36.
* Independent integer accounting agreed on all 224 charge rows and
  2,304 boundaries, including their failing neighbours. All nine
  cold frontier fits and eleven failure controls survived. One
  16 µs force retained 28 scalar Index and 29 View prices across
  both links. No 32 µs or two-force price survived.
* Eight [engine tests](../crates/engine/src/quorum/indexed/online/tests.rs)
  covered divergent outcomes after identical early bytes, forged
  views, corrupt or truncated data, denial, erasure, overwrite,
  fork isolation, acceptance and learning loss. Reopening with an
  eight-position acceptance and a peer eight positions behind refused
  takeover. The current pair adopted the run and returned exact retries.
  Five stamp-audit and seven price-model tests passed.
* All **68** CLI challenges failed closed, including 45 rehashed
  reports and 14 repinned packet traces. All 37 evidence files
  were copied with required XFS reflinks and reproduced the receipt
  byte for byte. Nineteen older verifiers matched prior output.
  D067, D066 and D065 replay, D064 routes, D063 physical recapture
  and a fresh D062 deployment restore verified. Decision memory
  preserved 38 observations and appended the [D068 pivot](research/online-068.json)
  as `observation-5c841b1e6608f729347fbe43cd9aabe6370dfde179619730a7087c35dd8ea439`.

Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,800 tests** with none ignored. Both ordinary store
plans passed **231/231** without regression or lost coverage. Both
nine-pair concurrent gates passed unchanged. Median commit p99 went
from 7,522 to 8,337 µs and 8,019 to 8,162 µs. The serial diagnostics
were unchanged. The ordinary executables were byte-identical. This
generated comparison does not qualify a deployment or change any
of the 49 joint checks or the 2 PB retained-payload floor.

## Voter body delivery — 2026-12-19

**D067: no fetch-only allocation or live fit.** The
[comparison](research/delivery-067.md) tested 224 priced rows and
2,304 time boundaries. A separate integer calculation matched every
row, limit, failing neighbour and joint price. Both arms retained
nine foreground cold fits and eleven failure witnesses. At a 32 µs
step only three scalar push prices and one fetch price fit both
loss schedules. The fetch price was already a push fit.

* The [matched trial](research/delivery-replay.md) ran 48 live
  histories, 144 windows and 1,104 rounds with 3,024 attempted member
  operations. A second reconstruction from the pinned traces matched
  all **504 compact confirmations and 108 bound offers**, including
  byte counts, timing sums, 1,200 prefixes and 1,152 retry positions.
  Median later scalar traffic was 53,573 B Resident, 45,391 B push,
  26,605 B early fetch and 45,807 B late fetch, including modeled
  tags. No later compact window passed even the optimistic 16 µs
  codec screen. Three first windows did. No live window passed.
* Ten engine tests covered compact status preservation, malformed
  replies, stale access, cancellation, slot reuse, loss, a higher
  term and policy changes. Eight model and four frame-verifier tests
  passed. All **52** CLI challenges were refused. None of 35 rehashed
  reports or eight repinned traces could publish a fresh receipt.
  An XFS reflink copy of all 49 evidence files reproduced the receipt
  exactly. Nineteen historical verifiers reproduced their outputs.
  D066 and D065 replay, D064 routes, D063 physical recapture and a
  fresh D062 deployment restore all matched.
* Decision memory retained 37 observations and appended the
  [D067 pivot](research/delivery-067.json) as
  `observation-0cbd49dd7758421b2b9204f7d48a8c17157a24a71ad192571c016e129b3a8e64`.

The integration review caught a timing compatibility issue: wrapping
the new broadcast hook would have moved D065 and D066 packet copying
inside the measured scatter. Their original timing boundary is restored.
A regression test checks both entry points; all D067 arms still time
broadcast including packet creation. The pinned measurement was not
rerun or replaced.

Final checks on 2026-12-20 passed formatting and strict all-feature
Clippy. Debug and release each passed **2,780 tests**, none ignored.
Both ordinary store plans
passed **231/231**, no lost coverage or regressions. Both nine-pair
concurrent gates passed unchanged. Median commit p99 was 7,696 →
7,681 µs and 7,571 → 7,674 µs. The first serial diagnostic improved,
the second was unchanged. The package-specific ordinary executables
were byte-identical. No ordinary-store speedup or joint qualification
is inferred; the 49 mandatory checks and 2 PB floor remain unchanged.

## Owner-driven completion — 2026-12-19

**D066: faster dispatch, no independent fit.** The [matched
comparison](research/owner-066.md) replayed the 18 Resident sources
from D065 on four paths, with **72 samples, 216 windows, 1,656
fan-outs and 4,536 member operations**. Both independent paths used
the same missing peer. Polled won all 36 later paid pairs. Median
scalar dispatch fell from 165,831 to 46,056 ns and paid time from
189,909 to 68,810 ns. The 100 Gbit/s tagged Reply:2 allowance at
1 µs flight and 32 µs protection is 20,312 ns. Continuous polling
exceeded four contexts in every window. None of 96 positive-price
independent cases passed.

* The [verifier](research/owner-replay.md) checked the complete D065
  chain and three new live histories. Across nine live windows it
  checked 69 fan-outs, 189 member operations in those rounds, 75
  prefixes and 72 retry positions including six controls. Both Reply
  callers selected identical records. All reopened views matched.
  No live window fit. Prepared responses made no decisions.
* A separate calculation from source spans, job intervals and D065
  charges matched every measured window, 80 tagged uniform limits and
  80 paid step boundaries, including their failing neighbours. Repricing
  preserved nine D064 foreground fits and eleven failures. No new
  cold capacity or power-loss protection is inferred.
* The [engine tests](../crates/engine/src/quorum/tests/owner.rs)
  covered 16 cases including partial submission, stale and duplicate
  completions, loss, timeout, revocation and cancellation with a
  majority acceptance subsequently adopted on election. All **40**
  CLI challenges failed closed, including 26 rehashed reports and
  five repinned packet mutations. An XFS reflink copy reproduced
  the final receipt byte for byte. Nineteen historical verifiers
  matched their prior output exactly. D065, D064, D063 physical
  recapture and a fresh D062 deployment restore verified.
* Decision memory preserved 36 observations and appended the
  [D066 pivot](research/owner-066.json) as
  `observation-7b18d7f49244bc323cdb32c78946c39920aa4249151174b2f7f14f1f9b6dbbd1`.

Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,757 tests**, none ignored. Both ordinary store plans
passed **231/231** with no lost coverage or regressions. Both nine-pair
concurrent gates passed; median commit p99 was 7,406 → 7,174 µs
and 7,860 → 7,764 µs. Both serial diagnostics were unchanged. The
ordinary binaries were byte-identical, so these timings do not show
a product speedup. The 49 joint checks and 2 PB floor are unchanged.

## Voter dispatch — 2026-12-19

**D065: all histories verified, no live budget fit.** The
[paired trial](research/dispatch-065.md) collected 36 histories,
108 windows, 828 fan-outs and 2,916 exchanges including scalar
calls. Every arm used the same generated genesis with one voter
missing. The [checker](research/dispatch-replay.md) confirmed
900 prefixes, 864 outcomes including 72 controls, exact live and
post-reopen retries, corresponding D048 images and 10,030,152
framed bytes. The 1,495,296 useful bytes count repeated trials,
not distinct retained history.

* At 100 Gbit/s the original serial ceiling is 24,392 ns. With
  1 µs flight and 32 µs protection the common additional allowance
  is 1,456 ns per round. Separate integer calculations agreed on
  all 348 boundaries, 828 sorted frame sets and both link prices
  for every measured window.
* In all 36 later matched windows resident replay and the live
  gaps outside the peer calls were shorter. Through window end
  the resident arm won 28/36. Serial replay fell from a median
  1,127,659 to 175,165 ns. Its **minimum** was 162,240 ns, over
  the entire 120,832 ns budget. These are observed in-process costs.
* The [engine controls](../crates/engine/src/quorum/tests/resident.rs)
  exercise busy admission, stalls, missing replies, wrong term or
  member, malformed results, worker loss, uncertain application,
  fresh election, retry and policy changes. All 32 CLI challenges
  failed closed, including twenty rehashed reports and six altered
  packet traces with updated pins. An XFS reflink copy reproduced
  the checked receipt exactly. Nineteen historical receipts also
  matched byte for byte. D064, D063 physical recapture and D062
  fresh restore verified. Decision memory preserved 35 entries and
  appended the [D065 revisit](research/dispatch-065.json).

The first debug gate rejected 26 overlap fixtures: under `umask 0000`
the test slot directories were writable by other users. The fixture
now creates private directories explicitly. All 27 overlap tests
passed under the same mask, including a new writable-directory
refusal test. Production fencing was not relaxed.

Final workspace checks used `umask 0022` in a child process.
Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,728 tests**, none ignored. Both ordinary plans
passed **231/231**, no regression or lost coverage. Both nine-pair
concurrent gates passed. Median commit p99 was 7,295 → 7,438 µs
and 9,124 → 8,106 µs. The first non-gated serial point p95 median
rose 2,240 → 3,486 µs; the within-pair median change was −43 µs
(three regressions, four unchanged, two improvements). Both sides
used the same ordinary binary. Do not infer a performance change
in the store. The 49 qualification checks and 2 PB floor are unchanged.

## Upstream reconstruction and pending reads — 2026-12-19

**D064 moved work, not authority.** [Reproduction](research/upstream-replay.md)
uses the exact D063 price receipt. Its [successor](research/upstream-064.json)
records a separate generated comparison. No timing or service assumption
is a deployment guarantee.

* **Exact bytes:** [1,008 reconstructions](../crates/goals/tests/upstream_repair.rs)
  matched the frozen Array8 solve and original. Donors supplied 48
  packets throughout. Destination payload was 48 → 16 or 32 packets;
  all hops were 48 → 56 or 64. Altered helper identity, bad source or
  partial bytes, omitted or repeated contributions, changed operator,
  revoked, stale and rehashed wrong results failed closed. Retry
  discarded staged data and required a fresh version.
* **Actual quorum calls:** on two responding voters and one missing
  voter, seven pending starts used 21 → 3 Inspect requests with seven
  checked reads in both arms. Scalar and grouped transcripts agreed;
  all eight receipts replayed without moving the head. Tests exercised
  election during the group, changed policy, private branches, late
  arrival, an uncertain decision and an altered retry.
* **Modeled service:** ten combinations, 4,000 coordinates, 758,851
  trials and 4,784,692 checked phases. Independent checks reconstructed
  the five traffic matrices, funded every endpoint at the stored
  boundaries and reconciled all 100 band frontiers, sixteen joined
  results, 49 clock limits and the 199/200% slow-helper crossing.
  The [study](research/upstream-064.md) finds six cold choices at
  100 Gbit/s, zero with a common cut. At the probe only the separately
  submitted groups fit, not the recorded arrival pattern.
* **Replay:** 21 negative CLI controls refused with no successful
  output or panic, including 14 rehashed reports. The D063 physical
  recapture, original D062 deployment with fresh restore, and nineteen
  byte-identical historical receipts reproduced. The new decision
  archive preserved all 34 observations and appended D064 as entry 35.

Formatting and strict all-feature Clippy passed. Debug and release
each passed **2,707 tests**, none ignored. Both ordinary plans passed
**231/231** without regression or lost coverage. Both nine-pair
concurrent gates passed; median commit p99 was 7,718 → 7,525 µs and
7,694 → 8,052 µs. Serial diagnostics were unchanged. The ordinary
executable was identical on both sides; this does not time the new
experimental quorum API. The 49 mandatory qualification checks and
2 PB representative floor are unchanged.

## Finite service prices — 2026-12-19

**D063 found no shared allocation.** The [review](research/finite-063.md)
reproduced the frozen D062 receipt and priced 60 fixed designs through
seven operating rows, two term distributions and growth to 10 PB.
The [report](research/finite-063.json) binds the exact [plan](research/finite-plan.json)
and 520,894 B result. [Portable and physical replay](research/finite-replay.md)
agreed. This is a constrained search on generated data, not a deployment.

* **Evidence:** the checked chain covered 912 physical files and 198
  recovery obligations (54 restored, 144 refused). Ten records and
  68 named exchanges reconcile to 237,568 record B, 139,712 useful B
  and 895,852 framed B including local traffic. Recapturing from XFS
  reflink copies preserved the exact input digest. No timing producer
  was repeated.
* **Correctness:** all 4,056 prefix comparisons matched exact
  scan. Removing fallback changed eight results and ignoring the
  suffix changed four. Missing authority was unavailable in all
  four histories. Restricted views bypassed prefix reconstruction.
* **Costs:** the [clock checker](../crates/goals/src/convergence/finite/hot/audit.rs)
  reconciled all 35 layout/link profiles and both read schedules.
  [Cold repricing](../crates/goals/src/convergence/finite/reprice.rs)
  independently reconstructed the boundary masks and Pareto sets
  from D062 demands. Separate integer calculations agreed on the
  122 Gbit/s necessary rate, 178/179% and 209/210% burst boundaries
  and all ten window charges across the profiles. The only two
  separate-ingress cold fits still missed the 32 µs probe with
  the observed sequence.
* **Adversarial replay:** 21/21 CLI challenges refused without panic
  or a success payload. Eight rehashed reports altered verdicts,
  device limits, voter charges, ranking, indexing, masks or bandwidth.
  Eight repinned captures changed traffic, chronology, runner identity,
  physical counts, recovery, validation or body size. Five more tested
  the report pin, partial physical flags, runner substitution, the
  wrong wave history and an occupied output. The [frozen CLI tests](../crates/goals/tests/finite_prices.rs)
  include a rehashed one-byte change inside the packet-size allowance.
* **Continuity:** nineteen earlier receipts matched byte for byte.
  The retained D062 deployment and a reflink copy each reproduced
  `0a6ca4f5502d…` on a fresh restore. Only verifier elapsed times
  varied. All three arms restored 80 positions, 49 exams and ten
  retries each. The new design archive preserved 33 entries and
  appended the D062 revisit as entry 34.

Workspace formatting and strict all-feature Clippy passed. Debug
and release each passed **2,684 tests** (25 added, none ignored).
Both ordinary plans passed **231/231** without regression or lost
coverage. Both nine-pair concurrent performance gates passed.
Median commit p99 was 7,273 → 7,465 µs and 8,135 → 8,593 µs.
The second **non-gated serial** diagnostic flagged throughput,
745.28 → 665.55 transactions/s (−10.7%), and the corresponding
payload rate. This was the same ordinary binary (`3c7bd05a3310`)
and group width on both sides; four pairs regressed, four were
unchanged and one improved. Keep the result, not an engine speed
claim. The 49 mandatory checks and 2 PB representative floor
are unchanged. No qualification credit.

## Architecture convergence — 2026-12-19

**D062 did not identify a joint winner.** The [frozen comparison](research/convergence-062.md)
evaluated 468 architectures × seven scenarios, 3,276 baseline cells
and 206,388 diagnostic counterfactuals. Each baseline trace was
audited independently for service, arrears, headroom, exact repair
charges, a next-byte refusal and missed deadlines. A separate
calculation from the compact rows reconciled the scenario survivors,
Pareto sets, matched differences and all 64 joint intervention counts.
The three goals of reproducing a calculation, meeting its modeled
limits and qualifying a real deployment are distinct.

* **No single or double ideal change rescues a common design.**
  The minimal set is decision, media and selection. Twelve Array8
  scan designs survive with those resources unconstrained. At
  higher assumed provision, 72 choices survive clustered repair
  and 36 survive dispersed repair at 2 PB. All dispersed survivors
  pay for smaller independently addressed units.
* **Intelligence and search:** seven reviewed primary-source
  notes; nine bundled decisions or a separate 32-entry archive.
  The research digest changed but all model results were identical.
  The adaptive order found 32 simulated survivors versus eight for
  diverse sampling at equal budgets where there was headroom.
  Neither the replay nor the papers provide independent product labels.
* **Actual execution:** all three local arms agreed at the same
  80 positions, 91,077 retained B and 228 versions. Each checked
  49 restored exams, 637 points, 392 ranges, 1,778 hits and 48
  subscription positions, rejected both changed lost-ACK retries
  and verified ten direct retries after fresh restore. The two
  secondary arms also refused missing, old and forged index state
  on all three branches. These 49 exams are not the 49 mandatory
  qualification checks.
* **Service:** 90,624 useful B in twelve mixed groups per arm.
  Native delivered all twelve within 40 ms. Renewable and Learned
  delivered one each. Their derived frame totals were 443,342 and
  500,843 B. All three copied 171,670 B. There is no measured
  energy, real failure-domain or representative coverage.

The deployment receipt reproduced with a fresh restore and again
from an XFS reflink copy. Ten review and eleven deployment challenges
failed as required, including changed memory, recomputed false verdicts,
altered timings, invented implementation credit, changed mixed reports
in each arm, wrong binary or evidence pins and nested scratch. All
were rejected without a panic or a success payload. A [frozen CLI
test](../crates/goals/tests/convergence.rs) checks the published
decision and a rehashed mapping substitution. The local decision
archive retained all 32 previous entries and added the D062 pivot.

Strict workspace Clippy and formatting passed. Debug and release
each passed **2,659 tests**, none ignored, including 43 new checks.
Nineteen historical receipts replayed byte for byte. Both store
plans passed **231/231** with no regression or lost coverage. Both
nine-pair concurrent gates passed; commit p99 medians were 7,369 →
7,343 and 7,606 → 8,407 µs. Serial diagnostics were unchanged.
The ordinary executable was identical (`3c7bd05a3310`). The joint
profile, 49 mandatory checks and 2 PB representative floor did not
change.

## Standby readback isolation — 2026-12-19

**D061 let a disjoint repair serve a fresh reader during standby
verification. It did not free the writer between selections.**
Keep the [private readback](architecture.md#d061--pin-a-standby-without-holding-the-global-lease)
for urgent progress and one joint selection for already-ready
work. This is not evidence of multiple independent repair lanes.

### Compare from the same physical event

The [trial](research/readback-order.md) copied the two D060
combined histories into three arms each, using 132 XFS reflinks.
Prepare one target, start the other and signal just after the
peer's first 64 KiB read. Held and Pinned try to publish the
ready role at that point. Held retains the global verification
lease; Pinned keeps the slot, immutable handles and watch but drops
the lease. Wave waits for both verifications and publishes once.
All three use the same due roles, donor sets and initial bytes.
The order of the arms reverses between histories.

| Median ms, eight unpaused rounds per arm | Held | Pinned | Wave |
|---|---:|---:|---:|
| First block to first usable grant | 19.399 | **6.634** | 20.662 |
| First block to both repairs serving | 27.152 | 23.306 | **20.662** |
| First drain to exclusive lock | 11.781 | 0.191 | 0.195 |
| Cumulative reader interruption | 18.807 | 6.908 | 3.268 |
| Longest interruption in a round | 14.921 | 3.721 | 3.268 |
| Sum of selector calls | 26.043 | 12.716 | 6.409 |
| First selector entry to writer release | 27.142 | 23.113 | 6.807 |
| First selector entry through settlement | 37.685 | 34.049 | 18.003 |
| Entire round, including preparation | 191.137 | 190.204 | 179.335 |

Pinned delivered the first answer sooner than both alternatives in
**8/8** comparisons. Its median fell 65.8% against Held. In all
eight the fresh hit and miss finished before the peer reached
`Checked`, by at least 8.047 ms. Held and Wave never did so.
Pinned beat Wave to **both** repairs in only one comparison, and
finished the whole round before Held in only four. The gap between
the two Pinned calls was 9.735 ms at the median. It remained
reserved, even when no selector code ran.

The [checker](../crates/goals/src/order_check/sector/volume/readback.rs)
replayed both marker transitions and the joint alternative. All
eight matched triples reached the same banks. The two separate
orders produced identical marker sequences. Per arm, 16 unpaused
preparations read 236,826,792 B and wrote 60,204,648 B, retiring
36 files of the same total length as the writes. The largest
worker storage residual was 57,344 B. Per selection the writer
read 8,192 B and wrote 4,096 B; Held and Pinned each paid for
16 selections and Wave for eight. All 40 cleanup tickets settled
and replay was rejected. No payload transfers were observed during
cleanup; time for close, unlink and sync remains charged.

### Forced handoffs and invalidation

Four extra rounds held the peer at its first block. In both Held
trials the harness released it at drain and `Checked` preceded
`Locked`. In both Pinned trials the first marker, fresh response
and selector return preceded release. The next selection installed
the exact staged peer file without a second readback. These rounds
cost 147,917,376 preparation bytes, eight selections and 16 retired
files. They supply no timing credit.

In [12 additional incidents](../crates/reference/src/sector_order/volume/readback/faults.rs),
a transient standby directory entry or hard link to a live donor
invalidated the peer. Revocation after abandoning the pair rejected
the prior ticket. Interruption at `Staged` preserved the old cut;
`Published` and `Serving` required the new one. The wrong marker,
expired grant and admission with unpaid recovery debt were refused.
Ten first roles reached the selected cut and no peer did. Of
450,932,256 preparation bytes, **263,043,816 B** went to unselected
roles. Recovery removed 72 files and a second pass found none.
Engine tests also revoked during a private read and changed a
non-donor on the same volume. These are not power-cut tests.

All **221,202** post-restart requests matched, with 130,374 hits,
12,630 earlier-volume winners, 1,014 cross-volume links and
66,751,488 requested and thread-counted bytes. The checker verified
all 138 final files and required empty inactive directories.

### Why an earlier response is not capacity

At 138 repairs/s, 20% reserve allows **11.594 ms** of selector
service per pair and **5.797 ms** per interruption. On scattered
history the Pinned peak interruption passed at **4.771 ms**, but
the writer span peaked at **31.098 ms**, versus 31.154 ms Held
and 7.150 ms Wave. Even the sum of the two Pinned calls reached
15.169 ms. Two jobs per pair and one stalled reservation leave
room for seven pairs rather than fourteen at the 15-slot planning
point. The extra marker costs another 861,120 B/s.

The [resource screen](research/readback-order.md#d060-derived-optimistic-pricing)
retains D060's 73 feasible starting rows out of 960. It allows
overlapping preparation but charges the measured gap between
calls, tickets, cleanup and whole groups by both deadlines.

| Control | Optimistic fits | Meaning |
|---|---:|---|
| Held / Pinned, separate cuts | 0 / 0 | Neither writer span fits. Pinned meets the interruption limits in all 73. |
| Wave, independently staggered lanes | 73 | One shared marker per pair; concurrent preparation is assumed. |
| Coordinated Wave, serial / pipelined retirement | 0 / 0 | Wait for a whole group of lanes and then publish each pair. |
| Hypothetical fused wave | 73 | Give all lanes one selector at the observed pair cost and ignore cleanup. |

At scattered 2 PB, 128 assumed sites and 64 volumes/group,
the staggered screen still requires 63 useful members. For eleven
lanes the coordinated cycles are 354.104 ms serial and 209.789 ms
pipelined, requiring 183 and 107 members respectively. Even the
122.794 ms hypothetical cycle leaves only 2.206 ms before the
125 ms urgent limit at 63 members. No row fits the measured single
preparer or the durable decision clock. None fits both the service
screen and the separate first-response sensitivity. No learned
choice among the measured orders adds a fit.

### Readback evidence and regression gates

Independent arithmetic agreed on all **5,760** arm and coordinated
prices, including seven serial cases unable to finish even one
whole group in 900 seconds. All **80** [altered-evidence cases](../crates/goals/examples/readback-faults.rs)
were rejected for the intended reasons and restoration reproduced
the receipt. Six prior harnesses reproduced 33, 40, 63, 68, 84
and 77 refusals. Eighteen earlier receipts replayed byte for byte.
The [decision note](research/readback-061.json) was recorded
against the frozen protocol with all 31 previous observations
preserved. SHA-256 prefixes: runner `f56da1cb3fc3`, trial
`a675d1b461ea`, checker `4962f878abb2`, receipt `e85d3060e7fb`.

Formatting, feature checks and strict Clippy passed. Debug and
release each passed **2,616 tests**, none ignored. Both store plans
passed **231/231**, without regression or lost coverage. Both
nine-pair concurrent gates passed. Commit p99 medians were
7,508 → 7,732 and 7,561 → 7,731 µs. The ordinary binaries were
identical (`3c7bd05a3310`). The 49 mandatory joint checks and
representative 2 PB floor are unchanged.

The [non-gating serial diagnostic](performance.md) flagged the
8×32 workload: 733.78 → 670.29 transactions/s and 1,502,780 →
1,372,745 useful B/s, down 8.7%. Four of five control-first pairs
regressed, versus one of four candidate-first. The order difference
and identical executables do not support attributing the slowdown
to the experimental change.

## Bounded repair admission — 2026-12-19

**D060 found no capacity advantage from reserving cleanup later.**
At the same scratch and restart bound, the early pool could select
a third pair while two claims were still open. The split owner had
to wait. Their modeled service coverage was identical. This changes
the [control for future trials](architecture.md#d060--reserve-one-pair-through-the-bank-switch),
not the qualification verdict.

### Controlled queue pressure, not a throughput run

The [runner](../crates/reference/src/sector_order/volume/admit/episode.rs)
started from D059's settled inline selection on each history.
All 132 starting copies used XFS reflinks. Two original `Combined`
controls and 16 matched `Split`/`Pool` comparisons exercised one
pair preparer on private files. Preparation within these challenges
was sequential. There was no wait for unrelated future repairs.

| Policy | Episodes | Roles prepared / unused | Peak inactive roles | Files collected on restart | Restarts above D059's four-role limit |
|---|---:|---:|---:|---:|---:|
| Combined | 2 | 8 / 0 | 4 | 20 | 0 |
| Split | 16 | 96 / 20 | 6 | 138 | 2 |
| Pool | 16 | 96 / 20 | 6 | 186 | 10 |

* The original control refused the third reservation. Both new
  owners could stage it, retaining up to 22,495,888 B sparse or
  22,758,032 B scattered in the six inactive roles. These are
  file lengths, not device allocation or transient fault-injection
  space. All 16 split attempts with two claims still open refused
  before any marker I/O. The old grant continued to answer.
* In the clean handoff the pool published immediately. Split
  reclaimed the second job first and published the **same verified
  files** without preparing again. A byte-identical substitution
  in the standby slot or a transient hard link to a live donor
  prevented publication. Failing after one unlink did not return
  capacity, even after the other job completed.
* The [checker](../crates/goals/src/order_check/sector/volume/admit.rs)
  tracked both banks, all old and staged pack identities, selector
  phases, exact file counts and byte charges. Interrupting after
  `NEXT` left the previous selection; after `Published` or `Serving`
  the new marker was authoritative for the expected cut. **80**
  switches reached disk, only **72** returned a ticket. Across all
  34 restarts, the wrong selection, expired grant, prior ticket and
  premature reservation were refused. The four-role owner refused
  all 12 six-role backlogs. Recovery removed 344 files and a second
  pass removed none.

The 200 preparations read **2,963,912,184 B** and wrote
**754,365,912 B**. Of that traffic 739,586,880 B paid for 40
roles never selected. This adversarial mix is not a failure-rate
estimate. The largest worker storage residual was 12,288 B.
All **221,202** post-recovery queries matched, including 130,374
hits, 12,630 earlier-volume winners and 1,014 cross-volume links.
The sweeps requested and accounted for 66,751,488 B. All 138
final files matched and every inactive directory was empty.

### Price a fully drained schedule

Use [D059 queued observations](#bounded-retirement--2026-12-19),
not the controlled pauses. Pad preparation, selector and
post-release work to separate maxima. The [calendar](research/admit-order.md)
reserves one stalled claim and counts only whole groups completed
by 900 s and seven days, including startup and drain. Both models
get the same `P+4` target pairs for `P` assumed paired lanes.
Split funds four possible cleanup jobs, Pool funds all `P+4`.
The following counts are **per policy**; there were no differing
calendar outcomes between them.

| Wait before selector / available cleanup workers | Lower rate, of 480 | Higher rate, of 480 |
|---|---:|---:|
| 0 / 2 | 44 | 29 |
| 1 ms / 2 | 44 | 29 |
| 5 ms / 2 | 44 | 25 |
| 0 / 1 | 0 | 0 |

All 73 baseline fits were at 2 PB and required 9–16 paired lanes.
Six needed more useful members than the prior deadline estimate.
At minimum useful density **68/73** could not afford even one
whole retry pair of groups in at least one horizon. None fit the
actual single preparer or the measured durable decision. The extra
20 higher-rate fits over D059's optimistic 9 come from **more
funded capacity**, not a faster implementation.

At scattered 2 PB, 128 assumed sites, 64 volumes per group and
138 useful repairs/s:

* Eleven lanes, 15 reservations and 7,439,646,720 B scratch allow
  up to 30 inactive roles. Pool budgets 447,892 watches, 139,811
  instances and 363,609 descriptors per site, **352 / 44 / 176**
  above Split, plus 369,098,752 B more memory across the fleet.
  These are modeled reserves; neither independent hardware nor
  memory service was demonstrated.
* Padded residence is 137,876,806 ns at 11,152,530 ns spacing.
  In 900 s, 64,547 steps complete but only 1,001 whole pairs of
  groups count. At 62 useful members that gives 124,124 of 124,200
  repairs. **63** suffice at both deadlines. They leave 10,689,335
  B/s for retries; the tighter horizon allows three whole retries
  per 986 due, or 3,042 per million. At 5 ms extra wait, even
  968 × 128 = 123,904 falls short.
* Holding 63 members fixed allows **2,307,690 ns** additional wait,
  or **3,719,958 ns** at 64. The next nanosecond fails in each case.
  In the retained queued traces, `Reading` to `Checked` alone took
  **13,616,927–24,416,803 ns** across 24 workers, inside the
  [shared lease](../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/pair.rs).
  No competing selector was timed during these sections. The
  independent-lane assumption needs a direct test.

### Admission evidence and regressions

Independent per-lane arithmetic matched all **1,920** prices and
**7,680** scenarios, including end-of-horizon rounding, whole
retries and both wait boundaries. All **77** [altered-evidence
cases](../crates/goals/examples/admit-faults.rs) were refused for
the intended reasons and restoration reproduced the receipt.
The five earlier harnesses reproduced 33, 40, 63, 68 and 84
refusals. Seventeen earlier receipts replayed byte for byte.
SHA-256 prefixes: runner `bf0f8e49e50d`, trial `f4c52700d184`,
checker `e23df7403ff0`, receipt `d122e83744e3`.

Formatting, feature checks and strict Clippy passed. Both debug
and release passed **2,602 tests**, none ignored. Both store plans
passed **231/231** without regressions or lost coverage. Both
nine-pair concurrent gates passed; commit p99 medians were
7,743 → 7,690 and 7,696 → 7,768 µs. Serial diagnostics were
unchanged. The ordinary binaries were identical (`3c7bd05a3310`).
The 49 mandatory checks and representative 2 PB floor did not change.

## Bounded retirement — 2026-12-19

**D059 freed the selector sooner without releasing the displaced
slots for reuse. It did not reduce total work.** Both arms used
[D058 shared publication](#paired-repair-selection--2026-12-18)
and the same new identity checks. Inline held the reservation
through cleanup. Queued handed off to a worker. The [experiment](research/retire-order.md)
used both retained histories, 88 starting XFS reflinks, two
prepared roles per selection and one pair preparer at a time.

### Twelve matched selections per arm

| Median, ms | Inline | Queued |
|---|---:|---:|
| Reader drain to first usable grant | 2.868 | 2.963 |
| Selector entry to release | **16.883** | **5.548** |
| Cleanup worker time | 11.084 | 13.592 |
| Selector entry through settlement | 16.883 | 19.492 |
| Reservation through selector release | 113.581 | 105.168 |
| Reservation through settlement | 113.581 | 118.597 |
| Complete two-selection window | 223.978 | 223.887 |

The selector returned earlier in **12/12** comparisons, a 67.1%
reduction in medians. Only **3/12** complete pair operations
finished sooner. The six complete windows took 1.353 s inline
versus 1.357 s queued in aggregate. Queued cleanup overlapped
11.32–14.75 ms of the next preparation in each window, but no
unforced second publication overlapped the first cleanup.
Shorter selector occupancy is not a throughput or latency guarantee.

The [checker](../crates/goals/src/order_check/sector/volume/retire.rs)
matched both old pack identities to the ticket, both installed
handles to the staged files, and each retired set to the expected
marker and role layout. Each arm removed 56 files containing
90,507,840 B. Its preparation workers read 355,637,664 B and
wrote 90,507,840 B. Each selection read 8,192 B and wrote
4,096 B. The cleanup thread reported no logical read or write
bytes; file close, metadata changes, unlink and directory sync
still cost time and resources. The largest worker storage residual
was 20,480 B. Do not sum overlapping device counters.

All **442,404** post-window queries matched. Per arm: 221,202
requests, 130,374 hits, 12,630 earlier-volume winners, 1,014
cross-volume links and 66,751,488 requested and thread-counted
bytes. Grant probes are separate. The checker reconstructed all
92 final files and required every inactive directory empty.

### Force the overlap, then try to delete a successor

In separate [controlled incidents](../crates/reference/src/sector_order/volume/retire/faults.rs),
hold the first worker just after it claims its job or just after
one unlink. In **four** trials across both histories the second
selection synced its marker and served the new grant before the
first worker resumed. Duplicate cleanup and overlapping repair
were refused. At two outstanding claims even unrelated work was
refused. Completing the second first admitted a disjoint reservation,
but the first target remained unavailable until its own sync.

Replay a spent ticket after the original pathname is selected again,
then while its replacement is itself awaiting cleanup. Neither
replay removed the file. Other challenges included revocation,
same-byte substitution, a hard link, interruption after one unlink
before or after another cut, interrupted drain, failed marker check,
and interruption after marker sync or grant installation.

All 24 incidents rejected the wrong selection and the prior owner's
ticket after restart. Eighteen blocked a new reservation until
reconciliation; recovery removed **128 files** in total and a second
pass found none. The injected interruptions exercise recovery logic,
not power failure or hostile filesystem races.

### Which capacity is actually available?

For 138 useful repairs/s the 20% reserve permits **11,594,202 ns**
of selector time per pair. If credits are taken only at selector
entry, two permit **23,188,405 ns** through settlement. Compare
independent observed maxima, not a sum of maxima:

| Profile | Inline selector | Queued selector | Queued cleanup | Queued claim lifetime from selection | Credits needed from preparation / selection |
|---|---:|---:|---:|---:|---:|
| Sparse | 20.398 ms | 6.249 ms | 17.814 ms | 24.447 ms | 11 / 3 |
| Scattered | 17.832 ms | 7.033 ms | 14.747 ms | 22.232 ms | 12 / 2 |

Both selector maxima now fit. With two credits the sparse case is
**1,258,185 ns over**, scattered has **956,449 ns** slack. This is
a worst-observation planning screen; there is no measured sustained
arrival stream. The implementation checks capacity before preparing,
not just before selection.

At scattered 2 PB, 128 assumed sites and 64 volumes/group, the
[ledger](../crates/goals/src/order_check/mount/price/volume/retire.rs)
adds 1,148,160 B/s for capture and cleanup to 93,888,576 B/s of
shared repair work. Of 113,817,866 B/s available, 18,781,130 B/s
remain. Allow 11 paired preparation lanes, two cleanup workers,
1.536 TB resident and 6,447,693,824 B private target space. At
least 62 members must be useful: their extra reads leave only
2,336,515 B/s versus a 19,248,064 B failed attempt. With all members
due the retry ceiling is 7,070 per million useful repairs. The
urgent and weekly deadlines, audit and reserve remain charged.

Independent arithmetic agreed on all **1,920** prices. Of 480
placement/group cases per rate, 44 lower and nine higher fit the
optimistic queued schedule, all at 2 PB. The nine higher fits were
all scattered. None fit inline, with early credit reservation, one
pair preparer, a stalled credit, dispersed rereads or the measured
durable decision. These conditional results do not qualify a
deployment.

### Evidence and regressions

All **84** [altered-evidence cases](../crates/goals/examples/retire-faults.rs)
were refused for the intended reasons and restoration reproduced
the receipt. The four earlier harnesses reproduced 33, 40, 63 and
68 refusals. Sixteen historical receipts replayed byte for byte.
SHA-256 prefixes: runner `bd354c2f0e30`, trial `46308f7d5805`,
checker `f4398d5bad10`, receipt `619988a67eaf`.

Formatting, feature checks and strict Clippy passed. Debug and
release each passed **2,586 tests** with none ignored. Both store
plans passed **231/231**, with no regressions or lost coverage.
Both nine-pair concurrent gates passed. Commit p99 medians were
10,492 → 9,043 and 9,163 → 9,617 µs. The 49 mandatory joint checks
and 2 PB representative floor are unchanged.

The [non-gating serial diagnostic](performance.md) flagged the
4×64 workload. Median final file length rose from 462,848 to
516,096 B (1.766 → 1.969 B per logical byte). Five of nine
candidate runs used more space, in both execution orders. The
concurrent medians were both 462,848 B. The ordinary executables
were byte-identical (`3c7bd05a3310`); the reports show file growth
in 4 KiB increments but cannot identify the allocation decisions.
This is not evidence of a change in D059's ordinary-store cost.

## Paired repair selection — 2026-12-18

**D058 halved the cumulative reader interruption for two ready
repairs. Cleanup still kept the selector too busy.** The
[paired experiment](research/pair-order.md) used both D057 Late
histories without republishing transactions. Each schedule ran four
pairs per history on private XFS copies: 16 rounds, 32 preparations
and 24 selections. All 48 starting copies used reflinks. Each
preparation actually rebuilt its role from three other roles.

### One marker versus two

Both arms started two workers together and compared publication
once both were ready. Their build intervals overlapped by at least
56.59 ms. This measures elapsed overlap, not independent device
service. The first worker could be ready up to 14.60 ms before
the other. There is no general license to wait for a peer.

| Median per pair, eight observations per arm | Separate | Shared |
|---|---:|---:|
| Time until both preparations were ready | 95.56 ms | 92.29 ms |
| First usable replacement grant from start | 102.70 ms | 98.62 ms |
| Both repairs serving from start | 113.28 ms | 98.62 ms |
| Cumulative reader interruption | 6.04 ms | 3.05 ms |
| Longest individual interruption within a pair | 3.22 ms | 3.05 ms |
| Complete pair including retirement | 119.57 ms | 111.56 ms |

Interruption runs from closing admission through another thread's
successful hit and miss on the fresh grant. The cumulative time
fell in all eight comparisons, a **49.5% reduction in medians** and
2.98 ms median paired saving. Shared finished both repairs sooner
in all eight pairs. It was faster to the first grant in only four,
and reduced the longest individual interruption in only four.
The full round includes instrumentation. These are local comparisons,
not service percentiles.

Each schedule's workers read **237,621,744 B** and wrote
**60,606,384 B**. Publication read 8,192 B and wrote 4,096 B per
selection: 16 times separately, eight together. Both retired 20
files. The checker accounted for each worker's direct reads and
required one combined block span covering both. Overlapping layers
were not added. Worker storage residuals peaked at 16,384 B.

All 24 paired sweeps agreed with the independent oracle. Each
arm made **294,936** post-repair requests, with 173,832 hits,
16,840 earlier-volume winners and 1,352 cross-volume links.
Requested and thread-counted bytes matched at 96,589,824 per arm.
Grant witnesses and failed attempts are separate from the sweeps.

### A prepared file is not a live grant

All eight separate second selections retained their disjoint proof
without another pack read. Both orders were exercised. No expired
grant returned an answer. An engine test held a peer at staging
while selecting a ready member. An unready union was refused.

The [26 incidents](../crates/reference/src/sector_order/volume/pair/faults.rs)
tested same-volume donor, key and spare changes, an unready peer,
standby damage before or after the first selection, serving damage,
revocation, interrupted drain, a corrupt marker, interruption after
joint or partial publication and interruption before reclamation.
Reopening required the correct selection. The two-slot owner blocked
another reservation until outstanding cleanup finished. The trials
selected 26 of 52 prepared members and cleaned 104 files. Of
974,626,512 logical preparation bytes, **487,313,256 B** went to
unused members. This deliberately adversarial mix is not a failure
rate estimate. No physical power cut was tested.

### The selector remains occupied after service returns

The [screen](../crates/goals/src/order_check/mount/price/volume/pair/price.rs)
uses the worst observed sum per pair for each metric. Count every
selector call, including marker staging before draining, through
cleanup and return. Check the time through the first usable grant
separately. These maxima need not come from the same round.

| Profile and schedule | Worst cumulative interruption | Selector through delivery | Selector through cleanup |
|---|---:|---:|---:|
| Sparse, separate | 6.63 ms | 16.50 ms | 29.54 ms |
| Sparse, shared | 3.43 ms | 6.13 ms | 18.63 ms |
| Scattered, separate | 7.02 ms | 13.55 ms | 25.89 ms |
| Scattered, shared | 3.49 ms | 7.04 ms | 22.66 ms |

At 2 PB, 128 assumed sites, 64 volumes/group and 138 scattered
repairs/s, both schedules meet the reader limits of 11,594,202 ns
per pair and 5,797,101 ns per individual interruption. Neither meets
the pair limit for the full selector. At the observed maximum,
shared would consume 1.564 seconds of selector time per second
against 0.8 usable. Even the mean implies 0.955 s/s at this rate.
Its maximum post-delivery work of 16.54 ms requires at least two cleanup lanes
if that work can move off the selector.

The following are **necessary resource screens only**:

* Shared saves 861,120 B/s for genuinely ready pairs. It leaves
  19,929,290 B/s versus 19,068,170 separately. Both need 11 paired
  lanes (22 preparations), 5,455,740,928 B of staging at the target
  and an estimated 1.536 TB resident across the fleet. Only one
  pair at a time was implemented.
* Charging unneeded members and whole completions by both deadlines
  requires at least 63 of 64 members due together for shared and
  all 64 for separate. Eleven lanes at 91 whole pairs per lane in
  900 s deliver 124,124 useful repairs at 62 members, short of
  124,200, or 126,126 at 63. This presumes correlated loss.
* One full retry costs 19,227,264 B before lost selector savings.
  Even spending all free traffic on retries allows only 7,506 per
  million useful repairs shared, 7,186 separately. Repeating one
  member per pair adds 1,326,681,216 B/s and earns no savings.

Of 480 placement/group cases at each rate, **44 lower / 32 higher**
met the shared resource, deadline and reader screens; separate
managed **44 / 29**. **None** met the complete serialized selector
screen. Ending serialization at grant delivery while leaving all
cleanup charged to the original lanes would preserve 44 / 32 shared
and 19 / 0 separate. That is a counterfactual, not a measured
pipeline. No dispersed, 10 PB, single-pair-lane or measured durable
decision case passed.

### Evidence and regressions

Independent calculations agreed on all **1,920** schedule/rate
prices, including selector occupancy. The [negative controls](../crates/goals/examples/pair-faults.rs)
rejected 68 alterations and restored the identical receipt. D055–D057
also reproduced their 33, 40 and 63 refusals. Fifteen historical
receipts replayed byte for byte. SHA-256 prefixes: runner `a7dcf11ed811`,
report `021824d7a621`, checker `63f85501f629`, receipt `a22d34583a25`.

Both 231-check store plans passed with no regressions or lost
coverage. Both nine-pair concurrent gates passed; commit p99 medians
were 7,538 → 7,287 and 8,738 → 8,587 µs. Serial diagnostics were
unchanged. The ordinary release was byte-identical (`3c7bd05a3310`).
Formatting, feature checks, strict Clippy and **2,574 tests each
in debug and release** passed, none ignored.
All 49 mandatory joint checks and the 2 PB evidence floor are unchanged.

## Standby repair and retirement — 2026-12-18

**D057 shortened reader interruption, not the repair itself.** Both
[schedules](research/overlap-order.md) reconstructed a pack from
three other roles and verified it once. Early checked an inactive
slot while the old view still served. Late did the same verification
after closing admission. Both published an exact selection, issued
a new grant and removed the retired files. Neither changed a decision.

### Time to a usable grant

Start at `Draining` and stop **after a separate thread uses the
new grant for a hit and a miss**, before retirement. Include the
pinned reader's drain, counter sampling, marker checks, publication,
thread dispatch and those two reads. The complete repair includes
reconstruction, staging and retirement as well.

| Measured on one local XFS host, 14 repairs per arm | Late | Early |
|---|---:|---:|
| Median interruption, ms | 16.588 | 3.194 |
| Interruption range, ms | 15.330–17.845 | 2.522–3.739 |
| Median time waiting for the pinned reader and taking the lock, ms | 0.637 | 0.637 |
| Median locked interval to reopening admission, ms | 15.490 | 2.257 |
| Median complete repair, ms | 83.691 | 86.279 |
| Maximum complete repair, ms | 100.001 | 102.757 |
| Successful new witness pairs during readback | 0 | 14 |

All 14 matched interruptions were shorter, with a **13.456 ms**
median paired saving. Only five complete repairs finished sooner.
After the first verification block, an entering reader saw the
old selection in Early and explicit refusal in Late. In all 28 turns
the earlier pinned reader finished before the exclusive lock, new
entrants during drain were refused, and the expired grant failed.
No service bound follows for a stalled reader.

### Same work across withdrawal

Across both histories each writer arm wrote **52,987,496 B** and
read **207,834,976 B** over its 14 repairs. Only
**8,192 B per Early repair** remained to read after drain: the
pending and installed selector pages. Late still had to check the
replacement. Each arm removed 14 displaced files. The first four
turns per history reintroduced absent roles, including two changes
of preferred key/root copy that D056 could not make.

The first pilot left 524,288 storage bytes unexplained on one turn;
it cannot exclude another table read. A second captured logical
transfers but timed unlock without delivering the grant. Neither
pilot counts above. The final run pinned the executable before
timing, checked exact per-phase `rchar` and `wchar` deltas including
sampler accounting and retained D056's storage checks. The largest
task residual was 20,480 B, below even the smaller 163,840 B key
table. Counts do not establish media service or the cause of the
pilot residual.

The 42 matched post-repair sweeps per arm made **516,138 requests**
with 304,206 hits, 29,470 earlier-volume winners and 2,366 links
across volumes. Both arms requested and recorded 177,104,896 B
each. These figures exclude the separate witness probes. The
[independent checker](../crates/goals/src/order_check/sector/volume/overlap.rs)
reconstructed the answers, physical role reads, markers and 92
final files, checking that all inactive slots were empty.

In **24 Early incidents**, a bad pack, key, root or pending marker,
swap, alias, permission change or interrupted drain left the old
view available. Explicit revocation and damage to a serving sibling
did not. Interruption after selector sync or on opening admission
required the new pin. Every recovery refused the wrong selection
and expired grant, blocked a second repair until cleanup, removed
three files, then found no debt. These were controlled interruptions,
not power loss or proof against unmediated writers.

### Conditional service and physical grouping

The [price screen](research/overlap-order.md#clock-storage-and-workload-accounting)
uses the maximum observed interruption and complete repair per
profile and schedule, with 800 ms per second usable. Of 480
placement/group cases per rate, Early passed both the resource
and interruption screens in **44 at the lower rate, 29 at the
higher**. Late passed none. At the minimum lane count based on
rate alone, only **30 / 7** respectively also finished enough
whole groups by 900 s and seven days. Repricing extra lanes for
deadline rounding kept all 44 / 29 within the modeled headroom.
Nine placement/group pairs fit both histories at both rates in
that sensitivity. **No single lane, dispersed reread, 10 PB case
or measured decision-clock case passed.**

For scattered Effective at 2 PB, 128 assumed sites, 64 volumes
per group and 138 repairs/s:

* The largest Early interruption was **3,505,221 ns** against
  **5,797,101 ns**. The 102,756,687 ns maximum whole repair
  implies **18 lanes**, 1.511 TB of modeled resident state and
  4,463,788,032 B of target staging. The implementation has one
  lane; no independent capacity is inferred.
* D056 left 113,817,866 B/s. Live plus book and selector charges
  consume 94,749,696 B/s. The remaining 19,068,170 B/s covers
  16,444,615 B/s for 62 useful members but not 25,071,298 B/s
  for 61. This is an optimistic **traffic-only** bound.
* Eighteen ideal lanes complete at most 1,962 whole groups in
  900 s. At 63 useful members that yields 123,606, short of
  124,200; at 64 it yields 125,568. The weekly comparison is
  83,429,514 versus 84,753,792 for 83,462,400 required. At the
  sparse high rate, 17 lanes yield just 124,032 in 900 s even
  with all 64 useful. That case needs an eighteenth lane too.

Independent arithmetic agreed on all **1,920** schedule/rate
prices and deadline-rounded lane counts. These estimates assume
available parallel work, balanced placement, no contention and
real co-placement of already-due members. Scratch is charged, not
compared with an approved deployment limit.

### Verification and regressions

All **63** [alterations](../crates/goals/examples/overlap-faults.rs)
failed for the expected reasons. Clean restoration reproduced the
receipt. D055 and D056 repeated their 33 and 40 refusals. Fourteen
historical receipts replayed byte for byte. SHA-256 prefixes: runner
`826027f36b8d`, report `4fc017979a7a`, checker `b0b0440aff28`,
receipt `5b660f89f10b`.

Both store plans passed **231/231** without lost coverage or
regressions. Both nine-pair concurrent gates passed; commit p99
medians were 7,272 → 8,190 and 7,581 → 7,503 µs. Neither serial
diagnostic flagged a change. The ordinary release was byte-identical
(`3c7bd05a3310`). Formatting, feature checks, strict Clippy and
**2,561 tests each in debug and release** passed, none ignored.
All 49 joint checks and the 2 PB representative floor are unchanged.

## Live repair custody — 2026-12-18

**The reader took the verified file without another pack read.
It still stopped serving for too long.** [D056](research/custody-order.md)
reused D055's two histories on 44 private XFS reflinks. The
[repair](architecture.md#d056--transfer-the-verified-replacement)
itself did **not** copy the answer. Both policies authenticated
three other roles, reconstructed all 888 pages, wrote and synced a
new file, renamed it and checked it through the handle to be installed.

### Same decisions and donor credit

Ten pairs covered all five pack roles in each history, alternating
which policy ran first. Each arm replaced four live packs and
restored six physically absent packs. In four restorations another
pack in the repaired volume and two in the sibling stayed omitted.
Both policies authenticated each donor once. Full checked the
remaining selected bytes; Live retained the continuously guarded
holders. Neither reused a grant across restart.

| Per arm, ten repairs | Full | Live |
|---|---:|---:|
| Root + donor reads, B | 109,160,040 | 109,160,040 |
| Candidate staged and read back, B each way | 36,372,480 | 36,372,480 |
| Additional reads of keys and non-donors, B | 23,789,568 | 0 |
| Total logical repair reads, B | 169,322,088 | 145,532,520 |
| Median reconstruction, ms | 66.82 | 61.29 |
| Median readback phase, ms | 28.21 | 12.88 |
| Median install alone, µs | 17.76 | 17.36 |
| Median critical steps, ms | 30.18 | 15.06 |
| Median pause including instrumentation, ms | 31.04 | 15.88 |
| Median whole-owner reacquisition, ms | 394.94 | 391.91 |

The **14.05%** reduction in logical repair reads was not a saving
on every holder. With four roles available after repair, three donors
and one target already covered all packs. Only the 163,840 B sparse
or 229,376 B scattered key table remained. With five available,
Live also avoided 3,637,248 B for the fifth pack.

The thread read-byte delta matched the direct readback bill in all
20 transfers and was zero during installation. From the start of
reconstruction through installation, bytes beyond direct reads
totalled 134,144 Full and 60,416 Live, peaking at 107,008 in one
transfer. This interval includes staging, probes and measurement.
The [checker](../crates/goals/src/order_check/sector/volume/custody.rs)
rejects an unexplained extra table or pack. Counters alone cannot
exclude cached accesses, attest descriptor identity or price media.

Each arm checked **368,670** post-repair selections with 217,290
hits. All 30 paired sweeps matched the scalar oracle and each other:
21,050 earlier-volume winners, 1,690 cross-volume links and
227,558,400 requested and thread-counted bytes per arm. These are
repeated probes, not new committed history.

In 24 fault cases a second thread asked for both a hit and a miss
under the old grant. Neither succeeded. Challenges included revocation
after reconstruction, donor, spare, root and key changes during
withdrawal, a corrupt candidate and, after readback, a same-byte
swap, alias, overwrite, unlink, sibling change and owner retirement.
Fresh acquisition restored the witnesses. These are not power cuts.

### Why the pause fails

The critical steps are isolation, rename and directory sync, readback,
then selection. Live was faster in all ten pairs (median paired saving
14.43 ms), but its range was **14.44–17.12 ms** even without probe
and counter overhead. At 105 or 138 repairs/s one global pause could
occupy at most 9.52 or 7.25 ms per repair, leaving no time for readers.
At the observed mean, Live needs 1.623 or 2.133 seconds of exclusion
per second. This rejects the serial schedule on the test host, not
all parallel schedules. Reconstruction and staging also need capacity.

### Cost of keeping ownership live

The [ledger](../crates/goals/src/order_check/mount/price/volume/custody.rs)
keeps D055's 900 s urgent reservation, weekly replacement, full
audit, reserve and wide links. It prices the root, extra guards,
a hypothetical selection journal, transient observers and scratch.
For scattered Effective at 2 PB with 512 B transfers:

| Added MB/s | 24 sites, 512 volumes/group | 128 sites, 64 volumes/group |
|---|---:|---:|
| Available after D055 | 58.505 | 113.818 |
| Full, 105 / 138 repairs per second | 370.499 / 486.941 | 425.739 / 559.543 |
| Live, unchanged key/root copy | 25.617 / 33.668 | 25.617 / 33.668 |
| Live with hypothetical Full fallback on copy change | 94.806 / 124.602 | 105.680 / 138.893 |

The two rates are sensitivities, not observations. The selected copy
changes when the restored role is zero, or one with zero withheld.
The implementation refuses that transition. At 128 sites, 128 of
635 ordered role/other-site combinations need a new copy; 123 of
those also have a spare pack. Even the modeled fallback costs more
than available at the higher rate. Before such fallback, the 128-site
margin after Live would fund at most 4.331645 extra complete retries/s.

Independent enumeration of 8,480 role/other-site cases across 40
rows agreed with the formula and all **480** group prices. At the
lower/higher rates, **60/56** fit conditionally with unchanged copy,
**19/0** with fallback and **0/0** with Full, an additional private
copy, a reopened pack read or a whole-group reread on dispersed
repair. None fit at 10 PB or met the durable decision clock.
These prices do not demonstrate grouped custody, independent
bandwidth or the verification of new growth.

### Reproducibility and ordinary store

All **40** [altered evidence cases](../crates/goals/examples/custody-faults.rs)
failed for the expected reasons and restoration reproduced the clean
receipt. The shared harness also reproduced D055's 33 refusals.
Thirteen historical receipts replayed byte for byte. SHA-256 prefixes:
runner `6ed6c915b0e7`, report `689470db80a6`, checker `84f181a208fb`,
receipt `248493d9fecd`.

Both store plans passed **231/231** with no regressions or lost
coverage. Both nine-pair concurrent gates passed; commit p99 medians
were 7,237 → 7,326 and 7,876 → 7,598 µs. The eight-client serial
diagnostic reported higher throughput, 658.8 → 750.8 transactions/s.
The binaries were identical (`3c7bd05a3310`); do not attribute that
difference to custody. Formatting, feature checks, strict Clippy and
**2,548 tests each in debug and release** passed, none ignored.
All 49 mandatory checks and the representative 2 PB floor are unchanged.

## Fenced volume reads — 2026-12-18

**D055 reduced local read time, not the cost of acquiring a volume.**
The [trial](research/fence-order.md) compared D054's full pre/post
walk with a [fenced owner](architecture.md#d055--fence-the-reader-before-changing-a-volume)
on the same private files. All 44 copies used XFS reflinks. The
checker reconstructed the originals and copies, including roots,
keys and packs, from the same two generated histories. No new
transactions, independent replicas or audit credit.

### Matched queries

The 48 pairs crossed both histories, both directory policies,
two role masks, three probes and both transfer sizes. Each arm
answered **589,872 requests** including 242,208 misses. The
complete answers, earlier probes, winners, links and per-role
charges matched the independent D054 control. Requested and
thread-counted bytes were both **1,903,352,832 per arm**. Each
of two overlapping block layers recorded 1,905,495,040 B for the
walk and 1,907,129,344 B for the owner. Do not sum the layers
or infer media traffic from the difference.

| Scattered adaptive, 512 B | Walk µs/request | Fenced µs/request | Requested bytes each |
|---|---:|---:|---:|
| Latest | 77.17 | 42.00 | 4,469,760 |
| Effective | 64.57 | 29.28 | 3,286,016 |
| Migration | 51.41 | 12.83 | 3,686,912 |
| Effective, two different omissions per volume | 81.77 | 58.01 | 6,778,880 |

The walk required **11,797,440 holder checks**; the owner recorded
**1,179,744 aggregate observations**. These are different operations,
not a tenfold speedup. Total sweep time fell from 52.919 to 34.951 s,
**89.71 → 59.25 µs/request (−33.95%)**. The owner was faster in
all 48 comparisons. Median paired savings were
30.36 µs/request when it ran first and 30.80 µs when it ran second
(24 each). This is one local run per case, not a tail guarantee or
a measure of distributed service.

### Revocation and reacquisition

Both a miss and a hit at cut one were refused under the old grant
in all **24 incidents**. The changed pack belonged to the later
volume. Cases included an overwrite with restored mtime, unlink,
permission change, same-byte replacement, directory move, hard
link, retirement on simulated watcher loss, interrupted switch,
damaged renewal, sibling change, clean renewal and grant rotation.
The old grant still failed after reacquisition. Engine tests also
removed a real watch, changed files between resolution and return,
and held a reader across a writer's attempt to take the lock.

Revalidating one sparse volume checked **18,354,340 B in 11.59 ms**;
scattered checked **18,419,876 B in 10.82 ms**. The reader retained
its indexes only after the complete check against the original root.
Full restart medians over 12 incidents per history were 408.96 and
377.80 ms respectively, checking both volumes and rebuilding the
maps. This is process-local owner recreation, not a power loss test.

An initial restored pack failed to reopen: XFS reported general
alignment of 512 B for the replacement and 4,096 B for a reflink.
Both reported 512 B direct reads. The reader now requires matching
memory and read constraints and records the stricter compatible
general alignment. A release test also caught a stale renewal. A
duplicated writable descriptor reproduces a late close alarm with
no content change. The fixture now waits for writer closure before
admission; the owner still refuses on the alarm.

### Scattered Effective at 2 PB, Guarded 3+2, 512 B service

The [ownership prices](../crates/goals/src/order_check/mount/price/volume/fence.rs)
start with D054's six constraints and wider incoming links. At
128 assumed sites, a 64 B pull per site for every request adds
6,646,530,048 B/s. A 128 B exchange per site at **153 changes/s**
(12 growth, 3 churn, 138 repair) adds 2,506,752 B/s. Reserve one
full group recheck in 900 s **on top of** 450 GB urgent repair,
seven-day replacement, 30-day audit and 20% reserve.

| Assumed sites | First sampled group fitting all resource limits | Watches/site | Open files/site | Pool GB/s | With second growth scan |
|---|---:|---:|---:|---:|---:|
| 24 | 512 volumes | 298,040 | 242,159 | 7.941 | 8.166 |
| 128 | 64 volumes | 447,060 | 363,237 | 7.886 | 8.111 |

At 128 sites, 32 volumes would need 894,120 watches against
524,288. The traffic limit alone permits up to 5,538 volumes per
group. At 64, the map plus modeled ownership state costs **1.434 TB**,
and the margin funds at most **0.095042** additional group rechecks/s.
Instead using all post-push headroom for a global 4,283,000,263,526,400 B
recheck takes at least **37,195,458 s (430.5 days)**. These are
alternative uses of the same capacity. Neither mechanism was deployed.

Independent arithmetic agreed on 40 rows × 12 group sizes. Only
32 sparse and 31 scattered prices fit the conditional resource
screens, all at 2 PB. A second scan at growth alone adds
224,540,160 B/s scattered. **Zero** cases fit with that extra
pass, with full group renewal on every change, or with the measured
646,641 ns durable step. Group choice cannot make those paths viable.

### Evidence and regression controls

The [negative controls](../crates/goals/examples/fence-faults.rs)
rejected all **33** alterations for the expected reasons. Restoring
the files reproduced the receipt. Twelve earlier receipts replayed
byte for byte. SHA-256 prefixes: runner `3e4e9fe17ea4`, trial
`69d343af9e69`, checker `1b0aca17b800`, receipt `517d21d394d6`.

Both store plans passed **231/231**, without regressions or lost
coverage. Both nine-pair concurrent gates passed; commit p99
medians were 7,425 → 7,577 and 7,654 → 7,588 µs. Neither serial
diagnostic flagged a change. The ordinary release was byte-identical
(`3c7bd05a3310`). Formatting, feature checks, strict Clippy and
**2,540 tests each in debug and release** passed, none ignored.
The 49 mandatory joint checks and the 2 PB representative floor
are unchanged.

## Cross-volume temporal columns — 2026-12-18

**The reader found the winner across two volumes without reading
the key table on either generated history. It still checked every
live owner.** [D054](research/column-order.md) reused D053's original
decisions. It split each history into two four-generation volumes,
preserving the ordered root digest and all predecessor links. The
independent checker reconstructed all 44 split files and replayed
the D053 evidence chain. These are not additional transactions.

### Same queries and records, different directory

Across 48 sweeps, **589,872** selections matched, including 242,208
negative answers. In the six distinct query sequences, 4,210 answers
came from the earlier volume and 338 carried a predecessor across
the volume boundary. With a complete time index, the older volume
was never probed for a losing candidate. All 12,289 cuts per
sequence included genesis and every partially visible prefix.

| Scattered, healthy 512 B reads | Hits | Older volume wins | Paid key reads → adaptive | Mean µs, paid → adaptive |
|---|---:|---:|---:|---:|
| Latest | 8,730 | 280 | 8,882 → 0 | 98.87 → 81.37 |
| Effective | 6,418 | 515 | 14,411 → 0 | 97.88 → 68.84 |
| Migration | 7,201 | 1,770 | 15,908 → 0 | 87.53 → 48.90 |

For scattered Effective, [D053](#cross-generation-directories--2026-12-18)
visited 38,971 segment entries and read 20,217 key sectors. D054's
prefix alone reduced that to 25,553 entries and 14,411 key reads.
Against this stronger control the adaptive path reduced requested
bytes from 10,664,448 to 3,286,016 (**69.19%**). With two different
roles missing in each volume the comparison was 14,157,312 →
6,778,880 B. The 68.84 µs adaptive mean was still **slower** than
D053's 65.15 µs single-volume fallback. These are single local runs,
not a paired latency or throughput guarantee.

The thread byte count matched requests in 47 sweeps. The sparse
healthy paid Latest sector pass recorded an extra 4,096 B. Keep
that observation; do not treat volume traffic as additional or
assume any measurement establishes flash granularity.

### Why the dictionary worked and when it did not

Each scattered segment had nine distinct key masks and four time
patterns across 72 columns, costing **824 B** including its base
entry. Sparse retained D053's 297 B exceptions. Earlier-volume
leaves used 468 B scattered and 332 B sparse, plus offsets and the
common time base. Reopening both scattered volumes with the adaptive
reader checked 36,839,752 B in 385.01 ms. The degraded open checked
22,290,760 B in 456.36 ms and left 14,548,992 pack bytes unavailable.

In the [transfer control](research/column-order.md#exact-columns-and-transfer-control)
each column kept its exact time histogram but changed its phase.
All 16 segments then required 64 time patterns. The column sizes
rose to 4,664 B scattered and 4,608 B sparse, over the 1,024 B cap.
None fit sparse exceptions either. All would pay the key-table
fallback. This is a representation test, not a measured workload.

### Resource screens and the cost still outside them

| Guarded 3+2, 2 PB, scattered Effective, full audit | Pool GB/s against 8 usable |
|---|---:|
| D053 one supplied volume, 128 sites | 8.651 |
| D054 paid key table with prefix, 128 sites | 8.430 |
| Perfect generation selection plus one paid route sector per hit, 128 sites | 8.126 |
| D054 adaptive, 128 sites | **7.882** |
| D054 adaptive, 24 sites | **7.930** |
| D054 adaptive with 4 KiB transfers, 128 sites | 9.448 |

Both histories fit all three alternative 512 B workloads at six
of ten modeled placements (24 to 128 sites) with the adaptive map.
Neither paid control nor any 4 KiB case fit at 2 PB. For scattered
Effective at 128 sites, 7,630,649,747 B/s before points plus
251,695,026 B/s for bodies leaves 117,655,227 B/s. The pool alone
allows at most 21.4687% of the observed paid route charge. One
additional guarded page per request would raise demand to 11.258 GB/s.
Isolated renewal fell from D053's 113,356,800 to 56,696,832 B;
opening the complete chain still checks both volumes.

At 2 PB the scattered adaptive map costs 1.044 TB, or 1.295 TB
with wider incoming links. At 10 PB the same estimates are 5.236
and 6.497 TB. The paid control fits the 2.048 TB allowance at
10 PB by only four whole bytes per volume; the wider estimate
requires 3.304 TB. Neither history fits at 10 PB with wider links
under either policy.

The prefix was also checked against exhaustive selection at partial
group boundaries on a 4,101-leaf fixture. The physical trial used
only two volumes per history. Extending its pre/post check of six
live holders to 228,894,480 volumes at 811,344 requests/s requires
**2,228,545,955,773,440 holder checks/s** in the healthy case.
Even the observed two-volume mean implies 55.85 seconds of serial
service per second. The traffic estimates do not fund this validation
or prove independent hardware. No case met the separate measured
646,641 ns decision step.

### Verification and regressions

Independent arithmetic matched all 40 placement rows and 480 prices,
including the extra-byte and paid-fallback boundaries. All 26
altered evidence cases failed for the intended reason and restoration
reproduced the original receipt. Eleven prior receipts replayed
byte for byte. Tests include swapped and missing volumes, partial
prefixes, ties, third keys, wide times, changed masks and distinct
omission patterns.

SHA-256 prefixes: runner `48289bcc85c9`, trial `270f8b36e9d0`,
checker `f215173cd980`, receipt `4a12058d234a`. Both store plans
passed **231/231** without lost coverage. Both nine-pair concurrent
gates passed; commit p99 medians were 7,374 → 7,294 and 7,954 →
7,910 µs. The non-gating eight-client serial comparison flagged
throughput, 799.8 → 716.9 transactions/s. In six pairs the candidate
made more durable commits and ran slower, in three the reverse.
The ordinary binaries were identical (`3c7bd05a3310`); this is not
a code effect. Formatting, feature checks, strict Clippy and **2,526
tests each in debug and release** passed, none ignored. All 49
mandatory joint checks and the evidence floor remain unchanged.

## Cross-generation directories — 2026-12-18

**Exact exceptions removed the route reads on the sparse history.
The scattered history needed the original key table.** [D053](research/directory-order.md)
tested two new Guarded histories, each spanning eight consecutive
generations in one domain. It checked 24,576 decisions and exact
retries, 3,072 feed windows, 18,432 temporal observations and
73,728 committed versions containing 34,799,616 useful bytes.
Generation boundaries did not reset the cut or predecessor chain.

### Locating the winner

Each sweep visited all 12,289 cuts, including genesis. Across
the six distinct query sequences, 43,458 of 73,734 requests hit.
13,234 winners were in a generation earlier than the cut's
generation, and 821 answers carried a predecessor in another
generation. Across directory policies, widths and omission masks
the checker verified **589,872** selections, including 242,208
negative answers. It reconstructed both canonical transcripts
and all 22 cold files independently.

| Healthy 512 B requests | Hits | Earlier winners | Calls, paid → exceptions | Mean µs, paid → exceptions |
|---|---:|---:|---:|---:|
| Sparse Latest | 8,444 | 1,129 | 17,004 → 8,444 | 59.22 → 47.82 |
| Sparse Effective | 6,274 | 1,427 | 27,592 → 6,274 | 65.10 → 47.20 |
| Sparse Migration | 6,391 | 3,174 | 21,544 → 6,391 | 47.17 → 37.38 |
| Scattered Latest | 8,730 | 1,160 | 17,612 → 17,612 | 59.15 → 61.08 |
| Scattered Effective | 6,418 | 2,136 | 26,635 → 26,635 | 64.34 → 65.15 |
| Scattered Migration | 7,201 | 4,208 | 26,851 → 26,851 | 52.48 → 53.86 |

Sparse Effective visited 41,715 segment entries. Retaining eight
exceptions per segment eliminated 21,318 key-sector calls. Thread
reads fell **77.26%**, from 14,127,104 to 3,212,288 B. With two
roles omitted the same comparison was 18,377,728 → 7,462,912 B.
All 48 sweeps matched the requested thread bytes; block layers
also include unrelated I/O. These times are individual local
passes, not sustained or paired latency evidence.

### Ownership and peak demand

The sparse volume stored 37,381,080 B at file length, including
three ordered roots and key tables. Its resident directory grew
from 1,032 to 2,376 B. The scattered volume stored 37,774,296 B;
all eight segments fell back, so both policies used 1,032 B.
At 10 PB, pricing the sparse patched directory with separate
generation owners needs 4.902 TB; grouping them needs **1.807 TB**
against 2.048 TB. That leaves 420 B per volume for anything not
yet counted. The scattered grouped estimate is 1.035 TB.

The larger verification unit is expensive. Healthy sparse
acquisition read 36,708,680 B in 379.26 ms with patches; with
two roles missing it read 22,159,688 B in 371.03 ms and left
14,548,992 pack bytes unavailable. Isolated renewal costs
112,177,152 B of modeled work, versus 14,008,320 B in D052's
single-generation Guarded 3+2 arm. Neither implies safe deletion.

| Effective-time service at 2 PB, full audit | Modeled GB/s | Budget GB/s |
|---|---:|---:|
| Sparse, paid key tables, 128 sites | 8.696 | 8 |
| Sparse, exact exceptions, 128 sites | **7.867** | 8 |
| Sparse, exact exceptions, 24 sites | **7.915** | 8 |
| Sparse, 128 sites plus one extra directory page per request | 11.320 | 8 |
| Scattered, either policy, 128 sites | 8.651 | 8 |
| Scattered, either policy, 24 sites | 8.699 | 8 |

With the conditional 512 B service, the sparse patched map fits
all three alternative access patterns at six of ten modeled
placements (24 to 128 sites). The scattered map and all 4 KiB
cases have **zero** 2 PB fits. At 10 PB the higher provision
admits nine sparse and eight scattered placements at 512 B with
patches enabled, eight each at 4 KiB. These are not simultaneous
workloads. No case fits the measured 646,641 ns decision clock.

For sparse Effective at 128 sites, meeting 200 MB/s of positive
answers requires 829,966 requests/s including misses. The spare
133,027,201 B/s funds at most 38,528 extra guarded page reads per
million requests, or four full reacquisitions per million instead.
At 24 sites that shrinks to 24,616 pages or two reacquisitions.
For scattered Effective at 128 sites, the 768,825,307 B/s of key
reads must fall to at most 118,130,617 B/s. Even a perfect
generation choice followed by one 576 B route charge per **hit**
needs 8.126 GB/s. No global lookup is included in these results.

### Evidence and regression controls

Independent arithmetic reproduced 40 placement rows and 480 access
prices, including the last affordable extra byte and next refusal
where applicable. Tests covered all one- and two-role losses on
a two-generation fixture, stale files, mixed fallback, moved keys,
out-of-range cuts, ties and reordered segments. All 26 altered
report and file cases failed for the expected reasons; restoration
reproduced the receipt. Ten earlier receipts replayed byte for byte.

SHA-256 prefixes: runner `6813e6a5718d`, trial `e86234dcc4b7`,
checker `3f57fd8e932d`, receipt `db89fc35fc6a`. Both store plans
passed **231/231** without regressions or lost coverage. Both
nine-pair concurrent gates passed on the unchanged ordinary
executable (`3c7bd05a3310`). Commit p99 medians were 7,298 → 7,334
and 8,138 → 8,292 µs. Formatting, feature checks, strict workspace
Clippy and **2,508 tests each in debug and release** passed, none
ignored. All 49 mandatory joint checks and the representative
payload floor are unchanged.

## Factored temporal routes — 2026-12-18

**Avoiding a route read crossed a conditional 2 PB resource
threshold. Counting more checks did not.** [D052](research/route-order.md)
used D051's existing 84 files and original histories. It did not
repeat generation, relax durability or grant any audit credit.

### What an ideal audit record could save

Of 3,567 Guarded effective-time hits, 520 coordinates occurred
once, 718 twice, 313 three times, 158 four times and eight five
times. Cycling that trace for 30 days with independent uniform
generation assignments at 2 PB gives about **822.28** distinct
checked value slots per generation. For 3+2 at 128 sites:

| Theoretical opportunity | Estimated record size | Mean saving ceiling |
|---|---:|---:|
| One bit per committed value | 527.37 GB | 148.714 MB/s |
| Packed 13-bit physical offsets, no overhead | 1,223.40 GB | 148.714 MB/s |
| One bit per whole value page | 75.08 GB | 0.636 MB/s |
| Perfect free record plus one complete selected key copy | 0 assumed | 161.735 MB/s |

Only 367.91 GB remained in the original resident allowance. Even
the free record leaves **8,009,002,873 B/s** against 8 billion.
Memory compression cannot make a repeated hit a new check. The
different, hypothetical three-copy rotating schedule has a lower
bound of 7.996 GB/s after balanced data loss and a minimum gap
charge. That is **not** a pass: it gifts every key copy, the record
and its maintenance. No actual reader claimed this work.

### Same files, fewer calls

The experiment reopened eight layouts both healthy and with two
roles missing. All 16 descriptions matched the independent scalar
encoding. The generated histories happened to repeat every 24
positions, or eight in Abandon. Each had 64 repetitions and
four-bit time deltas. Open and Reply used 220 B per generation,
Guarded 196 B and Abandon 148 B. Tests deliberately changed a
last-group time, key or write width and required a paid fallback.

All **606,208** selections, including 34,240 negative answers,
matched D051. Calls fell from 1,229,140 to 930,948. Across the 64
sector sweeps task reads fell from 314,659,840 to 238,322,688 B.
Across 64 page sweeps the same comparison was 2,517,278,720 to
1,906,581,504 B. Task counters matched requested bytes. Mapped
and backing device totals included other reads; neither is a
flash measurement.

| Guarded 3+2, 512 B, 4,608 requests each | Calls before → after | Mean µs before → after |
|---|---:|---:|
| Exact ID | 4,608 → 4,608 | 43.39 → 50.82 |
| Latest at cut | 9,216 → 4,608 | 59.47 → 51.45 |
| Effective time | 8,026 → 3,567 | 48.86 → 33.21 |
| Latest, two roles unavailable | 15,378 → 10,770 | 82.86 → 92.17 |
| Effective, two roles unavailable | 12,766 → 8,307 | 58.04 → 48.62 |

These are different local runs, not paired latency gates. Fewer
calls did not consistently mean lower latency. Acquisition remained
expensive: Guarded 3+2 took 59.26 ms healthy and 62.03 ms degraded.
No new procedure can load the in-memory description as proof.

### Intersection at one placement

Guarded 3+2 at 128 assumed sites required 8.171 GB/s for the old
effective-time path, including 305,101,986 B/s for key routing.
The projected path costs **7.866 GB/s**. The full 1.963 GB/s
inventory audit is still included. Estimated resident bytes fell
from 1.680 TB to 884.45 GB. One additional guarded page per
request raises demand to 10.143 GB/s. Exact ID demand did not
change. At 24 sites the projected path costs 7.914 GB/s; at 16
it still costs 8.190.

For 512 B service at 2 PB, 54 of 84 shape/placement combinations
fit the resource and resident screens for each access pattern.
The original separate-audit control had 28 for Latest and
Effective, 40 for Exact and Repeat. Requiring one placement
to fit **all** alternative shapes and access patterns left **12
of 21**: 2+2 or 3+2 with at least 24 sites in the tested grid.

| Equal share of compact inventory and traffic needed | 24 sites | 128 sites |
|---|---:|---:|
| Guarded 3+2, effective time | 71.7050% | 55.9610% |
| All alternatives, 3+2 | 81.1975% | 81.1975% |
| All alternatives, 2+2 | 76.9316% | 69.0596% |

The all-shapes 3+2 threshold comes from the Abandon map, not
Guarded bandwidth. These are sensitivity thresholds, **not**
observed frequencies in representative data. At 10 PB even the
smallest map needs 3.108 TB against 2.048 TB. No 4 KiB placement
passed the 2 PB resource screens.

### Durable decision and regressions

The [ordering screen](research/route-order.md#durable-ordering)
reconstructed ten windows. Each later Guarded window has 9,440
useful B, **20,480 B per voter** and a 75,520 ns budget. At
10 Gbit/s the single record takes at least 16,384 ns to serialize.
Assume 32 µs per protected step: the single-step alternative
leaves 27,136 ns, but both the split write and staging followed
by a 64 B mark already miss. At 25 Gbit/s the latter leaves just
4,945 ns. These residuals must pay for the rest of the protocol.
The measured 646,641 ns step rules out **every** joint result.

Independent arithmetic agreed on all 168 rows, 1,344 prices,
mixture boundaries, ten ordering windows and distinct coverage
for all 16 shape/code/size combinations. All 25 re-pinned
negative cases failed for the expected reason and restoration
reproduced the receipt. Nine prior receipts replayed byte for byte.
SHA-256 prefixes: runner `49e4db7e28ec`, report `37e708b25625`,
checker `9cf4d0993c05`, receipt `6305e65e806e`.

Both **231/231** store plans and both nine-pair concurrent
performance gates passed. The ordinary release remained identical
to D051 (`3c7bd05a3310`). Commit p99 medians were 7,471 → 7,337
and 8,363 → 7,803 µs. The eight-client throughput comparison
labelled an improvement between identical binaries; the median
paired change was −4.35 transactions/s. Do not infer a code gain.
Formatting, feature builds, strict workspace Clippy and **2,497
tests each in debug and release** passed, none ignored. All 49
mandatory checks and the representative evidence floor are unchanged.

## Sector reads and audit lifetime — 2026-12-18

**A smaller transfer helped. Keeping the checked bytes long enough
to reuse them was the limiting assumption.** [D051](research/sector-order.md)
reused D050's four generated histories without repeating publication.
The verifier reconstructed all 84 new files and rechecked the prior
13,288. Across two code widths, two transfer sizes, healthy and
two-omission reads and four access patterns, **606,208** selections
returned 571,968 documents and 34,240 negative answers. The scalar
oracle agreed on every answer sequence, slot charge and audit debt.

### What reached the storage stack

Both the mapped device and its backing partition reported 512 B
logical, physical and minimum I/O sizes. The files reported 512 B
memory, offset and read alignment. The following totals cover the
foreground sweeps only, not acquisition or finishing verification.

| Width | Read calls | Requested and thread `read_bytes` | Mapped B | Backing partition B |
|---|---:|---:|---:|---:|
| 512 B | 614,570 | 314,659,840 | 343,421,952 | 343,421,952 |
| 4 KiB | 614,570 | 2,517,278,720 | 2,538,917,888 | 2,538,934,272 |

Task bytes matched requested bytes in all 128 sweeps. Both block
layers matched exactly in 50 of 64 sector and 45 of 64 page sweeps.
Retain the excess traffic in the other observations. One separate
scrub interval also had 12,288 extra task bytes. These are not
flash counters. An eightfold decrease in submitted bytes did not
make the same number of calls eight times faster.

On Guarded 3+2, the new representation retained 4,660,347 B at file
length versus 4,590,990 B for D050 Slack. It included all 5,248
values, 34,744 B of controls, three 36,864 B key tables and three
1,065 B roots. Healthy acquisition read 4,584,489 B in 44.01 ms;
with roles 0 and 1 missing it read 2,765,865 B in 55.06 ms.

| Healthy Guarded requests (4,608 each) | 512 B calls | 512 B mean µs | 4 KiB mean µs | Distinct directly checked slots at 512 B |
|---|---:|---:|---:|---:|
| Supplied version ID | 4,608 | 43.39 | 52.91 | 4,608 |
| Latest by key and cut | 9,216 | 59.47 | 76.71 | 4,608 |
| Effective time, including misses | 8,026 | 48.86 | 62.68 | 1,717 |
| Repeat first ID | 4,608 | 35.14 | 44.12 | 1 |

Latest read 4,718,592 B instead of 37,748,736 B. With two roles
omitted it required 15,378 calls, credited only 1,527 slots and
left 1,818,624 B explicitly unavailable. Effective read 4,459 key
routes for 3,567 hits. These are single local passes, not p99 or
sustained throughput. Even the healthy Latest mean implies 25.20
seconds of serial work per second at 423,729 hits/s.

### What fits at 2 PB

Guarded 3+2, **128 assumed independent sites**, 8 GB/s usable,
with all original repair reservations. The final column gives
the most favorable expected demand allowed by the [dispersion
bound](research/sector-order.md#dispersed-arrivals), not a measured
workload. It gives away all extra scrub request cost.

| Read price in GB/s | Separate audit | Complete generation sweeps | Independent generation arrivals, at least |
|---|---:|---:|---:|
| Exact, 512 B | 7.866 | 7.656 | 7.838 |
| Latest, 512 B | 8.110 | **7.900** | **8.082** |
| Effective, 512 B | 8.171 | 8.076 | 8.143 |
| Latest, 4 KiB | 11.194 | 11.026 | 11.167 |

For Latest at 512 B, non-point work costs 7,613,940,831 B/s.
The body adds 251,695,026 and the key route 244,067,904. The
generation-local case shares 213,559,415 B/s and pays 3,801,791
for the remaining scrub requests. It needs at least 53.1495% of
that credit for the pool alone. At 24 sites it needs 81.2294%;
at 16 sites even the full credit leaves 8.248 GB/s.

The optimistic reader map costs 1,680,085,483,200 B for 915,577,920
generations. That leaves 367,914,516,800 B for outstanding checked
values. Even allowing an oracle to schedule each close, independent
uniform arrivals can save at most **27,580,034 B/s** in expectation
against a gap of 109,703,761 B/s before extra scrub calls. All 12
apparent Guarded Latest fits disappear. Reading another root page
per request costs 9.663 GB/s even with generation-local reuse at
128 sites. Reacquiring every generation once would require 4.266 PB
of guarded reads. One isolated renewal costs 14,008,320 B.

| 512 B cases at 2 PB, 84 per row | Separate, traffic only | Shared, traffic only | Shared with reader map | Not ruled out by dispersion and map |
|---|---:|---:|---:|---:|
| Exact | 54 | 56 | 42 | 40 |
| Latest | 42 | 54 | 40 | 28 |
| Effective | 41 | 42 | 28 | 28 |
| Repeat | 54 | 54 | 40 | 40 |

No 4 KiB case fit at 2 PB. At 10 PB no whole reader map fit the
fixed allowance. None passed with the measured 646,641 ns decision
step. The hot clock alone is 8.56 times the Guarded allowance.
These are conditional screens, not independent-site hardware,
representative evidence or multi-PB qualification.

### Checks and provenance

Independent arithmetic matched all 168 placement rows and 1,344
access prices, including the neighboring credit thresholds, recovery,
memory, root lookup, reacquisition and the dispersed bound. The
fault exercise rejected 25 re-pinned field changes and five file
faults and recovered the clean receipt. Engine tests also exercised
every small-fixture survivor mask, changed files, altered tags,
out-of-range requests and re-sealed false visibility and absence.

SHA-256 prefixes: runner `701d3fda10bd`, report `1e2829a8c44c`,
checker `99f09ae5a704`, receipt `abe897a6e3bc`. Eight older receipts
replayed byte for byte. Both store plans passed **231/231** without
regressions or lost coverage. The ordinary release stayed identical
to D050 (`3c7bd05a3310`). Both unchanged nine-pair concurrent gates
passed. Commit p99 medians were 7,308 → 7,721 µs and 7,909 → 8,330 µs.
The non-gating eight-client serial diagnostic again flagged throughput,
732.0 → 667.8 transactions/s. In seven pairs the candidate used
more durable commits and ran slower; the other two showed the reverse.
Order alternated. This is not evidence of a code effect between
identical executables. Formatting, feature checks, strict Clippy
and **2,483 tests each in debug and release** passed, none ignored.
The 49 mandatory joint checks and payload threshold did not change.

## Compact value generations — 2026-12-18

**Direct reads saved pages. Bulk export changed which modeled
workloads fit.** The [study](research/value-order.md) verified
5,120 decisions and exact retries, 640 feed windows and 4,608
temporal observations on four continuing generated histories.
The histories contained 18,944 committed versions, 8,941,568 B
of application text. Guarded also retained 128 conflicts, 128
uniqueness refusals and 128 read-only decisions. Each later
cohort overwrote earlier keys, including late event times and ties.

### Larger verification units versus smaller reads

The 72 arms wrote 1,752 generations. The checker compared 13,288
physical files, including the canonical source rows, three copies
of each root, coded packs and separate damaged/repaired pairs.
The table uses **64 cohorts per generation, 3+2**. Counts are
4 KiB file-page requests, not independent physical I/Os. Retained
bytes include parity and all roots at file length.

| Shape and layout | Retained B | Whole input values | Direct | Eight together | Direct with two omitted |
|---|---:|---:|---:|---:|---:|
| Open Dense | 5,303,630 | 8,928 | 6,840 | 1,464 | 15,960 |
| Open Aligned | 5,722,830 | 6,144 | 6,144 | 768 | 14,336 |
| Open Slack | 5,366,510 | 6,144 | 6,144 | 768 | 14,336 |
| Guarded Dense | 4,549,070 | 6,716 | 5,131 | 1,142 | 11,969 |
| Guarded Aligned | 4,905,390 | 6,080 | 4,608 | 1,088 | 10,770 |
| Guarded Slack | 4,590,990 | 6,080 | 4,608 | 1,088 | 10,770 |

On Open, reading the other three values of a transaction cost
no extra pages with eight slots per page. On Guarded, rejected
inputs shifted the successful writes. Slack avoided 1,472 of
6,080 accesses, retaining all 5,248 original values for 4,608
committed answers. It shared 656 unique page checks and paid
for the 439 others. Repeating one hot value 4,608 times covered
**one** page. With two holders missing, checking 657 surviving
pages still left 438 missing, not zero.

For Open Slack 3+2, grouping 64 cohorts instead of one reduced
total serial file installation from 1,365.11 to 25.88 ms in this
single run. Rechecking one repaired pack grew from 16,384 B to
1,048,576 B. All 72 private repairs used XFS reflinks. The
294,912 B of page patches required 29,245,440 B of replacement
checks. No timing comparison here establishes sustained throughput.

### Full verification as a bulk read

The separate scan reproduced the original versions in **3,504**
healthy and degraded passes. In Guarded Dense, 64 cohorts and
3+2, the healthy pass checked 1,085 pages in 35.82 ms. The
degraded pass checked 651, recovered the same answers and left
434 pages unavailable. At least 92 such complete healthy passes/s
would be needed for 200 MB/s of useful answers. At this observed
time they occupy 3.30 seconds of service per second. This is not
a one-worker solution or evidence for independent parallel paths.

At **2 PB**, 16 independent sites, Guarded Dense 3+2, 64 cohorts:

| Modeled charges | Pool GB/s against 8 usable |
|---|---:|
| No point demand | 7.777 |
| Routed groups of eight, with point verification sharing | 9.005 |
| Fresh full export with separate physical audit | 8.197 |
| Same export sharing freshly checked pages | **7.839** |
| Same shared acquisition then fetch grouped values again | 8.386 |

Returning all 4,608 versions consumed 419,843,840 B/s and could
offset 357,754,880 B/s of scheduled checks under the [disjoint
scan assumptions](research/value-order.md#cold-scan-control).
At **1,288** wanted versions per generation the model had just
590,600 B/s of pool headroom; 1,287 missed by 84,280 B/s.
Both preserve urgent recovery. At 128 sites the lowest modeled
Guarded threshold was 977 versions, **not** a single random hit.

### Architecture screen

There were 756 placement, layout and workload combinations at
each size. At 2 PB no isolated direct case met even the shared
pool with free routes under the measured sweep pattern. The
best Open price was 8.531 GB/s; Guarded needed 9.155. Even
perfectly spreading the requests left Guarded at 8.464. The
best routed Open mix needed at least 98.0037% of hits already
grouped by eight for its pool alone. No complete resident reader
fit the 2.048 TB map budget. At 16 sites the 64-cohort Guarded
Dense 3+2 stamp estimate fell to 403 GB, but a single set of
rounded manifests would need 33.75 TB and the resident version
fields another 189.85 TB.

| Resource fits, not service qualification | 2 PB | 10 PB |
|---|---:|---:|
| Routed groups of eight, traffic only | 64 | 609 |
| Same, requiring the stamp allowance | 50 | 157 |
| Whole generation, audit separate | 278 | 610 |
| Whole generation, eligible checks shared | 413 | 612 |
| Same shared pass then refetch values | 299 | 610 |
| Combined with measured D048 decision clock | **0** | **0** |

Only the assumed 32 µs decision would retain the indicated scan
fits. The counts describe different workloads. A free selector
cannot create a bulk request, an independently protected device,
or additional failure domains. No synthetic promotion follows.

### Negative controls and regression checks

Independent arithmetic matched all 1,512 pricing rows, including
scan thresholds and their adjacent refusals. The [fault checker](../crates/goals/examples/value-faults.rs)
rejected 28 re-pinned report and scan changes plus seven physical
file or alias faults and reproduced the restored receipt. Tests
covered stale selections, incorrect intervals, non-publishing
outcomes, cross-generation links, every survivor mask on a small
fixture and a same-inode change during verification. After tightening
malformed-row checks, a fresh scan on the retained files reproduced
all non-timing observations. Seven earlier receipts replayed byte
for byte.

SHA-256 prefixes: value runner `d68d12f3519f`, trial `5b2d1a6628fd`,
scan runner `a3e2905b1f83`, scan `2156d113f19f`, checker
`3a62e0e8a360`, receipt `b084d4de3765`. Both **231/231** store
plans passed without regressions or lost coverage. The ordinary
release remained byte-identical to D049 (`3c7bd05a3310`). Both
nine-pair concurrent gates passed: commit p99 7,159 → 7,253 µs
and 7,791 → 7,474 µs at four and eight clients. The non-gating
eight-client serial diagnostic flagged throughput, 724.5 → 653.1
transactions/s; the second execution used more durable commits
in eight of nine pairs (medians 94 → 107). Keep that observation,
not a causal claim about identical binaries. Formatting, feature
checks, Clippy and **2,463 tests each in debug and release** passed,
none ignored. The 49 mandatory joint checks are unchanged.

## Protected archive mounts — 2026-12-17

The [mount study](research/mount-order.md) checked every subset of
three through six holders on four generated histories. Of **480**
cases, 224 had sufficient coverage for both readers and 256 refused
both. All 136 two-loss cases succeeded. The readers checked 9,408
prefix feeds, 2,765,952 point answers (779,520 hits) and 8,960
exact retries and changed-input refusals. Every selected answer
agreed with independent replay of the D048 source. This is one
filesystem, not a measured site failure.

### Reader and owner restarts are different

In Open each new reader used **4,096 B** at mount instead of
opening three original directories totaling 12,288 B. This saving
is per already selected archive, **after** holder checks. The table
includes three root copies in storage and one in the minimum owner
read. Times are medians across eligible masks, not cold-device
latencies. The point column gives the highest physical page count
over all two-loss pairs for the same 2,400 hits.

| Data + redundancy | Stored B | Minimum owner check B | Median owner check µs | Median reader mount µs | Worst point pages |
|---|---:|---:|---:|---:|---:|
| Three copies | 233,472 | 77,824 | 116.48 | 28.66 | 3,568 |
| 2 + 2 | 159,744 | 77,824 | 90.90 | 30.36 | 7,136 |
| 3 + 2 | 135,168 | 77,824 | 96.59 | 37.90 | 8,976 |
| 4 + 2 | 135,168 | 86,016 | 106.82 | 37.91 | 9,328 |

The fourth data role did not reduce Open's storage because the last
stripe was padded. Healthy retrieval already consumed 3,568 pages
for 2,400 hits. Across all sweeps, readers requested 2,117,280 pages
including feeds, retries and full audits. The owner checks read
26,275,840 B; the readers separately loaded 1,835,008 B of roots.
These counts do not establish network traffic or disk cache misses.

The Open 3+2 installer spent 35.86 ms creating and syncing eight
files. At the planning rate, 100 MB/s divided by 45,312 B implies
about 2,207 such archives/s or 17,655 new files/s. An unchanged
serial installer cannot sustain that work. This is one observation
per layout, not evidence that parallel installers have independent
I/O paths.

An abort with two of four role files present left a valid selection.
After an earlier page was damaged, the next process could not claim
the old owner's verification. Only restoring the bytes and freshly
checking the pack permitted reads. Other tests refused changed
epochs, aliased files, lost or replaced packs and an incompatible
later selection. A separately protected 16-position prefix remained
readable without the next eight. It provided no later retry, no
later feed and no election evidence.

### Whole-history cost of per-archive evidence

At 2 PB, Open's density implies **44.14 billion** archives. One
copy of their roots alone is 180.79 TB. Even an optimistic 88 B
per independently tracked pack needs 3.88 TB for one live copy
per archive or 11.65 TB for three data roles. Rechecking just a
minimum 3+2 basis for every archive would occupy the entire usable
8 GB/s for at least **429,379 seconds**. If instead a 2.048 TB
handle budget serves independent uniform 472 B hits, that layout
requires 28.33 GB/s for data and reacquisition at 200 MB/s useful,
even with free routing and no competition. These are planning bounds
for this custody unit, not requirements on every representation.

### The recovery burst changes the answer

The [placement grid](research/mount-order.md#price-a-complete-placement)
has 43 choices per shape, point rate and size. All 42 shared
assignments survived two independent role losses in the model.
Grouping their slots into four sites instead left at least one
unavailable support in **40/42** assignments under some pair of
site losses. For eight slots with two per site, losing two sites
leaves 4/56 unavailable triple supports, 17/70 for 2+2, 28/56 for
3+2 and 22/28 for 4+2. These fractions are not outage probabilities.

At 2 PB the weekly rebuild calculation alone found seven Open
and seven Reply resource fits with the 4 KiB point denominator.
Their targets restored just 113–201 MB/s. Charging the 500 MB/s
first-unit reservation removed **all 14**. For Open with 3+2
over 128 independent sites, the resulting pool demand rose from
7.339 to **9.206 GB/s** against 8 usable. Repair alone required
1.368 GB/s of ingress and 0.973 GB/s of target I/O. More sites
reduced link load, not the first-unit obligation.

Minimum 2 PB shared pool demand in GB/s over all placements, with
other work fixed. Each column takes its own minimum. The ideal
uses free point routing and one data page before the loss factor.

| Shape | 4 KiB denominator | 472 B hits | Ideal 472 B | No point work |
|---|---:|---:|---:|---:|
| Open | 9.206 | 17.835 | 9.900 | 8.082 |
| Guarded | 10.218 | 18.969 | 10.924 | 9.079 |
| Reply | 9.206 | 17.835 | 9.900 | 8.082 |
| Abandon | 9.760 | 18.321 | 10.463 | 8.645 |

For Guarded, subtract the entire 30-day audit from each placement's
free-route 472 B price **before** taking the minimum: 8.466 GB/s.
Do the same with the ideal single-page price: 7.502 GB/s. Neither
discount is a proposed waiver. Even the former double discount
does not fund the measured read footprint.

With the peak reservation, **0/344** resource cases fit at 2 PB and
**156/344** at 10 PB (96 with the 4 KiB denominator and 60 at
472 B). Provision grows with PB in this model. All 156 survive an
assumed 32 µs decision but none pays even the fastest D048 device
step of 646,641 ns. The three-local-copy control never fit. No
learned choice among the measured paths can recover a joint fit.

### Independent checks and regressions

An independent calculation matched the six resource charges and
provision multipliers on all 688 rows. All weekly-only values
reproduced the original comparison. The checker verified 120 physical
files, 16 read-cost rows and 42 deployment maps. The [fault example](../crates/goals/examples/mount-faults.rs)
rejected 24 altered report cases and ten altered or aliased files,
then reproduced the receipt. SHA-256 prefixes: source `a138380bef1d`,
runner `d588876b40d1`, report `0e3be7e7a5cb`, checker `fb1a07df6366`,
receipt `e817a2d3d86e`. Six earlier receipts replayed byte for byte.

The ordinary executable remained byte-identical (`3c7bd05a3310`).
Both **231/231** store plans passed with no lost coverage or
regressions. The unchanged nine-pair gates passed: concurrent
commit p99 7,268 → 7,417 µs and 7,802 → 7,609 µs at four and
eight clients. Formatting, feature builds, Clippy and **2,444 tests
each in debug and release** passed, none ignored. All 49 mandatory
multi-PB checks are unchanged.

## Indexed outcome files — 2026-12-17

**One representation worked for these reads. Neither write schedule
met the budget.** The [file study](research/file-order.md) reused the
four checked D047 inline histories. It added no transactions to them.
The log and fused run were physically equivalent once the log got
the same direct directory. The split control placed the very same
bytes in two dependent steps.

### Device prerequisite

Two prewritten files on the same local XFS filesystem. Median ns over
16 repetitions of **three Open windows**, 45,312 useful B, total budget
**362,496 ns**. Service sums the slower member call at each barrier.
Cut-only is the optimistic service if earlier body writes were free.
Elapsed also counts dispatch and waiting for both replies.

| Mode | Layout | Service | Cut only | Elapsed |
|---|---|---:|---:|---:|
| Buffered + data sync | Joint | 3,064,172 | 3,064,172 | 3,127,380 |
| Buffered + data sync | Split | 5,728,293 | 2,760,136 | 5,863,094 |
| Direct synchronized | Joint | 9,058,754 | 9,058,754 | 9,147,006 |
| Direct synchronized | Split | 17,587,264 | 8,667,815 | 17,702,843 |

Both file calls overlapped in 960/960 barriers. Across shapes and
I/O modes Split won **116/128** cut-only comparisons and **0/128**
on total service or elapsed time. Direct I/O did not beat buffered
service for either layout. Even cut-only fit **0/640 windows** and
**0/256 histories**. The fastest individual paired directory step
was 646,641 ns, **5.35×** its 120,832 ns budget. This excludes log
construction, agreement, network flights and majority application.
It rules out these local serialized operations, not fast protected
media elsewhere or a different failure graph.

### What moved to the reader

The checker replayed the original evidence and reconstructed
**912 physical files**: 512 measured, four donors and 396 incident
images. Across the 512 readers it checked 10,752 feed prefixes,
3,161,088 point results including 890,880 hits, and 10,240 retries
and changed-request refusals. Timings here are warm diagnostics.

| Shape | Two indexed files B | D047 inline ledger + serving growth B | Directory B per file | Mean transcript B per point hit |
|---|---:|---:|---:|---:|
| Open | 147,456 | 634,427 | 12,288 | 2,340 |
| Guarded | 131,072 | 492,713 | 12,288 | 2,340 |
| Reply | 147,456 | 634,686 | 12,288 | 2,347 |
| Abandon | 49,152 | 203,753 | 4,096 | 2,339 |

The comparison is **not** a 77% whole-system saving. The new files
do not implement the full quorum ledger, serving indexes or retention
policy. In Open, the per-member median directory open took 73,514 ns
and the separate complete file check 43,487 ns. A miss needed no
transcript after directory load. A 472 B hit verified the entire
input. Retaining this encoding at the 125 MB/s planning rate would
require 203.4 MB/s per member in Open and 241.1 MB/s in Guarded,
before renewal, repair or any additional index. Reading every
directory at startup is not a multi-PB plan.

### Coverage, not just routing

Across 198 offline loss cases, 54 repaired exactly (851,968 B
transferred) and 144 refused before writing. With zero pending,
30/66 recovered. With one or eight pending only 12/66 recovered
in each case. A missing last group with the same eight pending
costs eight, not sixteen. A missing earlier group plus even **one**
new uncertain position costs nine. In Reply, two earlier records
totaling **49,152 B** must already be available when the last eight
are unresolved. A later transaction's copy of one earlier value
does not restore that earlier history.

Engine tests also enumerated 64 possible old/new 4 KiB page masks
at each of three six-page windows. In each, 31 mixed images had
an intact directory and incomplete body. None passed full coverage.
This tests data states, not observed power failures.

The [fault example](../crates/goals/examples/file-faults.rs) rejected
30 report mutations and eight file or alias changes and reproduced
the original receipt on restoration. Independent arithmetic matched
all 16 rows' service, cut-only and elapsed medians, minimum cut time
and cut-only fits. SHA-256 prefixes: source `3fbf59991081`, runner
`09737ea60451`, report `a138380bef1d`, checker `fece2ad51c11`,
receipt `2ff359c89d61`. Five older ordering receipts replayed byte
for byte.

Both **231/231** store plans passed without lost coverage or
regressions. On identical ordinary binaries (`3c7bd05a3310`), the
unchanged nine-pair concurrent gates passed: commit p99 7,264 →
7,332 µs and 7,646 → 7,676 µs for four and eight clients. Formatting,
minimal and feature checks, Clippy and **2,426 tests each in debug
and release** passed, none ignored. All 49 joint checks remain
mandatory. No generated outcome qualifies any of them.

## Preinstalled waves — 2026-12-17

### Overlap worked, but the inline control still finished first

The [wave study](research/wave-order.md) verified 200 generated
histories, **4,000 decisions**, exact retries on both sides of
reopen, 4,200 prefix feeds and views on each pass, 500 immediate
follow pages and 11,660 peer exchanges. All five paths agreed on
each logical history. No successor voted before its predecessor's
majority application. The 1,000 acceptance-frame checks rehashed
17,253,417 B. Across the two active voters the checker counted
480 folded proofs, 520 explicit seals, 1,080 catalog commits and
2,160 owner commits, including 80 discarded installations.

**Open:** three already supplied windows, 45,312 useful B. Times in
ms are medians of ten histories. Application is the sum of three
learning rounds; first and last ACK are cumulative from dispatch.
Rates divide total useful bytes by total time through drain.

| Path | First ACK | Last ACK | Application | Drain | Useful B/s |
|---|---:|---:|---:|---:|---:|
| InlineSeal | 4.065 | 62.093 | 0.285 | 76.503 | 597,665 |
| Single | 42.922 | 150.235 | 33.168 | 154.523 | 292,473 |
| Ahead | 55.128 | 120.440 | 43.378 | 124.675 | 363,346 |
| SingleDrain | 34.454 | 117.133 | 0.873 | 151.522 | 297,424 |
| AheadDrain | 41.071 | 102.101 | 0.784 | 136.856 | 332,889 |

The private worker prepared released successors during the earlier
release on **160/160** eligible voter intervals across Open and
Guarded. In Open, Ahead overlapped 47.97 ms and cut median drain by
19.3% against Single. Delaying closes reduced median application
from 43.38 to 0.78 ms, but AheadDrain paid 33.24 ms at final flush
versus 2.87 ms for Ahead. It beat Ahead on last ACK in 10/10 pairs
and on drain in only 1/10. None of the four private paths beat
InlineSeal on first ACK, last ACK or drain in **160** comparisons.

| Median drain, ms | InlineSeal | Single | Ahead | SingleDrain | AheadDrain |
|---|---:|---:|---:|---:|---:|
| Guarded | 80.478 | 159.517 | 130.198 | 153.992 | 140.291 |
| Reply | 81.350 | 160.699 | 159.424 | 156.916 | 158.074 |
| Abandon | 26.808 | 51.988 | 116.499 | 50.064 | 122.436 |

In Reply neither nominal lookahead path could start a successor
early. The two late input groups alone took at least 3.63 ms including
quorum reads. In Abandon, Ahead spent a median 66.23 ms of worker
time on unused windows. Only 15,104 B counted. Serving frame growth
including owner fragments rose from 166,260 to 244,415 B versus
Single. Unreleased updates never appeared in the recovered feed.

### What the clones and proof folding cost

Across both voters, Open reduced median ledger growth from
113,210 B inline to 111,537 B with Ahead. Proof folding moved
work into the following acceptance. Both paths grew serving frames
by 521,217 B. Ahead also forked 5,636,096 source bytes per history
and retained eight catalog files instead of two. The source byte
count is not the number of bytes copied physically.

All **880** private forks used reflinks. A separate [closed-file
check](research/wave-order.md#reproduce) matched 1,280 files,
including 400 serving files, to the two active members' inventories.
Per-history median mapped data bytes on this XFS volume:

| Case | Mapped counting every file | Distinct blocks × 4,096 | Distinct bytes outside serving files |
|---|---:|---:|---:|
| Open, InlineSeal | 925,696 | 925,696 | 0 |
| Open, Ahead | 4,612,096 | 3,252,224 | 1,851,392 |
| Guarded, Ahead | 4,521,984 | 3,096,576 | 1,720,320 |
| Abandon, Single | 2,514,944 | 2,473,984 | 2,072,576 |
| Abandon, Ahead | 4,620,288 | 3,268,608 | 2,867,200 |

In Open, sharing eliminated 1,359,872 B of double counting. The
private catalogs still occupied **3.51×** as many distinct data
blocks as inline. This is a local footprint after close, not an
estimate of storage at multiple PB or an independent failure domain.

### Absolute screen

Each minimum ranges independently over all paths and repetitions.
All values are ns per **history**, not per transaction. Give away
exclusive ledger time inside release, or keep only the slower ledger
call per vote, or give away decisions and keep only installation.
The last column also preserves late caller time and single-offer
barriers. See [cost definitions](research/wave-order.md#read-the-costs).

| Shape | Budget | Free ledger | Ledger only | Install only | Offer floor |
|---|---:|---:|---:|---:|---:|
| Open | 362,496 | 1,866,958 | 11,778,102 | 47,914,782 | 48,020,156 |
| Guarded | 271,872 | 1,830,210 | 12,684,920 | 47,135,372 | 48,006,475 |
| Reply | 362,496 | 1,883,522 | 12,059,768 | 46,097,420 | 51,347,939 |
| Abandon | 120,832 | 576,685 | 2,034,908 | 16,255,842 | 16,255,842 |

**Zero of 200** fit under any screen. The closest installation
was 127.17× its budget. Even a free selector has no qualifying
choice. As a planning calculation, replaying Open's inline median
growth at 125 MB/s useful would require about **312 MB/s of ledger
and 1,438 MB/s of serving frames** across the two members, before
physical amplification, renewal or repair. For 15,104 B per window
that also requires about 8,276 ordered and applied windows/s. This
is not a measurement of available hardware or a bound on other
representations.

### Failures and regressions

Five child-process aborts covered private readiness, first ACK
with a prepared successor, second acceptance, second ACK and final
proof flush. Delete voter 1 before recovery. Only the expected
prefix survived, the last unresolved run never exceeded eight,
and fresh work survived another election. Separately, a lagging
third voter could not cover eight missed positions **plus** eight
pending ones. That election refused service. The timing runs with
member 2 absent are not one-more-failure availability tests.

A mixed-history test exposed a stale file binding after recovery
replayed four ordinary positions over a selected catalog. The
next read returned `Corrupt`. Refreshing the binding after actual
replay fixed the read, retries and subsequent wave. Tests also
covered same-size modification after voting, replacing a private
file, missing selected state, offline voter replacement, branch
isolation, erasure, stale handles and retirement limits.

The final measured runner was `2c5a40babd05`, report `3fbf59991081`,
checker `1bb9cfc4a77e`, receipt `7b04584aaf38`, block report
`841fa3570989` (SHA-256 prefixes). A separate calculation matched
all 20 price rows and 32 pair rows. The fault checker rejected
**38 report and 32 trace changes** with fresh digests and reproduced
the receipt after restoration. All four older ordering receipts
replayed byte for byte. The 49 mandatory joint checks are unchanged.

The ordinary binary was byte-identical to D046 (`3c7bd05a3310`).
Both **231/231** store plans passed with no regressions or lost
coverage. Both nine-pair concurrent gates passed: four-client
commit p99 7,267 → 7,277 µs and eight-client 8,399 → 7,628 µs.
The non-gating four-client serial point p95 **did flag a regression**:
2,259 → 3,508 µs by separate medians, despite a paired median
change of −116 µs and six of nine lower candidate values. Retain
that discrepancy, not a speed claim about identical executables.
Formatting, feature checks, minimal and all-feature workspace
Clippy and **2,407 tests each in debug and release** passed, none
ignored.

## Verified cut publication — 2026-12-17

### Faster activation, not a faster service in every workload

The [cut study](research/cut-order.md) verified **2,000** target
decisions and retries in 250 generated local samples. The checker
replayed 2,600 peer exchanges, 2,350 feed prefixes before and after
reopen and 1,100 subscriber pages. The four linked arms agreed on
their entire head chain and serving frame growth. The original Delta
control agreed on every logical outcome and feed, using its own chain.

Eight blind transactions × four writes × 472 B = **15,104 useful B**.
Medians of ten runs except the byte rate, which uses total useful
bytes divided by total time through installation. Application spans
the first learning call through the last reply. ACK includes preparation.

| Arm | Prep ms | Order ms | Application µs | ACK ms | Through drain ms | Useful B/s |
|---|---:|---:|---:|---:|---:|---:|
| Delta | 0.398 | 3.927 | 479.6 | 4.324 | 27.393 | 551,488 |
| Inline | 0.473 | 3.988 | 499.1 | 4.467 | 27.347 | 554,490 |
| InlineSeal | 0.459 | 3.534 | 100.7 | 3.993 | 26.630 | 558,345 |
| Reference | 3.550 | 8.908 | 636.4 | 12.259 | 32.669 | 458,446 |
| ReferenceSeal | 3.499 | 8.790 | 135.8 | 11.534 | 31.919 | 468,966 |

Across five workloads both witnessed arms beat their corresponding
resolving controls on application in **50/50** pairs each, including
all 25 when the witnessed arm ran first. InlineSeal beat Inline on
26/50 start-to-ACK and 24/50 drained times. Against Delta, those
counts were 28/50 and 26/50. A faster application is not evidence
of a sustained throughput improvement.

The four linked arms sent **6,322 B** in the final two rounds for
both 32 and 472 B per blind write. Delta sent 20,533 and 62,773 B.
For the large blind case total framed traffic was 64,923 B for
InlineSeal versus 120,593 B for Delta. Earlier transfer is charged.
The following stored frame bytes are summed across both live voters:

| Large blind writes | Early deposit | Acceptance | Through proof flush | Serving frames | Bytes rehashed by witnesses |
|---|---:|---:|---:|---:|---:|
| Inline | 0 | 34,822 | 37,459 | 166,396 | 0 |
| InlineSeal | 0 | 34,822 | 37,459 | 166,396 | 34,822 |
| Reference | 33,807 | 4,193 | 40,637 | 166,396 | 67,614 |
| ReferenceSeal | 33,807 | 4,193 | 40,637 | 166,396 | 105,614 |

The last column excludes normal decoding and hashing during capture.
It is not physical disk I/O. Across the trial the witnesses freshly
checked **700 frames / 8,400,940 B**. The controls resolved 2,400
target commands at application; the two witnessed arms resolved none
there. Every restart still used ordinary durable evidence.

ReferenceSeal's acceptance was **88.0% smaller** than InlineSeal's
in the large blind case. With the wide range and rival it even cut
median final ordering from 10.100 to 3.461 ms, but start-to-ACK rose
from 33.677 to 38.017 ms. It won **0/50** ACK and **4/50** drained
comparisons against InlineSeal.

### What the local schedule cannot pay

Each column of minima below ranges independently over all five arms.
The first sensitivity removes exclusive ledger time, including witness
capture inside the commit call. The second removes the entire voting
and application rounds, retaining only the time before, between and
after them. Neither grants the preliminary work an ACK.

| Workload | Budget ns | Minimum without exclusive commit ns | Minimum outside both rounds ns |
|---|---:|---:|---:|
| Small blind | 8,192 | 887,672 | 146,536 |
| Large blind | 120,832 | 1,888,518 | 157,903 |
| Mixed predicates and rival | 75,520 | 1,392,131 | 158,075 |
| Wide range | 120,832 | 1,929,722 | 153,657 |
| Wide range and rival | 60,416 | 1,474,679 | 165,946 |

All 500 draft builds overlapped their commit. Activation alone fit
17/50 InlineSeal and 6/50 ReferenceSeal budgets. **No full order**
fit, even under either sensitivity. An independent trace calculation
matched all 25 rows for wire, frame rehash bytes, application, order,
ACK, drain and both minima. This is one host, not an independent-site
measurement or an impossibility proof for other schedules.

### Fault and regression checks

Twelve child-process aborts crossed all four linked modes with three
boundaries: after preparation, after acceptance, and after ACK before
flush. Delete voter 1 before election. Preparation exposed no new
positions; the durable deposits survived where required. Acceptance
and ACK recovered the same mixed outcomes and feed. Tests also covered
a single surviving acceptance paired with a voter without the offer,
private ranking and old cuts, policy and term changes, overlapping
deposits, changed ledger entries, damaged frames, missing indexes and
storage poisoning during witness capture.

The first run (`de679519580d`) supplied 18 altered report and 30
altered trace cases. All 48 were rejected after digest recomputation;
restoring the files reproduced the receipt. After moving the final
health checks behind capture, the measured release above used runner
`adcde261b7c3`, report `881c4f00327a`, checker `ef583f4d22ef`.
Earlier late-order, vote-order and incremental receipts replayed
unchanged. All 49 joint gates remain mandatory.

Ordinary release `3c7bd05a3310` passed both **231/231** store plans
against `c9e3909861ea` with no regressions or lost coverage. The
unchanged nine-pair plan passed both concurrent gates: four-client
commit p99 7,550 → 7,767 µs and eight-client 7,497 → 7,634 µs.
The separate identical-binary control also met the previously declared
low-pressure conditions and passed (eight-client p99 8,914 → 8,163 µs).
Keep the earlier failed control below; this does not isolate its cause.
Formatting, minimal, branches, quorum and domain-trial builds, minimal
and all-feature workspace Clippy, and **2,383 tests each in debug
and release** passed, none ignored.

## Incremental certification — 2026-12-17

### The final validator got faster; the full order still missed

The [five-arm comparison](research/incremental-order.md) used 200
generated histories on one host. All **1,600** target decisions and
retries, 1,900 prefix feeds before and after reopen, 900 subscriber
pages and 2,160 peer exchanges passed independent replay. The verifier
charged 18,000 validator point lookups, 15,280 during final ordering.
A separate calculation over the traces agreed on lookup counts and
the medians of validation, order, ACK and drain for all 20 cases.

**Wide range with an intervening write.** Each of eight transactions
guarded the same 16 keys. Four latest readers conflicted; four
effective-time readers committed 7,552 B. Of 32 distinct observations
per voter, two were touched, one changed and four of eight provisional
request bindings remained valid. The table shows medians of ten runs;
validation is the slower voter's interval, not the sum. Probes include
both voters, the planner where used, and private application.

| Arm | Order / total probes | Precheck ms | Final validation µs | Order ms | Start to ACK ms | Through installation ms |
|---|---:|---:|---:|---:|---:|---:|
| DirectDraft | 352 / 352 | 0 | 2,334.3 | 23.786 | 69.719 | 101.093 |
| BallotDraft | 320 / 320 | 0 | 2,381.1 | 20.141 | 65.512 | 95.519 |
| Full | 64 / 64 | 0 | 2,487.7 | 20.839 | 65.824 | 98.190 |
| Probe | 4 / 68 | 1.616 | 391.3 | 18.898 | 67.343 | 98.169 |
| Delta | 0 / 64 | 1.530 | 34.6 | 18.962 | 65.099 | 94.846 |

Full avoided 256 repeat lookups by consuming the voter's checked
decision in the private draft. Delta moved the other 64 to precheck.
It still sent the full inputs twice: total framed peer traffic grew
from **86,860 B to 161,982 B** versus Full. Ledger and serving frame
growth stayed at 42,326 and 101,564 B. No arm avoided installation.
For this workload the useful rates through drain were 75,750 B/s for
Full and 76,419 B/s for Delta. They are not sustained ingest rates.

| Workload | Serial budget ns | Median validation ns, Full → Delta | Cheapest order with free ledger ns | Minimum outside entire vote ns |
|---|---:|---:|---:|---:|
| Blind writes | 120,832 | 257,018 → 39,025 | 2,272,630 | 591,356 |
| Mixed predicates and rival | 75,520 | 823,195 → 19,730 | 1,900,735 | 561,380 |
| Wide range | 120,832 | 1,441,137 → 49,206 | 2,452,569 | 683,219 |
| Wide range and rival | 60,416 | 2,487,653 → 34,564 | 2,276,736 | 749,561 |

The last two columns take separate minima over **all five arms**.
Delta's final validation fit 40/40 budgets, versus 20/40 for Probe
and none for the other arms. Including predecessor and ledger request
construction left just **one fit in 200**. All 400 draft builds
overlapped the corresponding commit, but removing exclusive ledger
time still left **zero** order fits. Even the application round alone
missed every budget.

Against Full, Delta won 31/40 order intervals, 22/40 start-to-ACK and
25/40 drained timings. Against BallotDraft those counts were 28, 22
and 21. Keep the mechanism, not a general speedup claim or a new
default. A selector among these arms cannot close the absolute gap.

### Isolation, failure and evidence

An internal test deliberately passed observations to a different
domain at the same position. The first implementation relied on the
outer quorum's configuration and head checks. The test caught missing
pin validation **inside** the branch validator. The final version
requires the complete serving pin and consumes the observation set
when extending it; incomplete history cannot leave a reusable prefix.
The first generated run (`eef8bb12bc14`) remains separate. The table
uses only the hardened build.

Eight additional process crashes covered both preliminary modes
before voting, plus all three proof modes after acceptance and after
ACK before flush. Each lost one voter directory before election.
Precheck alone left no reservation. The accepted runs recovered exact
updates, uniqueness refusals and read-only outcomes. Further tests
covered order changes, a cold voter, a conflicting writer, frozen
branches, policy invalidation, tombstones, time ties, missing commands,
request collisions and expiration after eight intervening positions.

Reference `1fe052f88e8e`, report `e3b419a68a19`, checker `1fb59d857dfa`.
All **36** independently changed reports or traces were refused after
recomputing their digests. Restoration reproduced the receipt. Both
earlier 150-sample late-order and 144-sample vote-order studies replayed
unchanged. The observations are local and not attested.

### Regression controls

The ordinary release stayed byte-identical (`c9e3909861ea`). Both
v24 plans passed **231/231**, no lost coverage or regressions. The
previous identical-binary timing failure below is not superseded.
The guarded calibration did not start: the full I/O pressure limits
did not coincide during its seven-minute admission window.

The first release suite exposed two assumptions in coded scrub
tests: a fixed slot always held a shard and every slot was occupied.
Digest placement guarantees neither. The tests now choose actual
shards, reconcile the per-group check counts and check occupied and
empty slots separately. No placement or scrub behavior changed.
Formatting, minimal, branches, quorum and domain-trial builds, workspace
all-feature all-target Clippy and **2,361 tests in each of debug and
release** passed with none ignored. The 49 multi-PB gates are unchanged.

## Voter-side ordering — 2026-12-17

### Earlier acknowledgement, similar time to installation

The [four-arm comparison](research/vote-order.md) checked 144 generated
local samples, **1,152** target decisions and retries, 1,344 feed
prefixes both before and after reopen, 624 subscriber pages including
the first page of each subscription, and 1,512 peer exchanges.
All 144 private builds overlapped their own ledger commit. These are
two active voters on one host, not independent storage or sites.

Eight transactions × four writes × 472 B = **15,104 useful B**. Twelve
observations per arm. Medians except the aggregate useful byte rate.
The combined path includes the unanswered third request.

| Arm | Exchanges | Order B | ACK ms | Through drain ms | Useful B/s through drain | Order with free ledger ms |
|---|---:|---:|---:|---:|---:|---:|
| Carry | 8 | 68,681 | 5.996 | 28.802 | 518,319 | 3.058 |
| Ballot | 5 | 62,829 | 5.841 | 29.027 | 516,152 | 2.877 |
| DirectDraft | 8 | 68,681 | 4.584 | 28.383 | 520,380 | 3.227 |
| BallotDraft | 5 | 62,826 | 3.895 | 28.779 | 530,675 | 2.740 |

BallotDraft reduced median ACK by **35.0%** versus Carry. It won all
12 paired ACKs, including all five when it ran first, but only six
drains. DirectDraft alone reduced median ACK by **23.6%**. Giving the
control the same private build left BallotDraft nine ACK wins and six
drain wins. Both changes together cut median time before the vote from
424,513 to 51,554 ns and the application round from 2,102,662 to
399,131 ns. The latter still resolves the durable commands. Across
arms the two voters charged the same 56,348 serialized ledger request
bytes, 37,514 ledger frame bytes and 166,382 projection frame bytes.

At 32 B per value, median ACK was 4.289 → 3.819 ms (Carry → BallotDraft).
With a competing writer, target order fell from 6.807 to 4.657 ms,
but start-to-ACK including that writer and a delayed client read was
27.795 → 26.093 ms. DirectDraft took 25.809 ms on that measure.
BallotDraft beat Carry across the three workloads in **33/36** target
order, **31/36** start-to-ACK and **21/36** through-drain intervals.

No sample fit the 8 ns/useful B serial budget, even removing exclusive
ledger time on each voter and recomputing the slowest response.
For 15,104 B the cheapest such order was **2,563,477 ns** against
**120,832 ns** (21.2×). Even the lowest per-window maximum validator
time was 224,493 ns. Independently, the shortest application round
from first call to last response took 359,498 ns. These minima need not
come from one sample. Neither a faster commit device nor perfect arm
selection solves this schedule. No actual durability step was waived.

### Failures and replay

Eight process deaths crossed all four arms with two boundaries: after
acceptance and after ACK before flush. Remove voter 1. Before election
both survivors showed the durable four-position base and a pending
vote through 12. They recovered all eight decisions, retried them
without allocating new positions, installed them and accepted fresh
work. A second loss prevented election. Other tests covered a lone
acceptance, lost replies after application, a competing ballot, stale
parents and terms, pressure at position nine, policy changes, private
branch ranking and historical reads.

Reference binary `1c5431a8633b`, report `7cb308bd7836`, initial checker
`f99ffa55d211`. All 26 altered reports or traces were rejected even
with new digests. Restoring the bytes reproduced the comparison.
The final checker `cb1a282a20b9` returned the same vote comparison and
the original 150-sample late-order receipt unchanged.

### Regression controls

The ordinary executable was byte-identical (`c9e3909861ea`). Both v24
plans passed **231/231**, no regressions or lost coverage. Formatting,
minimal, branches, quorum and domain-trial builds, all-feature all-target
Clippy and **2,347 tests each in debug and release** passed, none ignored.
All 49 multi-PB checks remain mandatory.

The nine-pair identical-binary timing control **failed** eight-client
concurrent commit p99: **18,545 → 22,060 µs**, over both 12% and
3,000 µs. Four-client gates passed. All 36 underlying benchmark reports
passed correctness and recovery. The eight-client serial rate also
regressed but was not gated. The [paired diagnostics](performance.md)
reproduced seven p99 regressions (4/5 control first, 3/4 candidate
first) and two improvements. Signed deltas ranged from −249,630 to
+155,902 µs, median +7,534 µs. This fails the timing screen without
isolating a code effect. A separate calibration required host full
I/O pressure averages at most 1.5% over 10 s and 3% over 60 s. These
conditions did not coincide during a bounded ten-minute wait; no
replacement measurement was taken. The original verdict stands.

## Late ordering and recovery reserves — 2026-12-17

### Moving the payload did not move the whole wait

The [late-order comparison](research/late-order.md) used 150 fresh
copies of one local genesis. All **1,200** target outcomes, 1,400
feed prefixes before and after reopen, and exact retries agreed with
independent replay. The checker reconciled 2,260 peer exchanges and
the serialized ledger requests. The two deposit calls overlapped in
all 60 staged samples; that is not evidence of independent disks.

Eight requests × four writes × 472 B = 15,104 useful B per sample.
Medians of ten runs. Wire is framed request and reply bytes, not
measured network traffic. ACK starts before any deposit, and drain
ends after the last installation.

| Arm | Order B | Total B | Order ms | ACK ms | Through drain ms | Useful B/s through drain |
|---|---:|---:|---:|---:|---:|---:|
| Direct | 68,608 | 68,608 | 14.008 | 14.008 | 28.740 | 503,890 |
| Carry | 68,608 | 68,608 | 6.048 | 6.048 | 29.032 | 519,378 |
| Log | 69,778 | 69,778 | 31.765 | 31.765 | 36.064 | 419,642 |
| Late | 9,348 | 52,526 | 11.121 | 23.385 | 39.964 | 383,129 |
| LateCarry | 9,348 | 52,526 | 9.334 | 21.771 | 39.402 | 347,063 |

Log's **selection alone** moved 3,694 B, but already required the
final parent for preparation. Both late paths kept the order packets
at 9,348 B even at 32 B per write, versus 26,368 B for Direct or
Carry at that size. In the large case the two voters read **131,250 B**
of deposited inputs including verification, planning, voting and
application. Their combined ledger requests fell from 56,328 to
52,836 B versus direct Carry, but compressed ledger growth **rose**
from 37,547 to 41,729 B. Projection growth stayed at 166,364 B.

When a writer intervened, it took position 1. The first three target
decisions recorded conflict, uniqueness refusal and read-only with
zero events. The effective-time read still allowed the fourth write.
Carry versus LateCarry median start-to-ACK was 27.675 versus 49.769 ms
including the intervening writer. Across the three workloads LateCarry
beat Carry in 1/30 order intervals, **0/30** ACK and **0/30** drained
times. This is a local, serialized comparison, not a WAN projection.

No order interval met its 100 MB/s planning budget, even subtracting
both complete vote and application RPC spans. For the 15,104 B case
the fastest order was 5,084,297 ns. The smallest residual was **504,288
ns** versus **120,832 ns** allowed. These minima need not be from the
same run. This rejects the measured schedule, not every protocol.

### Faults and evidence

Twelve process crash cases covered private staging, majority acceptance
and post-ACK before certificate flush, each with either no additional
loss or one of three voter directories removed. On the four-position
base, staging alone exposed no decisions. After an intervening writer
and seven selections, survivors recovered through position 12. A new
term reproduced the original seven outcomes, including non-feed
decisions. Tests also covered a lone acceptance, two deposits without
a common majority, corruption, changed policy, mixed retries, and
refusal of position nine while eight were uninstalled. Abandoning a
separate eight-input deposit on three voters left 8,373 input B and
4,386 additional ledger frame B without reserving the request IDs.

Reference binary `e8ba4adcaae7`, report `ef4452bccdcd`, checker
`a73d1d9f5a53`. All 19 independently altered report or packet cases
were refused even with recomputed digests. The restored copy reproduced
the same comparison. This does not attest the host, durable hardware
or measurements against a dishonest reporter.

### Fixed work and selective recovery

Replayed the original 15 [container studies](cell-benchmark.md#whole-range-reserves)
without rerunning their incidents. All 75 earlier arm comparisons,
page prices and point-service bounds matched. The new scale check
keeps per-sample work, quiet sweeps, handback and conversion separate.
For the short alternating sample, two recovery opens cost 4.107 GB/s
at the original density. With one binding per 32 samples instead, the
whole-group price falls from 14.516 to **10.537 GB/s**, still above
9.6 usable. Even free points and donor reads at the original density
leave **11.411 GB/s**. The corresponding 32-sample sensitivity is
7.432, **not** a link fit. On the long input the two opens cost only
0.095 GB/s. A global discount would misrepresent both workloads.

For symmetric minimum-bandwidth regeneration only 2/15 ideal helper
link bounds fit. The selective extra-row trial instead verified **737
distinct selected ranges across the studies**, four reconstructions
each. The original fourth group and withheld-group obligations remain;
the independent fifth source and its paths are hypothetical.

| Arrival-order selection | Extra ranges / total | Extra B / original coded B | Slow peak MB/s before → after | Shared GB/s | With degraded cold pages |
|---|---:|---:|---:|---:|---:|
| High point | 32 / 128 | 6.254% | 288.71 → 216.50 | 11.374 | 23.731 |
| Width 32 | 45 / 64 | 18.013% | 364.05 → 117.93 | 10.401 | 12.940 |
| Alternating | 5 / 7 | 22.427% | 585.59 → 71.27 | 14.956 | 17.352 |

The high-point placement attained the 32-range count floor, above
the even fractional estimate of 5.514% extra storage. Both rules
fit the three link tests on 14/15 inputs; the alternating case
overloaded the fast helper and new source. Without the reserve none
fit. At the original binding frequency both rules fit the same **3/15**
combined byte screens and **2/15** with cold data pages. At 32 samples
per bind these become 4/15 and 2/15. Pressure selected fewer ranges
in total (537 versus 608) but more bytes (1,967,555 versus 1,960,033).
No learned-policy or deployment claim follows.

### Regression checks

The ordinary release remained byte-identical (`c9e3909861ea`).
Both v24 plans passed **231/231** without regressions or lost coverage;
the unchanged nine-pair calibration passed both concurrent gates.
Formatting, minimal, branches-only and quorum checks, workspace
all-feature all-target Clippy and **2,329 tests each in debug and
release** passed, none ignored. All 49 multi-PB checks remain mandatory.

## Packed device containers — 2026-12-17

The [container study](cell-benchmark.md#packed-containers) used the
same 15 generated histories and four-group assignments as D041. It
separates **fewer files** from **fewer reads**. Both packed layouts
keep the same authenticated spans and original file commitments.
These are private copies on one host, not independent devices or sites.

### Allocation and reads

Across the 15 four-lane inputs, packing reduced the number of slot
files from 4,072 to 576 and allocated file bytes from 25,264,128 to
15,482,880. Catalog allocation grew by 294,912 B on packed enrollment
versus 217,088 B previously. The net reduction across these two
categories was **9,703,424 B**. Two inputs saved no slot blocks and
cost an extra 4,096 B each. This excludes directory overhead and
temporary coexistence. The measured routing structure was 1,712 B
in all arms, excluding open directories and working buffers.

| Equally packed, 15 inputs per row | Point file reads | Median input p95, µs | Recovery donor reads | Donor B |
|---|---:|---:|---:|---:|
| Four, stripe | 47,280 | 113 | 164,136 | 149,516,516 |
| Four, range | 17,730 | 63 | 207,300 | 149,516,516 |
| Eight, stripe | 94,560 | 216 | 257,928 | 117,477,366 |
| Eight, range | 25,642 | 81 | 366,651 | 117,477,366 |

Recovery totals cover the selected losses, not the damage or live
passes. The point p95 fell on every input at both widths. In a separate
four-lane comparison, run all six orders twice on each of six inputs.
Range beat both controls on p95 in **72/72** triples and beat stripe
on total point time in **72/72**. Point and feed digests, logical
counts and original shard charges agreed. Median p95s in µs:

| Input | Unpacked | Packed stripe | Packed range |
|---|---:|---:|---:|
| Seven alternating ranges | 111.5 | 109 | 61 |
| 255 dense ranges | 105.5 | 108 | 58 |
| 128-range high point | 115 | 114 | 61 |
| 64 ranges, width 32 | 110.5 | 110.5 | 58 |
| Revisions | 218 | 220 | 126.5 |
| Rolling | 106.5 | 108.5 | 59 |

These are local repeated reads, not cold-disk latencies. On the long
high-point input four lanes matched the prediction: **1,560 → 64**
files and **8,388,608 → 4,521,984** allocated B. Catalog allocation
grew by 86,016 rather than 57,344 B. Two containers covered 64 extents.
The extra address table cost 20,588 serialized B including header and
keys. A point pass made 6,144 → 2,304 file calls for the same 2,184,140
shard B plus 239,616 address B. Even the smaller layout projects
40.7 billion files at constant density for 2 PB logical.

At width 32 on the 64-range case the corresponding file counts were
64 → 32 and allocation was 720,896 → 655,360 B. Enrollment added
16,384 rather than 12,288 allocated B. Point calls fell from 3,072 to
1,152 with 58,368 extra address B. The peak single-device link was
still 10,147 B. The worst mask lost 38,510 B; the whole group still
lost 154,036 B.

### Recovery, restart and damage

The verifier priced **17,460** losses and checked **2,340** physical
incidents, each with a fresh target pass and a separate handback.
In 75 paced mixed runs, 986 of 1,200 writes and 949 historical reads
overlapped recovery. Reopen, exact retry, feed and audit checks passed.
A short overlap is not sustained throughput.

Separately, remove lanes 0 and 3 of group 3 with group 0 offline on
the long four-lane range layout. Of 549,197 missing B, the first
container repaired 274,468 B. The next survey saw **no missing files**
and verified zero ranges. With a retry hint, the worker read 823,665
target B and 549,458 donor B, replaced and read back 274,729 B and
checked all 128 ranges. The early receipt left groups 1 and 2 pending;
the full pass cleared both, not the absent group.

On 75 paired one-byte corruptions, XFS private clones reduced submitted
replacement bytes from **2,304,563 to 75**. Both methods read back
2,304,563 B and read 4,360,748 donor B. Patch won 36/75 sweep timings
(median 22,064 versus 21,650 µs, whole first). On tmpfs the 70,828 B
case correctly fell back to a full write and read-back. Keep patching
optional. Submitted bytes are not allocated or physically written bytes.

### Cold service and site loss

Use the original 2 PB denominator, seven-day repair, thirty-day audit,
1.5× provision, 20% reserve and quarter-rate helper. Include priority
discovery, quiet sweeps, handback and conversion during growth. Counts
are **modeled fits out of 15**, not service observations. Page columns
assume one lost device; the last two columns use byte prices.

| Layout | One, bytes | Ideal two pages | Cold data | Cold data and index | Two devices | Full group |
|---|---:|---:|---:|---:|---:|---:|
| One, stripe | 0 | 0 | 0 | 0 | — | 0 |
| Four, stripe | 14 | 12 | 2 | 2 | 2 | 0 |
| Four, range | 14 | 12 | 10 | 4 | 2 | 0 |
| Eight, stripe | 14 | 12 | 2 | 2 | 14 | 0 |
| Eight, range | 14 | 12 | 4 | 3 | 14 | 0 |

For the long four-lane range case, requested payload is 4.1 GB/s.
At byte granularity the shared price is 8.687 GB/s against 9.6 usable.
The 2,304 calls intersect 2,828 4 KiB pages counting reuse only within
a query (940 distinct in the sample). Cold data raises demand to
**20.938 GB/s**; charging every span and a catalog page per address
raises it to **24.725**. Even an ideal two-page read with free addresses
requires **13.728**. The 64-range width-32 case rises from 7.007 to
9.519 and 10.341 respectively.

A hypothetical **single** decoded page per query with no upkeep still
costs **9.628 GB/s** on the long case. Moving those pages off the shared
path leaves 5.528 GB/s for single-device loss and 8.112 for site loss,
but requires another 5.125 GB/s provision. A surviving helper must
send 1,154,662,861 B/s against four paths of 225,000,000 each. Even
perfect balancing across the whole history fails on all 15 inputs.
With all point work free, four-lane site recovery also misses shared
capacity on 10/15. This rules out a point-service-only fix under these
assumptions. No separate channel or purchasable price was demonstrated.

### Evidence and regressions

Operator `3efc1cd919bf`, runner `d106a9bc3cbe`, final independent
checker `b47da42fe847`. All 15 reports replayed, including width 32
`a7c54c796a8a` and long high point `5ad6e86077fd`. Verification rejected
69 changed fields, an omitted loss, altered bytes, a symlink and a
same-length file from the wrong layout. Restoring the evidence restored
the digest. Tests include interrupted activation, revocation and patch
publication, bad interior addresses, wrong seals and partial recovery.

The ordinary release was byte-identical to `c9e3909861ea`. Both v24
plans passed **231/231** without regressions or lost coverage. The
original three-pair timing gate **failed** eight-client concurrent
commit p99 (7,738 → 11,135 µs). A separate nine-pair calibration with
the same workloads, 12% tolerance and 3,000 µs floor passed both
concurrent gates (eight-client p99 8,012 → 7,599 µs). Retain both
outcomes; identical executables do not isolate a code effect.

Formatting, minimal, branches-only and trial-only checks, workspace
all-feature all-target Clippy and **2,296 tests each in debug and
release** passed, none ignored. All 49 joint checks remain mandatory.
Generated histories do not establish representative multi-PB retention
or power-loss-safe cross-site decisions.

## Bounded device recovery — 2026-12-17

The [device experiments](cell-benchmark.md) kept all 15 preceding
histories, original assignments, range proofs and 4/2 content. The
one-lane arm uses the same detector and verification logic as the split
arms. The original D039 terminal control is reported separately.
These are **logical devices on one host**, not independent hardware.

### Measured recovery and read cost

Same 64 ranges, width 32, 368,640 logical B, manifest `1607dfef4656`.
One device lost in a target group with another group offline. Byte
maxima below are across the selected physical losses; the modeled
maximum eight-lane loss across all masks is 19,257 B.

| Measurement | One lane | Four lanes | Eight lanes |
|---|---:|---:|---:|
| Original coded B | 616,144 | 616,144 | 616,144 |
| Physical parts | 16 | 64 | 128 |
| Allocated file B | 647,168 | 720,896 | 917,504 |
| Target writes, also read back, B | 154,036 | 38,511 | 19,256 |
| Donor B | 308,072 | 77,022 | 38,512 |
| Busiest directed path B | 40,583 | 10,147 | 5,075 |
| Point read calls | 768 | 3,072 | 6,144 |
| Point read B | 301,776 | 301,776 | 301,776 |
| Point p95 µs | 41 | 111 | 193 |

The four-lane link prediction matched all 15 histories. Across them
the independent oracle priced **8,820** losses. Physical tests selected
1,260 worst-link incidents, each followed by a fresh process checking
the target again without donors and a separate handback. Every layout
still had to write H when the whole group was lost. The 45 automatic
watches detected and repaired the damaged group and checked another
pass. In 45 paced versus unpaced pairs, 699 versus 619 of 720 commits
overlapped the worker. The lower rate was selected in 128 of 531
extent turns. Slower work can increase overlap; this is not proof of
higher throughput. Studies ran in parallel on the same host.

### Discovery is not verification

All 180 priority incidents identified the empty device's group. The
early receipt covered just that group and explicitly left two pending.
Each subsequent full pass checked all three attached groups, not the
absent fourth. All 180 retries with a hint reread the target without
repeated donor work. Without the hint on intact files, **zero** groups
were credited early. Every survey itself credited zero ranges.

A separate interruption on the 128-range high-point case removed
208 parts (274,598 B) from lanes 2 and 5 of target 3, group 0 offline.
The first extent restored 4,285 B. A new survey correctly saw no
missing files in that extent, even though **270,313 B were still
missing**. The incident hint prioritized group 3. It freshly read
828,081 B, read 540,626 donor B, replaced the rest and verified all
128 ranges. Every file matched the pre-fault digest. The subsequent
live pass wrote no repairs, overlapped all 16 writes and historical
reads, and reopened with the expected grown feed. Handback verified
all 128 ranges.

### Service limits, not hardware claims

At 1.5× illustrative provision with 20% reserve and a quarter-rate
helper, known-target one-device recovery fit 0 / 14 / 14 histories.
For two devices, four lanes fit **3/15** and eight lanes **14/15**.
An independent single-edge bypass projects 14/15 for the four-lane
pair case. No layout covers the full slow-group outage. Even without
the slow link, full-group replacement fit only 11/15 at that price.

For four lanes, charging two complete blind passes left **1/15** fits.
Priority discovery with the other groups charged in the return window
gave **14/15**, including the split-at-growth sensitivity. The width-32
case was 12.959 GB/s blind versus 6.442 with priority, 6.952 including
split. The long high-point case was 12.900 versus 7.906 and 8.327.
The short alternating case still missed at 11.019 before splitting.
At that sample density even eight lanes project 32.5 PB allocated to
the slot files alone per 2 PB logical. On the rolling history four
lanes project 5.56 trillion files. These projections expose costs,
not an ability to retain that many files.

### Evidence and gates

Recovery operator `7ebe2fe47fc4`, measurement runner `3ea53de2a53f`;
priority operator `3aa468c4f528`, final checker `30e6e215e123`.
All 30 reports replayed, with identical pressure calculations across
the two scenarios for each history. Width-32 report digests begin
`5b73f645487c` and `5ad4c7709522`. Verified copies rejected 69 altered
fields, two omitted incidents, two changed files and redirected paths.
Tests also cover both recovery modes at staging, rename and sync,
bad donors, corrupt witnesses, truncation, silent damage, stale epochs,
wrong hints, cancellation and foreground retries. A stop initially
started a redundant survey; cancellation is now checked before a pass.

Two runs of the interim build showed non-gated serial timing misses. Isolating the
trial exports restored the **byte-identical** ordinary release
`c9e3909861ea`. The final trial build `83eff4ca8335` ran the partial
restart above. Both ordinary v24 plans passed 231/231 without lost
coverage. Both gated concurrent comparisons passed. Even the identical
binary pair showed an eight-client serial throughput diagnostic of
408 versus 368 commits/s; do not infer a service change from that.
Formatting, minimal, branches-only and trial-only builds, all-feature
all-target Clippy and **2,236 tests each in debug and release** passed,
none ignored. These include uncertain election, surviving acceptance,
lost-ACK and eight-decision recovery checks. All **49** joint checks
remain mandatory. Neither generated samples nor process crashes establish
representative retention or cross-site power-loss durability.

## Target reader — 2026-12-17

The [flow trial](domain-benchmark.md#target-local-verification) reused
the 14 physical inputs and the longer high-point case from D039.
Operator `1da222238415`, ordinary control `43bbfbcccc80`, runner
`b1e4297e5204`, independent replay with additional link bounds
`f0205c48b61e`. All 15 studies replayed with identical comparisons.
Long high-point manifest `64f01676d98e`, report `90e88d474143`.
This measures a private Unix socket on one Linux host, **not**
independent storage or inter-site traffic.

### What the worker did

For 12 ordered outages per history, interrupt after the first complete
extent and at the terminal boundary. The single-extent case contributes
only one set. All **348** matched triples completed: 1,044 continuations
and handbacks, 696 worker sessions. For each mode, earlier target files
totaled 50,873,220 B across 3,366 visits. The worker returned the same
verified history with **298,158 B** of bidirectional application traffic
instead of **51,063,666 B**. The target still read those files in full.
The 29 live cases per mode overlapped 167 / 172 / 170 commits and
143 / 149 / 148 historical reads for direct / raw / digest. Rechecks
gave no scrub credit to absent groups.

In separate runs with all six orders twice per row, median terminal
verification intervals in µs were:

| 4/2 case, target 3, held 0 | Raw → digest wire B | Direct | Raw | Digest |
|---|---:|---:|---:|---:|
| 128-range high point | 1,103,186 → 8,120 | 2,020 | 6,125 | 4,796.5 |
| 64 ranges, width 32 | 154,328 → 420 | 178 | 1,209 | 1,011.5 |
| 64 rolling extents | 157,028 → 5,040 | 1,046.5 | 3,412.5 | 3,145 |
| Seven alternating ranges | 17,214 → 497 | 101 | 1,035.5 | 982.5 |

Digest beat raw in 37/48 pairs, direct in **0/48**. These intervals
exclude catalog open and child launch. Direct has no socket or child.
The 128-range case checked 104 files, read 1,098,394 B and exchanged
4,760 request B and 3,360 reply B in digest mode. No claim of cache
eviction or sustained throughput follows.

### Where the cost moved

On that case the terminal shared projection without enrollment was
11.418 GB/s for ordinary targeted restart, 10.269 for direct, 10.274
for raw and **9.123** for digest. Adding concurrent enrollment gives
**9.268** for digest against 9.6 usable with 1.5× provision, but
**10.423** if the target recheck also uses the shared bottleneck.
Target write, read-back and recheck alone need 3.464 GB/s. The
conservative local sensitivity needs 5.449 GB/s before reserve, or
6.811 provisioned. Relative to buying more shared capacity, a wholly
new local channel would have to cost less than about **21%** as much
per B/s in this illustration. Link costs and hardware independence
remain unverified.

Across 15 terminal cases, digest with enrollment met the shared and
directed screens once at 1× and 13 times at 1.5×. Direct with
enrollment fit 11 at 1.5×. The short high-point case still required
9.909 GB/s and alternating 11.700. None fit a quarter-rate busiest
direct link, even at 1.5×.

The verifier screened 96 potential single-edge impairments per history
per schedule. At width 32 the link limits were 53,508 B ordinary and
13,377 B impaired. A peak of 40,583 B requires moving 27,206 B. Even
the better single bypass was short by 10,713 B on the worst edge.
Splitting across both ends with an extra hop projects 8.069 GB/s
shared including enrollment. With both alternatives, ordinary / direct /
digest fit 0 / 11 / 13 histories; with just the better single
alternative digest fit three. If the entire group slows down, the
four-path lower bound rules out all 15. The relay is a **model only**.

### Integrity and regression

The checker refused 52 field mutations, a substituted session, a
missing case, a relocated byte-identical copy and a changed file with
no success output. Restoring the original directory identities reproduced
the original report digest. Engine tests covered a truncated worker,
wrong target directories, cached answers, changed files, malformed
requests and fresh session nonces. The trusted worker is not a proof
against a malicious storage service.

Ordinary operator `c9e3909861ea` passed both unchanged v24 plans
**231/231** without lost coverage or regression. Concurrent throughput
739 → 737 and 1,215 → 1,211 commits/s; commit p95 7,099 → 6,980 and
7,489 → 7,364 µs against `43bbfbcccc80`. Both gates passed. Formatting,
minimal, branches-only and trial-only builds, all-feature all-target
Clippy and **2,204 tests each in debug and release** passed, none
ignored. The 49 joint qualification checks remain separate.

## Bounded recovery — 2026-12-16

The [renewal experiment](domain-benchmark.md#bounded-recovery) reused
the 14 physical studies below. Ordinary operator `43bbfbcccc80`, trial
`e2ad071ceaee`, original full-map binary `060beeaf0fd6`, checker
`0f3a824f7d0e`. All 14 reports replayed against the original histories
and final files. On a separate verified copy, changing any of 59 selected
fields or a byte in a six-group file caused rejection with no success
output. The 64-range result digest starts `0d06aa6f2ad5`.

### What moved from startup to reads

For manifest `1607dfef4656` the resident routing estimate fell from
**20,176 to 1,552 B**. The original 26,112 B replay was replaced by
173 B for 4/2 and 821 B for 5/3 and 6/4. These are **directory values**,
not total open I/O. Six groups still read 20,188 B of boundary fragments.
The full modeled bind fell from 56,370 to 31,079 B. All three retained
the original sparse proofs and shard reads.

| Same 64-range history | 4/2 | 5/3 | 6/4 |
|---|---:|---:|---:|
| Added point routing B, 384 points | 0 | 124,416 | 124,416 |
| Retained directory B including keys | 1,453 | 1,581 | 1,709 |
| Catalog allocation increase B | 12,288 | 12,288 | 12,288 |
| One enrollment, modeled B | 701,148 | 598,637 | 547,454 |
| Earlier target B freshly hashed | 76,941 | 51,301 | 38,478 |
| Extra restart B over indexed uninterrupted | 109,061 | 84,128 | 71,370 |
| Old full-map restart GB/s | 10.267 | 9.117 | 8.542 |
| Indexed uninterrupted GB/s | 7.347 | 6.500 | 6.040 |
| Indexed restart from zero GB/s | 9.820 | 8.749 | 8.174 |
| Indexed verified continuation GB/s | **8.325** | **7.254** | **6.680** |
| With concurrent enrollment at growth GB/s | 8.516 | 7.417 | 6.828 |

The ordinary control with its first extent intact required **9.111
GB/s shared and 575.932 MB/s direct**. Rechecking the target with
one helper is cheaper than reading two donors but can overload the
same link twice. At 1.5× provision this example fits 9.6 GB/s shared
but not 480 MB/s direct. With verified 4/2 continuation the direct
rate stays at 364.049 MB/s.

In separate alternating-order 6/4 measurements on the same enrolled
catalogs, the bounded open was faster in 42/48 pairs but the full point
pass in only 1/48. For 64 ranges, median open 19.636 → 15.019 ms and
point p95 38.5 → 44 µs. For 255 ranges, median open 38.203 → 14.942 ms
and point p95 38 → 44 µs. The other cases were rolling and revisions.
Process restart does not imply eviction of the filesystem cache.

### Loss coverage and price sensitivity

The 14 studies checked 434 paired outages and 157,914 degraded points.
Each of **868** ordered losses got an uninterrupted rebuild and an
interrupted rebuild with verified completion, followed by handback.
No prefix donor bytes were charged as reverified. The 42 concurrent
from-zero/continuation pairs overlapped 430/426 durable commits and
403/397 historical reads respectively. Continuation had the shorter
repair interval in 29 pairs, only 7/14 for 6/4. The worker interval,
not end-to-end recovery, is compared here. Studies ran concurrently;
use byte counts rather than those timings to make the decision.

On the original 13 cases, indexed uninterrupted recovery met both
unchanged screens **2 / 3 / 12** times. Verified continuation met them
**1 / 3 / 3** times versus **1 / 1 / 1** from zero. The width-eight
6/4 boundary still cost 6.424 GB/s. No original case passed the
quarter-rate direct-link test. At 1.5× illustrative provision the
ordinary interrupted control fit 7/13; indexed 4/2 fit 12/13, including
the concurrent enrollment sensitivity. The seven-range alternating
case missed even at 1.5× for every layout. Folding the wider codes onto
four sites still fails the two-site loss requirement.

### A later interruption changes the answer

After tightening witness checks to reject any subset of populated slots
and removing a locator copy, operator `2ed2d60598ba` ran a new challenge
with the same checker. Increase the high-point churn case to 128 ranges
of six 4,096 B payloads, extent width two, batch and lanes eight, window
placement, backlog 16, reverse order and reflink damage repair. Keep
the original 4.1 GB/s point budget and 750 MB/s direct provision.
Manifest `64f01676d98e`, verified report `0484430d06dd`. This adds
31 paired outages, 23,808 degraded points, 62 ordered comparisons and
three mixed pairs.

The first-extent 4/2 projection fell from 9.867 to **9.096 GB/s**
(prediction 9.08); ordinary targeted restart was slightly cheaper
at 9.090. Terminal verification required **10.269 GB/s** (prediction
10.25). Separate last-boundary calls with group zero offline read
1,098,394 / 732,289 / 549,226 target B across 104 / 112 / 116 files.
All three checked 64 extents, no suffix, and matched every before/after
file digest. Even free recovery metadata and opens leave the four-group
late demand at **10.058 GB/s**: 5,491,970 sample B for replacement
and reread, plus the held foreground and independent audit rates.
The 9.6 GB/s sensitivity cannot cover that on a shared path.

### Safety and regression

Engine tests interrupt enrollment and revocation on both sides of the
catalog commit and interrupt the resumed suffix at staging, rename and
sync under both recovery modes. They check stale and foreign roots,
newly sealed history, rehashed witnesses, lazy interior corruption,
absent or changed prefix files, concurrent growth and exact retries.
The live scrub test now injects behind the verified cursor. A separate
test forces a change during verification and requires fencing without
repair until reopen.

Both ordinary v24 plans passed **231/231** without lost coverage or
regressions. Against `a21d2a2f8996` both original concurrent gates
passed: 741 → 729 and 1,182 → 1,204 commits/s; commit p95 7,008 →
7,162 and 7,429 → 7,754 µs. Formatting, minimal, branches-only and
trial-only builds, all-target all-feature Clippy and **2,186 tests
each in debug and release** passed, none ignored. These single-host
generated studies do not satisfy any of the 49 joint qualification
checks by themselves.

## Physical failure domains — 2026-12-16

The [experiment](domain-benchmark.md) converted **private copies**
of the 13 preceding `bench-extent` cases, then ran one new short
alternating history. Feature-gated operator `060beeaf0fd6`,
measurement runner `4b0477bd48e4`, independent replay and final
runner `5d3587715625`. The 4/2 arm reproduced every existing `.qex`
file byte for byte. In each arm the cold points, ordered feed and
logical audit matched the generated requests, including exact
retries and reopens after concurrent writes. This is physical
single-host evidence, not a distributed placement or a joint gate.

### What actually changed

Same width-32 catalog, manifest `1607dfef4656`, 368,640 external
logical B, 64 ranges, 384 cold transactions and six hot positions.
Forward and reverse tests used the same sealed bytes. The three
layouts paid the same 156,672 proof bytes per cold point pass.

| Measured | 4/2 | 5/3 | 6/4 |
|---|---:|---:|---:|
| Coded B | 616,144 | 513,510 | 462,198 |
| Allocated slot B | 647,168 | 561,152 | 516,096 |
| Slot files | 16 | 20 | 24 |
| Shard reads per point pass | 768 | 1,152 | 1,536 |
| Shard B per point pass | 301,776 | 302,067 | 302,504 |
| Point p95 µs, forward / reverse | 25 / 27 | 33 / 33 | 46 / 38 |
| Donor B per ordered rebuild | 308,072 | 308,106 | 308,132 |
| Target write B, also read back | 154,036 | 102,702 | 77,033 |
| Busiest directed flow B | 40,583 | 27,338 | 21,555 |
| Median rebuild ms, forward / reverse | 32.76 / 32.35 | 32.65 / 32.93 | 33.32 / 33.22 |
| Median handback ms, forward | 3.79 | 4.31 | 4.74 |

The smaller target reduced writes, **not** total donor reads. The
larger fan-out roughly doubled the number of point reads. Forward
build time was 91 / 111 / 133 ms excluding source open and route
replay; peak coded staging was 308,380 / 257,005 / 231,330 B. The
healthy commands used 2 / 2 / 3 process CPU ticks and peaked at
5,396 / 5,388 / 5,448 KiB RSS. These short samples do not establish
CPU efficiency. The prototype materialized a 20,176 B route map
and replayed 26,112 catalog B on each open. The old control pays
neither that map nor that extra walk.

For 6/4 the median elapsed interval covering 16 appends, retries,
points and worker completion was 65.38 ms with repair and 38.00 ms
without. The median of the slowest commit per incident rose from
5.80 to 6.77 ms. Reverse order: 68.13 vs 38.34 ms overall, 7.36 vs
5.92 ms for the slowest commit. Joining the worker is not part of
an individual ACK. Projecting the slowest open plus repair at 80%
utilization would require 468 worker sets (500 in reverse), not one.

### Two unavailable groups and restart

| 64-range screen at 2 PB | 4/2 trial | 5/3 trial | 6/4 trial |
|---|---:|---:|---:|
| Direct link MB/s | 364.049 | 245.235 | 193.359 |
| Shared GB/s, normal recovery | 7.574 | 6.653 | 6.193 |
| Shared GB/s, second open only | 8.080 | 7.159 | 6.699 |
| Shared GB/s, restart from zero after one extent | 10.267 | 9.117 | 8.542 |

The **established** four-group control was 7.336 GB/s shared,
not 7.574. Reserve 20% of 8 GB/s shared and 400 MB/s direct.
The 6/4 normal case had 206.75 MB/s shared margin. A cold open
charged 56,370 B, including the 374 B seal. Revalidating the
first 32 ranges added another 205,446 B. Even removing every
one of those repeated bytes leaves the second-open miss.

Across the 13 original cases, normal screens fit 2 / 3 / 12 times,
versus 2 / 4 / 12 in the fixed-cost model. With a second open
alone 6/4 fit only churn, revisions and the 255-range case. With
the measured repeated work only revisions fit for any layout.
No trial fit a quarter-rate busiest link. Buying proportionally
more channel capacity for the existing 4/2 design instead of adding
one or two groups gave 12 and 13 fits respectively. These are
price sensitivities, not measured network throughput or quotes.

A separate seven-range alternating 1,536/192 B trial (online,
backlog four, extent width three, reverse order, manifest
`354e1d4de76f`) exposed an allocation reversal: 67,508 → 50,646
coded B but **114,688 → 122,880 allocated B** for 4/2 → 6/4.
Neither a wider code nor the scaled control met both screens.

All 14 studies together checked 434 paired outages, 157,914
degraded points, 868 ordered rebuilds and handbacks and 868 paired
active/idle mixed incidents. Of 13,888 foreground commits on the
active arms, 11,286 overlapped the repair interval; 10,841 historical
reads overlapped. Both recovery modes survived interruptions at
three file replacement boundaries. The verifier replayed all 14
studies, including the original 2,283 files and 75 on the new
trial. It rejected 29 altered reports and a changed on-disk piece.
Five malformed or incompatible input cases were refused before work
creation. The prior operator could not supply a comparison.

### Ordinary service

The first build with trial routing linked missed the eight-client
concurrent throughput screen (1,253 → 1,145 commits/s). Excluding
the experiment from ordinary builds passed both concurrent gates,
but a nine-pair diagnostic missed serial point p95 (5,769 → 7,238 µs).
After [ordering serial lock acquisition](architecture.md#d038--order-serial-reads-and-grouped-publications-at-the-lock),
the same diagnostic passed both modes. All nine serial point p95s
improved, median **6,380 → 3,888 µs**. Median durable publication
count fell 129 → 93 for 256 requests and throughput rose 581 → 732
commits/s. One candidate run still had a 16,497 µs point p99.

Against `c3f393b4461f`, final ordinary operator `a21d2a2f8996`
passed both unchanged concurrent gates: 746 → 726 and 1,255 → 1,223
commits/s; commit p95 7,075 → 7,009 and 7,536 → 7,440 µs. Both v24
plans passed 231/231, with no regression or lost coverage. Formatting,
minimal, branches-only and trial-only builds, all-feature all-target
Clippy and **2,127 tests in each of debug and release** passed with
none ignored. The 49 multi-PB qualification checks remain separate.

## Copy-on-write extent repair — 2026-12-16

Release operator `c3f393b4461f` passed **231/231** on both local
plans against the v23 reports with checker `baf8898fa006`.
The prior operator `d47d64595da7` passed 226, failed
`reflink.admission` and left four unchecked on each plan. A second
v24 comparison with the consolidated launcher (`4ff27b4d5eaf`)
passed without regression or loss of coverage. The native probe
required cloning on the XFS fixture. A separate tmpfs run passed
231/231 against the XFS baseline with explicit fallback charges,
not clone credit. These checks do not replace the 49 joint gates.

On the default fixture, slot 7 held four pieces in the selected
1,532 B file. One- and two-piece repair submitted 389 and 750 B
respectively. Both verified 1,532 B. The absent group had zero
verified ranges until handback, which repaired a 389 B piece and
completed all 16 ranges. On tmpfs the handback instead wrote the
full 1,608 B file on that independently generated fixture.

The dashboard kept all 28 historical entries byte-identical and
recorded the two default-plan outcomes, reaching 30 entries and
G01 **157/157**. All 34 altered reports were refused before creating
history. A forged pass count was refused before creating comparison
work. Changing the patch charge and recomputing the entry filename
digest did not bypass validation on reload.

### Does a smaller write change actual storage?

On the same generated 64-range history as [the original extent
trial](#coded-extents-and-parallel-repair--2026-12-16), damage byte
10,103 of the 45,597 B slot-7 file in the second extent. The
verified piece at range 38 is 1,523 B. On XFS both the previous
operator and the new default issued a 45,597 B write. With
`--reflink-repair`, the syscall trace showed one successful clone,
one **1,523 B positional write at 10,103**, sync, staging, full
45,597 B read-back, atomic rename and directory sync. The same
16 files and their original contents remained assigned. On tmpfs
the clone returned `EOPNOTSUPP`: one 45,597 B fallback was charged,
with no patched bytes.

The [block-map verifier](extent-benchmark.md#check-the-actual-file-mappings)
held a snapshot of the damaged file. Both whole-file controls changed
all twelve block addresses. The clone changed **only block 2**,
retaining eleven shared data blocks; distinct storage across the
snapshot and result was 98,304 → 53,248 B. The old operator audited
all 390 transactions (371,712 logical B including the six-position
hot tail) identically on all three results. With only groups 1
and 3 present, each version backed up the repaired store and the
other verified and restored it without the tier. The packaged
catalog hashes matched (`ff079fc622da`), as did all seven audit
pages. No claim about total
device writes, metadata or independence of the copies follows.

| Generated history | File B | Rewritten B with opt-in | Changed 4 KiB blocks, whole → opt-in |
|---|---:|---:|---:|
| Period eight, width 8 | 17,750 | 1,523 | 5 → 1 |
| Width 16 | 26,329 | 1,523 | 7 → 2 |
| Width 32 | 45,597 | 1,523 | 12 → 1 |
| Width 64 | 77,962 | 1,519 | 20 → 2 |
| Width 32, one ready | 8,563 | 8,563 | 3 → 3 |
| Unequal | 24,260 | 1,525 | 6 → 1 |
| Churn | 34,282 | 8,559 | 9 → 3 |
| Revisions | 17,590 | 5,854 | 5 → 2 |
| 255 ranges | 94,304 | 2,045 | 24 → 2 |

All twelve self-contained trials, including the two capped backlogs
and reversed width-32 case, matched the block intersection prediction:
**119 → 21** changed blocks and **452,396 → 37,189** submitted bytes
over twelve deliberate worst-piece faults. This is not a failure
distribution. In twenty alternating pairs per shape, median offline
command time was 53.16 → 53.21 ms at width 32, 54.58 → 54.74 ms
at width 64, 54.22 → 54.64 ms with one ready, and 60.54 → 60.64 ms
on 255 ranges. The clone arm was faster in 42 of 80 pairs. Smaller
writes did **not** establish faster repair.

The extended [matched benchmark](extent-benchmark.md#paired-copy-on-write-repair)
(`914971dc6357`) replayed all 13 generated subjects against the
same seeds, request fingerprints, range manifests and whole-file
bills. It checked **248 paired repairs** plus 13 out-of-page probes,
60,624 degraded points, 312 offline group rebuilds and 756 mixed
incidents. Twelve subjects saved submitted bytes on the worst
piece; the one-ready case saved none. A separate tmpfs tier
reported a 10,085 B fallback with no credit. Four invalid modes
were refused before creating work. The previous operator could
not run the new comparison; the runner withheld the result.

The shared-directory sensitivity at width 32 cut retained reference
bytes from 4,864 to 1,184, but raised the sweep from 4,864 to 8,704 B
and cold lookup from one page to two. With one ready it also added
1,280 retained bytes. Keep the direct proof.

Both recovery modes survived process loss after clone, after the
first of two patches, before linking, with a named stage, after
rename and after directory sync. A non-cloning repair finished
each interrupted page. The serving tests held coverage at zero
while a group was absent, separately charged a live two-lane
repair and a damaged handback, and discarded credit on rebind.
A damaged helper with unexamined pieces required a full rewrite.
I/O, permission, space and invalid-argument errors did not silently
fall back to another write.

The previous checker `b89b79394791` passed 226/226 on both plans
against `c3f393b4461f`. Its unequal `bench-extent` replay matched
the reference manifest and charges. Against `d47d64595da7`, both
unchanged width-eight concurrent performance gates passed (695 →
688 and 1,192 → 1,201 commits/s). The ungated four-client serial
median fell 623 → 548 commits/s and point p99 rose 3,825 → 5,674 µs.
A nine-pair diagnostic gating both modes on that shape did not
reproduce either change (577 → 594 commits/s, 5,637 → 5,535 µs).
Formatting, minimal and branches-only builds, all-feature all-target
Clippy and **2,075 tests each in debug and release** passed with no
ignored tests.

### Change the number of independent groups?

The [fixed-cost calculator](extent-benchmark.md#compare-failure-domains)
`15786d3dd2ee` replayed 13 inventories, including the separate-tier
high-point case. It reproduced each original link matrix and
rescheduled rate. It then changed **only** the modeled code width,
placement of new groups and corresponding loss/return bytes.

| 64-range case | Stored B | Peak link MB/s | Shared GB/s | Both with 20% headroom |
|---|---:|---:|---:|---|
| 4 groups, 2 required | 616,144 | 364.049 | 7.336 | No |
| 5 groups, 3 required | 513,510 | 245.235 | 6.416 | No |
| 6 groups, 4 required | 462,198 | 193.359 | 5.955 | Yes, conditionally |

The four-group ideal split floor was 345.444 MB/s even with free
metadata. Across all 13 cases the respective screens fit 2, 4 and
12 times. The high-point six-group bill still needed 8.163 GB/s.
With the busiest link at quarter capacity, none of 39 cases fit;
the link floor alone ruled out 38. These are sensitivities to
provision and placement, not evidence for a deployed six-site code.

## Coded extents and parallel repair — 2026-12-16

Release operator `d47d64595da7` and checker `b89b79394791` passed
**226/226** on both local plans against the prior v22 reports.
Operator `e3afcdd45c55` passed the original 217, failed
`extent.admission` at the new RPC and left eight unchecked on both.
The prior checker `b934c0268d98` passed its 217 on the new operator
on each plan. The dashboard kept all 26 historical entries
byte-identical, recording both outcomes to reach 28 entries and
**G01 152/152**. There was no lost coverage or regression. These
local checks do not replace the 49 joint multi-PB checks.

The default fixture retained 11,470 original bytes and 22,956
coded bytes. Width five published four extents (5/5/5/1) in 28
files, adding a 64-byte marker and 1,216 reference bytes. The
two-lane scrub checked four units in two turns, with a maximum
7,525 B per turn. A damaged piece caused a 1,175 B file rewrite.
With group 3 offline, group 1 was rebuilt in seven files from
11,478 donor B, writing and verifying 5,739 B. No pass was credited
before handback. The return cost 11,478 B. Every slot file was
independently reassembled, including after repair.

The checker rejected 41 altered reports, including changed widths,
counts, physical charges, worker and store identities, premature
coverage and impossible timings. An extreme sweep count was
refused before `--against` created work. Changing a peak batch size
and recomputing the history filename digest still failed reload.

### Physical work versus scheduling

The [matched comparison](extent-benchmark.md) used measurement
runner `354f7c56f48c` and the release operator above. Replay the
same 4096/512 period-eight inventory (seed `e440a6e4ba72`,
requests `287ad39e0bce`, manifest `1607dfef4656`), with 64
six-position ranges and `window`. Width 32, two units per turn,
two workers, 32 logical ranges per offline page. Each arm kept
368,640 logical B, 616,144 coded B, the same slot assignment and
40,583 B peak directed flow. Physical slot files fell **256 → 16**,
allocated bytes **1,310,720 → 647,168**, replacements per ordered
group loss **64 → 4**. Both catalogs occupied 401,408 B in the first
run. A complete point pass read **301,776 shard B** either way;
proof traffic rose **127,488 → 156,672 B**.

Median busy time in ms for the first phase of twelve ordered
replacements (including validation and writes; excluding pauses).
An independent reverse-order run used the same control objects.

| Layout | Units / turn | Workers | Turns | Forward ms | Reverse ms |
|---|---:|---:|---:|---:|---:|
| Individual | 1 | 1 | 64 | 552 | 860 |
| Individual | 64 | 1 | 1 | 593 | 1,199 |
| Individual | 64 | 2 | 1 | 1,360 | 905 |
| Extent | 2 | 1 | 1 | 140 | 121 |
| Extent | 2 | 2 | 1 | 80 | 69 |

Scheduling alone is not the explanation. The ordinary two-worker
batch was sometimes slower than one worker. Conversely, fewer
publications did not always shorten the longest writer hold. In
the first run total publication time fell 177 → 21 ms, but maximum
hold rose 8.7 → 15.6 ms. Protection observations were 1.96 / 1.52 s
for individual / grouped and **6.29 / 5.21 s** in the opposite
order. The latter both miss the illustrative 5 s screen. Local
timing varied; these are not production latency promises.

| Period-eight grouping | Files | Allocated B | Worst piece → rewritten B | Amplification |
|---|---:|---:|---:|---:|
| Width 8 | 64 | 749,568 | 1,523 → 17,750 | 11.65× |
| Width 16 | 32 | 684,032 | 1,523 → 26,329 | 17.29× |
| Width 32 | 16 | 647,168 | 1,523 → 45,597 | 29.94× |
| Width 64 | 8 | 626,688 | 1,519 → 77,962 | 51.32× |
| Width 32, one ready | 256 | 1,310,720 | 8,563 → 8,563 | 1× |

These are deliberate one-byte faults in the highest-amplification
piece of each layout. The grouped and conventional cases damage
the same logical piece, not necessarily the same piece across
widths. Draining at 32 rather than 64 held peak local exposure to
154,172 B instead of 308,038 B and changed the rolling assignment.
On the 255-range sample with 64 ready and four workers, files fell
1,020 → 32, allocated bytes 5,226,496 → 2,998,272, replacement
files 255 → 8 and median busy time 864 → 35 ms compared with
four-worker batching. A damaged 2,045 B piece cost 94,304 B.

The 13 comparisons included both orders, smaller backlogs, uneven
19-range and revision histories, `balanced`, `online` and `window`,
and an eight-lane high-point trial with the final checker. All
**60,624 degraded point reads**, **312 offline group rebuilds**
and **756 mixed incident pairs** agreed, including cold replay.
Each side offered 48,384 historical reads; 48,383 overlapped
commits on each side. Coverage advanced during the mixed sample in
379 automatic incidents. Turns publish counters together, so the
other samples are not evidence of either overlap or no work. A
previous `bench-scrub` unequal run reproduced its manifest, costs
and physical traffic. Eleven invalid benchmark requests were
refused before work creation; the old operator withheld comparison.

### Limits and compatibility

At width 32 the repeated timer-only estimate at 80% utilization
fell from 1,436 worker sets to **23** for **either** batch layout.
Using the observed mean for two workers per set instead projected
930 sets (901 in reverse order) for extents. This does not establish
that adding workers scales. The direct link still needs 364 MB/s;
with 20% headroom the illustrative 400 MB/s link allows only 320.
Grouped shared estimates were 8.408 GB/s independent, 8.038 combined
and 7.336 rescheduled. No joint multi-PB result follows.

The prior operator refused a grouped catalog. With two groups
absent, a portable backup from the new operator verified, restored
and audited identically on the prior one (120 transactions,
176,640 logical B). Both recovery modes survived interruptions after
each of eight file stages, after preparation and on either side of
the catalog commit. Tests
also refused altered spans and witnesses, prevented partial credit
after a worker failure, and preserved old snapshots during growth.

Both unchanged width-eight concurrent performance gates passed:
711 → 750 and 1,178 → 1,150 commits/s, commit p95 7,097 → 7,023
and 7,456 → 7,607 µs. The second ungated serial point p95 rose
5,839 → 7,383 µs. A nine-pair diagnostic gating both modes on
that shape passed with serial point p95 7,235 → 6,828 µs. Formatting,
minimal and branches-only checks, all-feature all-target Clippy
and **2,041 tests in each of debug and release** passed, none ignored.

## Automatic coded scrubbing — 2026-12-16

Operator `e3afcdd45c55` and checker `b934c0268d98` passed **217/217**
on both the default and alternate local plans, adding eight checks
without regressions or lost coverage. Operator `7706f48f742a` passed
209, failed `scrub.admission` on the unknown option and left seven
unchecked on each. Checker `dff3fed41dd1` passed all 209 with the
new operator on both. The dashboard kept all 24 earlier entries
byte-identical and recorded both outcomes, reaching 26 entries and
**G01 143/143**. The 49 representative joint checks remain separate.

The default shared fixture retained 11,502 encoded bytes including
1,344 directory bytes. Its 64 pieces occupied 23,020 B before
filesystem rounding. The healthy service had checked 35 ranges
across two passes and a partial third, writing nothing. One damaged
piece required 466 B written and read back. With group 3 absent and
group 1 emptied, the first phase read 11,510 B and wrote and checked
5,755 B. It claimed **zero** complete passes. After admission of
group 3 it read another 11,510 B, completed once and left the serving
mask at `0x3f`. The next normal bind saw `0xff`.

The checker refused 36 altered reports, including a different valid
store, an invented verification frontier, missing nullable fields,
changed slot totals, extreme pass counts and inconsistent times.
An overflowing count was refused by `--against` before work creation.
Reload rejected a history entry with a recomputed filename digest
but a forged foreground mask. Tests interrupted each atomic repair
boundary under both recovery modes, verified healing without the
writer lock and rejected a different same-length return fingerprint.

### Same bytes under recovery and foreground traffic

The [mixed comparison](scrub-benchmark.md) used the previous
period-eight 4096/512 history: seed `e440a6e4ba72`, request
fingerprint `287ad39e0bce`, manifest `1607dfef4656`, 64 six-position
ranges, 368,640 logical B, 154,036 B per group. Placement remained
`window` with a full backlog and 16-range repair pages. The earlier
8.321 GB/s calculation reproduced. A reverse-order run with
measurement build `3ec5d46e92c5` gave the same costs and coverage.

| Measured body traffic per ordered loss | Separate | Combined |
|---|---:|---:|
| Verified donor reads | 308,072 B | 308,072 B |
| Target write + read-back | 308,072 B | 308,072 B |
| Full scrub or targeted return | 616,144 B | 308,072 B |
| **Total** | **1,232,288 B** | **924,216 B** |

This saved 308,072 B per incident (25% of body traffic), not
25% of storage, network capacity or logical audit work. The
automatic phases each paid 25,776 B in modeled catalog traffic,
including the checked proof records, headers and two route visits.
Cold service start adds 28,554 B. A forced kill before handback
required 462,108 more body bytes on the next three-group check,
516,438 B including the extra start and catalog pass.

The final runner completed 15 comparisons, including repeated
schedules, alternate placements, late and interrupted returns,
one-range pages, a fresh ramp, unequal and revision histories and
the 255-range case. Across all **180 ordered losses**, the automatic
worker advanced during the foreground exercise. The parked and
automatic arms each checked 11,520 historical points overlapping
writes, 720 new main positions, 180 durable conflicts and 360
retries. Each copy also exercised a writable fork, ordered ranges,
ranked scans, acknowledgement, redelivery and cold feed and audit
replay. A separate process kill ran in each comparison. All 34,632
degraded point probes in the underlying placement controls agreed.

The median of the per-run three-commit p95s rose **4.390 → 5.903 ms**
with scrubbing. The median of the 64-point p95s was 103 → 100.5 µs.
These are small local samples, not a tail guarantee. The original
`bench-window` unequal history still matched the earlier manifest,
slots and rates. Ten malformed benchmark invocations were rejected
before work creation. The older operator supplied no comparison.

### What the timing assumptions change

At the [illustrative 2 PB budget](../examples/pack-budget.json),
the following are **projected GB/s**, not measured hardware rates.
The separate control now includes paged offline command overhead.
The interrupted column includes a full recheck of all survivors.

| Case | Separate | Combined | Interrupted | Repair link MB/s |
|---|---:|---:|---:|---:|
| Period 8, window | 8.388 | 7.975 | 9.056 | 364.0 |
| Same, online | 8.303 | 7.890 | 8.971 | 395.0 |
| Same, balanced | 8.274 | 7.859 | 8.937 | 403.4 |
| Same, window with one ready | 8.297 | 7.884 | 8.965 | 395.0 |
| Window, 16 earlier ranges paid | 8.388 | 8.311 | 9.392 | 364.0 |
| Window, 32 earlier ranges paid | 8.388 | 8.648 | 9.729 | 364.0 |
| Window, higher point rate | 13.628 | 13.215 | 14.296 | 364.0 |
| Unequal 19 | 7.728 | 7.612 | 8.681 | 391.7 |
| Period 8, 255 ranges, backlog 64 | 7.965 | 7.424 | 8.412 | 335.2 |

Equal-rate savings are conditional. On the distinguishing history
the combined estimate exceeds 8 GB/s after even the first heavy
range has been paid for separately (8.050 GB/s). The physical
credit cannot fix a direct-link miss. At normal seven-day return,
**both** the shifted full scrub and combined schedule fit the
bandwidth limits (7.039 / 7.276 GB/s). At day 26 full verification
after return requires 11.373 GB/s, but an independent split check
that starts with survivors before return also fits. With only
three days left, even targeted return requires 8.249 GB/s. A
return after the audit deadline yields no credit.

The timer is an independent veto. At the same range density,
2 PB projects to 347,222,222,223 ranges. One turn every 2 ms would
need **at least 1,149 lanes** for the seven-day repair even with no
service cost; 1 ms still needs 575. At the slowest local mean
repair step of 7,399 µs in the primary run, the corresponding
sensitivity was 5,397 lanes. No such deployment was measured.

### Regression controls

With automatic maintenance disabled, the first candidate missed the
8×32 concurrent width-eight throughput gate (1,192.36 → 1,096.52
commits/s, 8.04% fall against 8%). Two of three individual pairs
were faster; a nine-pair diagnostic passed but showed a 5.1% median
paired fall. Send frame length and body together, retaining the
absolute timeout over short and interrupted writes. Do not change
publication or durability. The final unchanged gates passed at
723 → 743 and 1,246 → 1,226 commits/s; commit p95 7,046 → 7,053
and 7,364 → 7,400 µs. Nine more pairs also passed at 724 → 733
and 1,240 → 1,246 commits/s. No general improvement is inferred.
Formatting, minimal and branches-only builds, all-feature all-target
Clippy and **1,981 tests in each of debug and release** passed,
none ignored.

## Sealed-window placement — 2026-12-16

Release operator `7706f48f742a` and checker `dff3fed41dd1` passed
**209/209** on both the default and alternate plans against the
respective v20 baseline. The prior operator `1647c0b40c0d` passed
198, failed `window.admission` and left ten unchecked on each plan.
The prior checker `bfc1c2c93112` passed all 198 on the new operator
on both. No earlier coverage was lost. The dashboard preserved all
22 earlier entries byte-for-byte and recorded both outcomes, reaching
**G01 135/135** and 24 entries. These are not the 49 joint checks.

The default 16-object fixture had 11,470 encoded bytes, eight odd
lengths and 22,956 coded bytes. Its busiest repair flows were 2,804 B
digest, 1,677 B balanced, 1,660 B online and 1,543 B window. Window
inspected 15 later ranges (10,541 B), with 108 range sightings
across 16 decisions and 58 trial edits. Both new modes replayed
1,216 locator bytes in four calls without reading a shard. The
checker rejected 34 altered reports, including a valid observation
from a different store, impossible charges, absent reset fields and
false replay results. `--against` rejected a false byte count before
creating work. Reload rejected a compact history entry whose cumulative
check count had been altered and the filename digest recomputed.

### What changes the repair peak?

Replay [the placement histories](#coded-slot-placement--2026-12-16)
using their original six-write packages. Each policy gets the same
sealed bytes and the same intentional backlog. The initial implementation
(`bcaedb6e379a`, runner `7a3a6134c3b2`) and the paged verifier
(`7706f48f742a`, runner `e4c7822af35a`) ran the ten full-backlog
cases in opposite policy orders. Every request fingerprint, manifest,
assignment, allocated shard total and link rate agreed. The later
runner charges a separate catalog walk and a partial-cut reserve
instead of repeatedly charging the same look-ahead at each decision.

These are **projections** at the [illustrative budget](../examples/pack-budget.json),
not network measurements. Triples are `balanced / online / window`.
The last column is the observed local upper bound on protection time
for `window`, including accumulation and restart, in the paged run.

| History | Ranges | Busiest link MB/s | Shared GB/s | Window ms |
|---|---:|---|---|---:|
| Prior churn miss | 16 | 288 / 360 / 360 | 6.611 / 6.617 / 6.688 | 440 |
| Second churn | 16 | 289 / 361 / 361 | 6.619 / 6.626 / 6.696 | 437 |
| Third churn | 16 | 288 / 288 / 288 | 6.612 / 6.619 / 6.689 | 432 |
| Period eight 4096/512 | 64 | 403 / 395 / 364 | 8.213 / 8.236 / 8.321 | 2,585 |
| Alternating | 63 | 324 / 318 / 313 | 6.900 / 6.909 / 6.982 | 3,865 |
| Burst | 37 | 315 / 326 / 315 | 7.082 / 7.096 / 7.170 | 1,645 |
| Ramp | 41 | 321 / 321 / 317 | 6.597 / 6.603 / 6.674 | 989 |
| [Unequal](../examples/placement-sizes.json) | 19 | 568 / 451 / 392 | 7.485 / 7.505 / 7.584 | 498 |
| Revisions | 24 | 197 / 197 / 197 | 4.666 / 4.672 / 4.721 | 650 |
| Period eight 4096/768 | 255 | 344 / 340 / 337 | 7.853 / 7.870 / 7.951 | 6,171 |

Both bandwidth limits admitted **8 / 8 / 9** of ten. Adding 5,000 ms
for protection admitted **7 / 7 / 8**. These histories informed the
experiment; they are not independent qualification samples.

The 19-range seed `e440a6e4ba72`, requests `1350848bb9e7`, manifest
`90875ea7bd7c` retained 170,496 logical B and 263,016 coded B.
The 20,623 B link allowance excludes all eight-row placements. The
three **actual** peaks were **29,275 / 23,243 / 20,194 B**. The
window masks were `7,11,11,11,13,14,14,12,0,3,10,3,6,14,11,5,13,4,9`.
They came within two bytes of the earlier full-hindsight witness.
No piece moved after publication. The maintenance lane made 29
provisional edits, previewed 114,370 B and spent 1,102 µs planning
outside the writer. Transfer writer totals were 35,736 / 35,463 /
35,225 µs. This does not establish a latency improvement.

Nine was the first crossing in the width sweep, **not** a sufficient
backlog. Of the modeled fixed drain sizes 1–19 only 19 crossed.
These four [real schedules](window-benchmark.md) distinguish them:

| Staged ranges per drain | Max local encoded B | Window peak B | Window MB/s | Observed max ms |
|---|---:|---:|---:|---:|
| 1, never paused | 33,285 | 23,243 | 450.8 | 31 |
| 9 | 74,800 | 21,719 | 421.2 | 313 |
| 18 | 126,423 | 21,211 | 411.4 | 479 |
| 19 | 131,496 | 20,194 | 391.7 | 498 |

The 1 ms negative control refused all three on delay, including
the bandwidth crossing. The final runner on a separate tier root
and one-range pages produced the same peaks, but the [high point
rate](../examples/point-heavy.json) needed 11.662 / 11.877 / 11.956
GB/s. Five invalid flag combinations failed before work creation.
The old operator withheld the comparison. The earlier `bench-placement`
protocol reproduced the original churn identity, peaks and rates.

### Audit and protection cost

On the longest history, repeatedly fetching every later proof
charged **665,328 B** per sample walk. The new catalog verifier read
42,496 B then 42,164 B, confirming 120 then 255 assignments. No
extra look-ahead or shard reads. With two route pages and the
2,656 B reserve, incremental audit work was **88,196 B**. Window's
shared projection fell **8.196 → 7.951 GB/s**. The other policies
also pay for the extra paged verification.

Staging all 255 incurred 1,463,275 local B and still missed 5 s in
all arms. With drains of 64, 64, 64 and 63, peak local backlog fell
to **367,278 B** and protection to 1,507 / 1,800 / 1,532 ms. The
window bill includes 1,394,565 preview B and seven extra starts
(127,556 external, 33,575 local and 51,004 route B). All fit, at
7.863 / 7.880 / 7.958 GB/s. Immediate service also fit for all
three, at 62 / 49 / 93 ms. The lighter 64-range sample still misses
shared even for its original digest placement. Do not increase
protection delay to improve a link estimate.

Across 31 generated comparisons (14 initial, 16 paged and one final
high-demand run), **192,564 degraded points and 1,116 ordered group
rebuilds** agreed. These include repeated histories. With groups 0
and 2 absent on private copies of each new mode, portable backups
verified, restored and audited identically on the prior operator
(120 transactions, 176,640 logical B including the tail). It refused
the two mapped catalogs themselves. Both recovery modes survived
seven interruption points per policy. Tests exercised all cuts
against partial coverage, rechecksummed inconsistent schedules, old
pins, concurrent growth and replay continuation after new transfers.

The unchanged width-eight gates passed: concurrent throughput 704 →
712 and 1,124 → 1,059 commits/s, commit p95 7,443 → 7,456 and
8,581 → 8,570 µs. The second **ungated serial** point p99 rose
8,376 → 12,077 µs. A separate nine-pair test of that shape gating
both modes found 8,798 → 8,957 µs, inside the unchanged 200 µs
noise band. Neither observation is a general speed claim. Formatting,
minimal and branches-only builds, all-feature all-target Clippy and
**1,935 tests in each of debug and release** passed, none ignored.

## Coded slot placement — 2026-12-16

Release operator `1647c0b40c0d` and checker `bfc1c2c93112` passed
**198/198** on the default and alternate plans. The prior operator
`5a2202afda5d` passed the first 188, failed `placement.admission` on
the unknown flag and left nine unchecked on both plans. The earlier
checker `50c42c468a71` passed 188/188 on the new operator for both.
The dashboard kept all 20 earlier entries byte-for-byte and added
both outcomes, reaching **G01 124/124**.

In the default fixture, sixteen single-position objects occupied
11,454 B including eight odd lengths. The digest control's derived
peak was 2,604 B, the cycle's 1,588 B and the byte-balanced policy's
1,675 B. The latter resumed from 6,303 B in eight routed objects,
reproducing the uninterrupted file assignments. All sixteen points
verified from groups 0 and 2 alone. The checker refused 27 altered
reports, including wrong hashes, coordinated counter changes,
malformed fields and extreme counts. `--against` rejected a single
altered digest before creating work. A rehashed dashboard entry
with an invented digest peak failed independent replay.

### Same bytes, different links

The [placement comparison](placement-benchmark.md) used operator
`802aaa6e497d` before the final help clarification. Measurement build
`40fc43aa072c` ran ten generated histories. Build `618684b4b8ae`
replayed all ten in the opposite policy order with their exact
six-write packages and the additional offline model. Every request
fingerprint, range manifest, peak and projected rate matched across
orders. The first row reproduces the earlier churn miss: seed
`e440a6e4ba72`, request digest `2b99b7037451`, sealed manifest
`85c0bf61b75d`, exactly **548,408 coded bytes**. The largest measured
direct flow fell **51,406 → 34,294 → 34,295 B**. No extra storage
channel, replica, compression gain or shorter history was assumed.

Rates below are projected decimal MB/s for the busiest replacement
link at the [illustrative 2 PB budget](../examples/pack-budget.json).
The paired shared columns in GB/s include stationary marker charges
for the mapped layouts. N is six-position ranges; page is repair
ranges per command. The final columns are models, not delivered
placements. The sixteen-pattern online control uses current and
past weights only. Hindsight knows the entire sequence.

| History (large/small B) | N / page | Digest | Cycle | Balanced | Shared: digest / mapped | Online 16 | Hindsight 16 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Churn 4096, prior miss | 16 / 8 | 432 | 288 | 288 | 6.580 / 6.590 | 360 | 360 |
| Churn 4096, fresh | 16 / 8 | 505 | 289 | 289 | 6.588 / 6.598 | 361 | 289 |
| Churn 4096, fresh | 16 / 8 | 504 | 288 | 288 | 6.581 / 6.591 | 288 | 288 |
| Period eight 4096/512 | 64 / 16 | 549 | 725 | 403 | 8.121 / 8.159 | 395 | 359 |
| Alternating 4096/1024 | 63 / 12 | 391 | 464 | 324 | 6.863 / 6.878 | 318 | 304 |
| Burst 4096/1024 | 37 / 7 | 458 | 351 | 315 | 7.032 / 7.053 | 326 | 308 |
| Ramp 8192/384 | 41 / 7 | 449 | 321 | 321 | 6.572 / 6.582 | 321 | 289 |
| [Unequal](../examples/placement-sizes.json) | 19 / 6 | 814 | 793 | 568 | 7.403 / 7.435 | 451 | 392 |
| Revisions 4096 | 24 / 8 | 362 | 197 | 197 | 4.639 / 4.650 | 197 | 230 |
| Period eight 4096/768 | 255 / 128 | 403 | 621 | 344 | 7.788 / 7.816 | 340 | 334 |

Both limits admitted **2 → 6 → 8 of 10** generated histories, not
twenty independent samples. The first, fourth, fifth, sixth and
eighth histories shared the old churn seed. Revisions used the
earlier steady-demand seed. With full 1.6 GB/s links all three
policies admitted nine: placement cannot fix the shared-channel miss.
The digest control beat the cycle on alternating sizes. Neither the
byte-balanced policy nor the hindsight heuristic always wins.

Across both orders each policy handled 1,102 ranges, 6,612 external
positions and 26,448 held-out points; 25,968 point calls overlapped
commit calls. All **119,016 degraded points** and **720 ordered group
replacements** matched. Per policy, coded lengths were 19,172,416 B,
allocated shard bytes 30,113,792, held-out shard reads 39,000,112 B
and replacement donor reads 115,034,496 B. Catalog files including
slack totaled 7,102,464 → 7,794,688 → 7,565,312 B. The extra durable
marker is 108 B per mapped catalog, **not** the difference in
filesystem lengths. Median per-run commit p95 was 2,651 → 2,815 →
2,501 µs, held-out p95 141.5 → 141.5 → 139 µs, and median worst
outage p95 88 → 86 → 95 µs. Aggregate live CPU was 596 → 605 →
599 ticks. These are local observations, not a throughput guarantee.

### A limit that scheduling cannot remove

The 19 unequal ranges retained 170,496 logical B. At 400 MB/s the
sample-equivalent capacity is 20,623 B per link. With eight parity
rows, the 16,643 B largest piece cannot share any link with the next
three (8,563, 8,562, 4,558 B). The only row avoiding that overlap is
the complement. Putting all three there would require 21,683 B.
Considering all cutoffs gives a lower bound of **21,201 B** (411.2
MB/s). The bound allowing all sixteen patterns is 19,281 B. One
independently checked assignment after five offline edits used
**20,192 B** (391.6 MB/s), versus 23,243 B for the online
sixteen-pattern rule. In range order the four-bit masks were
`7,14,10,7,2,12,13,9,0,12,14,11,1,13,13,6,11,5,14`.
The projection does not buy access to future sizes, publication
delay or free relocation.

The final release binaries also reproduced the original miss and
the unequal manifest. At the [higher point demand](../examples/point-heavy.json)
the latter required 11.234 / 11.550 GB/s shared, failing regardless
of link balance. Twenty-three malformed invocations were refused
before creating stores. A seed with the wrong history and an older
operator both withheld the comparison. The source package retained
its file digest. Existing `bench-code`, `bench-pack`, `bench-demand`
and `bench-proof` still passed against the previous operator.

The previous operator opened the digest control but refused three
mapped copies. With two groups absent on each mapped copy, the new
operator produced portable backups the old operator verified, restored
and audited exactly. Both recovery modes survived interruptions during
all four shard writes and on both sides of route publication. Tests
also rejected unassigned copies, corrupt metadata and a rechecksummed
misallocation preserving the total bytes.

Both unchanged width-eight concurrent gates passed with placement off.
Median throughput was 680 → 686 and 1,168 → 1,208 commits/s, commit
p95 7,191 → 7,244 and 7,536 → 7,340 µs. Neither serialized control
reported regressions. Formatting, minimal and branches-only checks,
all-feature all-target Clippy, and **1,877 tests in each of debug
and release** passed with none ignored. The 49 representative joint
checks remain separate.

## Shared proof lookups and publication — 2026-12-16

Release `5a2202afda5d` and checker `50c42c468a71` passed **188/188**
on both plans. Before the dashboard wording change the same checker
logic (`bd774331c113`) passed both plans too. The previous operator
`26d3bc2e298e` passed 177, failed `proof.admission` on the unknown
switch and left ten unchecked on both. The previous checker passed
177/177 on both with the new operator. The dashboard kept its 18
earlier entries byte-for-byte, recorded both outcomes and reached
**G01 114/114**. It refused 26 altered reports before creating history.
`--against` also rejected a changed adaptive length inconsistent with
the planning evidence. Changing both transient whole and saved bytes
and recomputing the history entry's filename digest still failed.

On the default dashboard fixture a dependent middle point read 2,870
anchor bytes and 131 child bytes with **either** policy. The verified
proof cost was 448 → 224 B. An adaptive last point used one record
and 3,095 frame bytes. On an unindexed copy the cache missed once
for 5,968 B, then verified both frames on one hit and credited 2,967 B.
After a private live copy's anchor was changed, a different independent
version still answered. The dependent read failed on its frame
checksum and the server exited with the recovery fence.

### Measured proof work versus modeled capacity

Thirteen [paired trials](proof-benchmark.md) each compared all five
layouts with and without sharing. The first eleven used operator
`e5e54ed2f2d4` and measurement build `775e60acc77b`, before the
publication change and checker hardening. All these measurements
use width **one** for publication. The 96-round skew run used the
release operator with `bd774331c113`; the final example used both
release binaries. Every arm observed held-out and tail queries
overlapping live commit calls.

| Generated trial | Rounds | Sweeps | Order |
|---|---:|---:|---|
| Middle, minimal | 2 | 4 | Forward |
| Example trace, separate tier root | 4 | 2 | Reverse |
| Middle, three placements | 24 | 16 | Forward, reverse, forward |
| Drift, three placements | 24 | 16 | Reverse, forward, reverse |
| Alternate | 255 | 3 | Reverse |
| Mixed, final quarter switched | 32 | 4 | Forward |
| Churn | 16 | 8 | Reverse |
| Skew, separate tier root | 96 | 4 | Reverse |
| Shipped example trace and point-heavy budget | 4 | 3 | Forward |

The two paths served 77,880 held-out reads **each**, of which 19,808
needed an anchor. Counts below sum the generated workload, not a
representative distribution. The 332 B charge includes the locator.

| Work | Separate | Shared |
|---|---:|---:|
| Verified catalog lookups | 97,688 | 77,880 |
| Visited proof bytes | 32,432,416 | 25,856,160 |
| Verified frames | 97,688 | 97,688 |
| Coded shard bytes | 245,343,536 | 245,343,536 |
| Extra canonical anchor bytes decoded | 87,186,536 | 87,186,536 |
| Points overlapping commits | 70,211 | 70,623 |
| Live server CPU ticks, 100/s | 1,951 | 1,968 |
| Repeated points on the same repaired files | 494,520 | 494,520 |
| Replay server CPU ticks | 3,403 | 3,392 |
| Replay wall seconds | 47.287 | 47.324 |

Proof visits fell **20.28%**, but shard bytes did not move. All
**199,080** degraded reads and **1,560** ordered group rebuilds matched.
The 255-round trial kept six hot positions out of 1,536. Its adaptive
window retained 4,096 of 13,260 observations, evicting 9,164. On its
planned layout, 6,120 held-out reads needed 3,072 anchors; sharing
reduced verified record bytes by 1,019,904 but held-out p95 rose
165 → 186 µs. No general speedup was demonstrated.

At the [point-heavy settings](../examples/point-heavy.json) (the
earlier input `3773c8eb6124` differs only by its final newline), the
first two placements of each future were restricted to CPU 0, the
third unrestricted. The comparisons held actual coded placement and
repair loads fixed. Both policies fit the 750 MB/s link screen.

| Future and dependent layout | Separate GB/s | Shared GB/s | Fits 8 GB/s |
|---|---:|---:|---:|
| Steady middle, planned | 8.107–8.118 | 7.775–7.786 | 0/3 → 3/3 |
| Switch to last, adaptive | 8.267–8.275 | 7.934–7.943 | 0/3 → 3/3 |

The other planner had no dependent hits in each case and fit without
sharing. The steady crossover rose from 0.596–0.599 to 2.185–2.201 GB/s.
The six dependent cases used 545 → 535 CPU ticks for 55,296 replay
points per path. Median per-run replay p95 was 116.5 → 114 µs;
under growth the corresponding point p95 was 214 → 217 µs. For
the [32-round mixed counts](#how-the-demand-prediction-fails) the
modeled preference switched from adaptive (7.817 vs 7.886 GB/s)
to planned (7.720 vs 7.762 GB/s). For churn, no read needed an
anchor: the 432 MB/s repair link still missed 400 MB/s on both
paths. Passing the model does **not** establish device bandwidth.

Thirteen invalid invocations were rejected before creating work. The
older operator produced a failed comparison with no winner. The
existing `bench-pack` and `bench-demand` contracts still ran against
that operator. The shipped example matched both input digests and
its saved report matched stdout.

### Publication and serial controls

The first width-eight check with sharing **off** failed: concurrent
eight-client commit p95 rose 7,826 → 10,288 µs with 64 publications
for 256 transactions on each side in every repetition. This does not
identify the source of the timing variation. Rather than change the
gate, the [writer](architecture.md#d031--close-the-publication-group-after-staging)
now admits ready requests during staging without waiting. Against
`26d3bc2e298e` the same three-pair gate passed both workloads:

| Concurrent workload | Commits/s | Commit p95 µs | Point p95 µs | Durable publications | Catalog B (both) |
|---|---:|---:|---:|---:|---:|
| 4 × 64 × 1 KiB | 693 → 712 | 7,276 → 7,270 | 99 → 91 | 128 → 127 | 462,848 |
| 8 × 32 × 2 KiB | 1,012 → 1,177 | 8,664 → 7,823 | 97 → 109 | 64 → 62 | 1,171,456 |

A separate nine-pair comparison used `a72bea569754`, the control
for the earlier serial flags. Both concurrent gates passed, with
neither throughput shift outside tolerance. In serial mode, median
publications fell 215 → 158 and 172 → 123. Throughput rose 431 → 543
and 419 → 566 commits/s. Four-client point p95 fell 4,450 → 3,757 µs;
eight-client point p95 was 7,706 → 7,391 µs. Median file lengths
were unchanged. This does not eliminate allocation variability.

On private copies of the six earlier and 18 new eight-client serial
catalogs, 285–286 pages were allocated at 4,096 B each. The two earlier
1,249,280 B files shrank by 90,112 and 94,208 B under forced offline
compaction. Across all 24 copies the resulting sizes were 1,155,072
or 1,159,168 B and every complete audit agreed with its original.
The larger files represent reclaimable slack, not growth in logical
history. Do not force compaction onto the ACK path.

Both recovery modes survived interruption before and after durable
commit with three followers admitted after the first position.
Refusal, exact replay, conflicting ID and uncertain-outcome tests
passed. So did formatting, minimal and branches-only checks, all-target
all-feature Clippy, and **1,821 tests each in debug and release** with
none ignored. The final dashboard label change also passed all 671
goals-package tests in both profiles. These are local regression
checks, separate from the 49 joint multi-PB checks.

## Demand-aware packing — 2026-12-16

Release `26d3bc2e298e` and checker `6a9015ec2168` passed **177/177**
on the default and alternate plans. The previous operator `a72bea569754`
passed the first 169 on both, refused `planned` at `packing.plan_modes`
and left seven unchecked. The v17 checker passed 169/169 on the new
operator for both plans. A copy of the 16-entry dashboard retained
every prior entry byte-for-byte and added the old and new outcomes:
**G01 103/103**. All 25 altered reports were rejected before creating
history, including coordinated gain, length, score and late-counter
changes. The inconsistent gain also failed `--against` before creating
work. An altered entry with a recomputed filename digest failed the
independent reconstruction of compact lengths.

The default three-version fixture stored 11,153 compact bytes and
8,604 independently compressed bytes. Greedy, planned and cold adaptive
saved 2,739 more. With 16 middle hits, adaptive instead saved 2,650,
reading one proven span for the middle and two for the last. Five
more hits changed the window but not the plan. The planner process
was killed after installation; explicit recovery, six exact retries,
disabled rebind and audits of all six histories agreed. Engine tests
also interrupted both sides of publication under both recovery modes,
and compared the planner with exhaustive matchings on 12,288 path
inputs under both scoring rules.

### Five policies under growth

The [demand benchmark](demand-benchmark.md) used `fa007164d85b`
before the final help clarification, except for the shipped example.
Measurement build `6f047e186c98` ran the eight named
profiles plus `middle` and `drift` in the opposite order. Each ran
16 rounds with 4,096-byte puts, repair pages of eight, 96 sealed and
six hot positions. Every policy in a trial restored one shared seed.
Fresh trials used new store identities. All but `weak-first` and
`churn` have the same request digest `15a197fd783d`. Per arm, 3,600
of 3,840 held-out point RPCs and 320 of 640 tail RPCs overlapped
commit RPCs. The last held-out mix and half of the tail reads were
intentionally outside that interval. All **28,800** two-group outage
answers and **600** ordered group rebuilds matched. The previous
operator audited all five policies for three trials and produced a
verified backup of the adaptive copy that the new operator restored.

| Policy | Coded file B | Allocated B | Donor B | Held-out shard B | Extra frame reads | Charged B with proofs | Fits both 2 PB screens |
|---|---:|---:|---:|---:|---:|---:|---:|
| Compact | 8,099,520 | 10,485,760 | 48,597,120 | 16,135,600 | 0 | 17,410,480 | 0/10 |
| Independent | 5,486,156 | 7,864,320 | 32,916,936 | 10,910,064 | 0 | 12,184,944 | 1/10 |
| Greedy | 3,979,716 | 5,505,024 | 23,878,296 | 11,537,152 | 2,240 | 13,555,712 | 9/10 |
| Planned | 3,921,680 | 5,505,024 | 23,530,080 | 11,141,344 | 1,856 | 13,032,416 | 8/10 |
| Adaptive | 3,951,276 | 5,505,024 | 23,707,656 | 11,141,392 | 1,280 | 12,841,232 | 7/10 |

Each proof-record visit costs 332 modeled bytes; these are **not**
measured disk transfers. Adaptive avoided 576 anchor decodes versus
planned (8,161,728 → 5,630,736 canonical bytes), yet the total shard
read difference was **+48 B**. Its 191,184 B charged advantage came
from 191,232 fewer proof bytes. It preserved at least 96.59% of the
maximum saving in each trial with a positive saving, above the 87.5%
guarantee. Aggregate hindsight score shortfalls were 543,255 greedy,
253,118 planned and 278,447 adaptive. These sums weight the generated
requests, not a representative distribution.

| Demand | Extra reads: planned → adaptive | Charged point B: planned → adaptive | Held-out p95 µs: planned → adaptive |
|---|---:|---:|---:|
| Middle | 384 → 0 | 1,393,536 → 1,218,288 | 178 → 129 |
| Skew | 384 → 0 | 1,394,064 → 1,218,864 | 174 → 148 |
| Alternate | 192 → 0 | 1,306,320 → 1,218,696 | 179 → 156 |
| Drift | 0 → 384 | 1,218,672 → 1,429,656 | 131 → 178 |
| Uniform | 128 → 128 | 1,276,208 → 1,276,208 | 154 → 154 |
| Blind | 384 → 384 | 1,394,976 → 1,394,976 | 166 → 146 |
| Weak first | 0 → 0 | 1,219,320 → 1,219,320 | 138 → 159 |
| Churn | 0 → 0 | 1,217,688 → 1,217,688 | 136 → 142 |
| Middle, reversed order | 384 → 0 | 1,394,376 → 1,219,152 | 180 → 156 |
| Drift, reversed order | 0 → 384 | 1,217,256 → 1,428,384 | 151 → 182 |

With uneven edits (`weak-first`), planned reduced coded bytes from
433,076 to 375,040 and charged point bytes from 1,742,616 to
1,219,320 versus greedy. But rehashing changed the peak repair link
from 398 to 444 MB/s, missing 400 even though the ideal floor fell
from 228 to 197 MB/s. With 1.6 GB/s links all four compressed policies
fit the illustrative 8 GB/s shared budget on every trial. No placement
or performance at PB scale was measured.

Greedy → planned → adaptive preparation totaled 86,048 → 103,681 →
107,798 µs; publication took 305,118 → 309,359 → 311,463 µs. Round
drains including the two tail queries totaled 4.159 → 4.129 → 4.119 s.
The server used 91 → 92 → 91 ticks at 100 ticks/s during live load;
peak resident samples were 8,408 → 8,476 → 8,472 KiB. Medians of the
ten commit p95s were 2,464 → 2,580 → 2,369 µs. Timing differences
even with identical layouts caution against treating these as wins.

### How the demand prediction fails

Leave the example budget unchanged except for **4.1 GB/s** of offered
point payload and **750 MB/s** links. For each future below use three
fresh 24-round runs: two restricted to CPU 0 in opposite orders, one
unrestricted. The first restricted pair used the measurement build,
the other four used the final checker. Each had 576 held-out points.
The fixed pre-seal trace was identical for the two futures.

| Held-out future | Planned shared GB/s | Adaptive shared GB/s | Fits both: planned → adaptive |
|---|---:|---:|---:|
| Still middle | 8.104–8.114 | 7.714–7.724 | 0/3 → 3/3 |
| Switch to last | 7.650–7.654 | 8.267–8.271 | 3/3 → 0/3 |

Independent missed the shared budget in all six. In two additional
32-round traces, read counts before sealing were `[16,16,32,32,0,0]`
and after sealing matched for 24 rounds, then switched to
`[16,16,0,0,32,32]`. With and without CPU affinity, adaptive retained
4,096 of 6,272 observations, evicted 2,176 and reduced 1,536 extra
frames to 512. Both planners fit the model. Those eight pressure
runs checked another 37,440 outage points and 480 rebuilds.

**Sensitivity, not measured proof reuse:** keep every measured shard
read but charge only one proof record per point in both policies.
Replace `point_bps` by `ceil((held_out_tier_bytes + 332 × points) ×
offered_rate / (4096 × points))`. For steady demand the modeled
crossover rises from about 0.60 to 2.19 GB/s. In all six 24-round
trials both planners would fit. In both mixed runs the preference
switches to planned (about 7.720 vs 7.762 GB/s). This motivates
[testing a shared lookup](campaign.md), not training on these traces.

The final checker also passed two-round 1 KiB and mixed-edit 8 KiB
cases with separate tier placement in the latter. There the 16 legal
links yielded ten selected, 53,735 bytes saved versus 44,394 greedy,
29,529 bytes of estimated read cost and 18,752 capped penalty units.
The shipped operator also passed the example trace in reverse order;
trace and budget digests agreed and stdout matched the saved report.
Together these **21 comparisons** checked **68,320 held-out points,
68,220 degraded points and 1,260 ordered group repairs**. Every arm
observed overlap and every adaptive result met the saving bound.
The three-policy `bench-pack` still passed. Seventeen invalid demand
invocations were refused before store creation.

With planning disabled, the previous checker passed both unchanged
width-eight concurrent gates (three repetitions). Median throughput
was 692 → 700 commits/s at 4 × 64 × 1 KiB and 1,083 → 1,012 at
8 × 32 × 2 KiB. Catalog sizes stayed at 462,848 and 1,171,456 bytes.
The **ungated serial** comparison flagged four-client point p95
(3,755 → 4,311 µs) and eight-client file size and expansion
(1,171,456 → 1,249,280 B). In the two slower point runs fewer
positions shared publication. The eight-client frame totals varied
by only 1,280 B. A five-pair old-binary self-comparison also produced
files up to 1,282,048 B. Neither observation disproves a regression;
do not claim a serial improvement. Formatting, minimal and branches-only
build checks, workspace all-feature all-target Clippy, and **1,790
tests each in debug and release** passed with none ignored. No
production latency, hardware independence, or representative joint
G01–G09 qualification follows from these local trials.

## Version packing — 2026-12-15

The v17 checker `9de855f825de` and release operator `a72bea569754`
passed **169/169** checks on both plans. `ee9da9141d59` passed all
160 older checks, failed `packing.admission` at the missing readiness
echo and left eight unchecked on each. The previous checker passed
160/160 on the new implementation. The dashboard retained its 14
earlier entries, added both results and reached **G01 95/95**. It
refused 15 altered reports, including coordinated changes to both
anchor totals and oversized frame lengths. `--against` also rejected
the inconsistent anchor totals before creating a work directory.

The final default fixture stored 25,905 compact bytes, 20,449 with
independent packing and 11,023 with six independent and six dependent
records. Anchors accounted for 10,213 bytes. The dependent point
charged exactly 1,834 bytes over two proven frames. All 25 answer
probes and 12 exact retries agreed. Process recovery, disabled rebind,
restore and audit preserved the history.

### Matched coded histories

The [three-way benchmark](packing-benchmark.md) used operator
`a45f95a55ea4` (before the final help clarification) and measurement
build `66c0d4b526fe`. All arms started with the same unsealed backup
within each row. Width is configured partition rows, not a guarantee
of that many frames per object. `N` is commits per half. Recovery pages
were 9 ranges for the first four rows, then 7, 5, 64, 16, 4 and 3.

| Shape / payload | N / keys / width | External positions | References | Coded bytes: compact → independent → temporal | Worst outage point p95 µs: independent → temporal |
|---|---:|---:|---:|---:|---:|
| Revisions 4 KiB | 96 / 2 / 4 | 192 | 96 | 1,622,704 → 1,100,500 → 588,056 | 80 → 107 |
| Churn 4 KiB | 96 / 2 / 4 | 192 | 0 | 1,622,704 → 1,099,672 → 1,099,672 | 92 → 76 |
| Shift 4 KiB | 96 / 2 / 4 | 192 | 48 | 1,622,704 → 1,098,252 → 842,612 | 80 → 110 |
| Printable 4 KiB | 96 / 2 / 4 | 192 | 0 | 1,622,704 → 1,374,608 → 1,374,608 | 93 → 86 |
| Revisions 128 B | 128 / 4 / 8 | 256 | 0 | 126,968 → 123,724 → 123,724 | 66 → 78 |
| Revisions 8 KiB | 64 / 3 / 16 | 119 | 51 | 1,978,500 → 1,318,596 → 772,760 | 97 → 146 |
| Singleton 1 KiB | 80 / 1 / 1 | 160 | 0 | 388,460 → 293,152 → 293,152 | 119 → 76 |
| Template 2 KiB | 64 / 3 / 16 | 128 | 0 | 109,680 → 58,828 → 58,828 | 90 → 73 |
| Revisions 2 KiB | 64 / 8 / 8 | 128 | 0 | 554,808 → 389,012 → 389,012 | 75 → 104 |
| Revisions 1,537 B | 49 / 1 / 3 | 96 | 32 | 321,336 → 231,084 → 167,096 | 114 → 110 |

Across 457 ranges and 1,655 positions per arm, all **29,790** outage
points matched and all **360** group recoveries with another group
withheld reconstructed the exact files. Physical coded lengths fell
9,970,568 → 7,087,428 → 5,709,520 bytes. The temporal arm was **19.44%
smaller than independent**, 42.74% smaller than compact-only. Allocated
file bytes were 16,252,928 → 12,009,472 → 10,272,768. Group replacement
donor reads totaled 59,823,408 → 42,524,568 → 34,257,120 bytes.
Aggregate repair command time was almost unchanged at 42.43 → 42.48 →
42.52 seconds. These totals weight the generated histories by their
actual bytes. They are not a workload distribution or latency gate.

The win has a cost. Preparation took 44,710 → 86,875 → 119,836 µs
across these histories. The 227 references added 728,179 stored anchor
bytes and 1,125,449 canonical bytes of anchor decoding per full point
pass. Point spans plus modeled proof touches were 5,475,502 →
4,034,718 → 4,137,528 bytes. At 4 KiB with small edits, referencing
saved **46.56%** versus independent but raised charged point bytes
**6.98%**. Coded reads of the bodies alone rose 545,800 → 562,440 B.
Churn, singletons and no same-range predecessor yielded **no** extra
storage savings. A separate 32-position one-byte history kept every
original compact winner, emitted no new marker and reopened on the old
operator. The old operator rejected status, audit and backup of both
packed 4 KiB revision copies without producing a package.

### Provision is an input, not a product guarantee

At the [illustrative 2 PB budget](../examples/pack-budget.json),
compare **8 GB/s shared and 400 MB/s per link**. Rates are modeled
from the complete measured inventories, not measured device rates.
The shared bill includes anchor proof touches and physical coded
point reads. The reduced link columns reflect rehashed placement.

| Shape / payload | Shared GB/s: compact → independent → temporal | Peak MB/s: independent → temporal | Temporal even-split floor MB/s |
|---|---:|---:|---:|
| Revisions 4 KiB | 9.603 → 6.608 → 3.744 | 410 → 258 | 155 |
| Churn 4 KiB | 9.603 → 6.603 → 6.603 | 554 → 554 | 289 |
| Shift 4 KiB | 9.602 → 6.595 → 5.166 | 457 → 297 | 221 |
| Printable 4 KiB | 9.607 → 8.184 → 8.184 | 602 → 602 | 361 |
| Revisions 128 B | 20.499 → 20.053 → 20.053 | 1,171 → 1,171 | 780 |
| Revisions 8 KiB | 9.398 → 6.345 → 3.881 | 592 → 270 | 164 |
| Singleton 1 KiB | 11.605 → 8.981 → 8.981 | 472 → 472 | 370 |
| Template 2 KiB | 2.085 → 1.210 → 1.210 | 93 → 93 | 46 |
| Revisions 2 KiB | 9.922 → 7.070 → 7.070 | 460 → 460 | 307 |
| Revisions 1,537 B | 10.299 → 7.540 → 5.645 | 567 → 468 | 234 |

Both screens admitted **1 → 1 → 4** histories. Full 1.6 GB/s links
instead admitted **1 → 7 → 7**. Two further fresh runs each of the
4 KiB revision and shift profiles with `e0a9724219c2` brought the
total to three placements each. Independent peaks were 410–482
and 409–482 MB/s, temporal peaks 219–258 and 297–360 MB/s respectively.
Every temporal run of both profiles fit the two illustrative limits;
none of their independent controls did. This is not a bound for new
identities or new records. There is no evidence here of independence
between real sites, durable cross-site decisions or representative PB
qualification.

The final checker also exercised an explicit, digest-bound sensitivity
at 2 PB with 4.1 GB/s offered point payload, 750 MB/s links and the
other example values unchanged. For 128 revisions of 4,033 bytes, two
keys, width eight, `--tier-work` separate, the shared bills were
13.972 → 9.705 → 7.118 GB/s. Compact-only renewal alone exceeded the
budget. Independent packing missed on foreground demand. Temporal
packing fit the byte model, not a CPU or latency target. Nine invalid
profile and benchmark invocations were refused before store creation.

With the new flags omitted, both unchanged width-eight concurrent
performance gates passed. Median 4 × 64 × 1 KiB throughput was
525 → 663 commits/s and 8 × 32 × 2 KiB was 1,030 → 1,161; catalog
lengths were unchanged. Do not attribute timing variation to disabled
packing. Both recovery modes survived interruption either side of
the route switch. Tests also rejected rechecksummed cross-range links,
chains, malformed and concatenated streams and damaged anchors.
Formatting, minimal and branches-only checks, all-feature all-target
Clippy and **1,763 tests in each of debug and release** passed with
none ignored.

## Coded tier and replacement channels — 2026-12-15

The final v16 checker `8a8488e12ea5` passed **160/160** with operator
`ee9da9141d59` on default and alternate plans. On both plans the
previous operator `14547f101867` passed 151, failed `tier.code_admission`
on the unsupported option and left eight unchecked. The previous
checker passed 151/151 on the new implementation. The dashboard kept
its first 12 entries and added both outcomes, reaching **G01 86/86**.
It rejected 14 altered reports, including oversized counts and assigning
unchanged read charges to the wrong slots. `--against` also refused
the false assignment before creating a work directory.

The default fixture's four full objects totaled 4,661 bytes. The
16 pieces cost 9,328 bytes in both seed and direct placement. The
six outages had 24 exact answers, 48 piece reads, 32 missing attempts
and 27,984 bytes read. Four fault probes used 11 reads and rejected
seven combinations. Replacing group 0 with group 1 withheld read
4,664 bytes, wrote 2,332 and verified 2,332. The healthy scrub read
9,328 and wrote none.

The [four-group comparison](code-benchmark.md) ran release operator
`d204f0f1739a` with benchmark build `fa36706ae26a`. Each arm restored
the same seed, added the same live writes and used compact sealing and
frame proofs. Verification matched 395 logical ranges, 1,079 external
positions and all 1,580 assigned coded pieces against the original
objects. Nine positions at 8 KiB and two at 1,537 bytes remained local.
Recovery page widths in table order were 5, 7, 16, 64, 1, 9 and 1.

| Payload / width | External rows / ranges | Stored B, triple → coded | Allocated B, triple → coded | Live commit p95 µs | Worst outage point p95 µs |
|---|---:|---:|---:|---:|---:|
| 8 KiB / 16 | 119 / 17 | 2,965,632 → 1,977,088 | 3,133,440 → 2,228,224 | 4,722 → 5,142 | 92 → 126 |
| 128 B / 8 | 256 / 32 | 186,072 → 124,048 | 393,216 → 524,288 | 5,877 → 5,206 | 44 → 64 |
| 2 KiB / 16 | 128 / 8 | 828,168 → 552,112 | 884,736 → 655,360 | 4,468 → 4,716 | 57 → 70 |
| 1 KiB / 1 | 256 / 256 | 927,960 → 618,640 | 3,145,728 → 4,194,304 | 5,671 → 5,344 | 59 → 69 |
| 1 B / 16 | 32 / 2 | 10,440 → 6,960 | 24,576 → 32,768 | 4,720 → 4,520 | 61 → 119 |
| 4 KiB / 4 | 192 / 48 | 2,430,600 → 1,620,400 | 2,949,120 → 2,359,296 | 5,254 → 6,240 | 72 → 85 |
| 1,537 B / 3 | 96 / 32 | 480,168 → 320,176 | 786,432 → 524,288 | 5,697 → 5,653 | 125 → 145 |

External body length fell **7,829,040 → 5,219,424 bytes** (33.33%).
Allocation fell **11,317,248 → 10,518,528** (7.06%); four files instead
of three increased allocation on three histories. There were **6,474
exact degraded points per arm**, 42 two-group outages per layout.
The coded reader made 12,948 shard reads and skipped 8,632 missing
locations. It read 15,443,352 bytes versus 15,442,584, including
rounding at odd boundaries. No answer required a whole-object fallback.
Each pass also checked exact retry, replay and audit. The coded
layout's worst outage p95 was higher in all seven comparisons.

All **84 ordered group rebuilds per layout** succeeded with another
group withheld. Writes fell 23,487,120 → 15,658,272 bytes, and read-back
fell by the same amount. Donor reads **rose** 23,487,120 → 31,316,544.
In the 1 KiB case the 12 walks took 16.79 → 22.23 seconds, despite
one catalog walk per loss rather than two. At 1,537 bytes the walks
took 7.41 → 5.48 seconds. These local, short, fixed-order observations
do not establish a latency or repair-time win.

### Shared and dedicated capacity

**Planning only**, in decimal GB/s at 2 PB. Include growth, proof and
locator costs, scan, point reads, 30-day audit and seven-day replacement.
The split moves only writes and verification of the replacement onto a
separate channel. The link columns show slot-to-slot donor traffic.

| Payload | Shared, triple → coded | Coded online + target | Peak link, triple → coded | Coded ideal link floor |
|---|---:|---:|---:|---:|
| 8 KiB | 12.568 → 9.391 | 6.038 + 3.353 | 0.789 → 0.690 | 0.419 |
| 128 B | 27.700 → 20.060 | 13.801 + 6.259 | 1.176 → 1.369 | 0.782 |
| 2 KiB | 13.157 → 9.887 | 6.405 + 3.482 | 1.306 → 0.871 | 0.435 |
| 1 KiB | 14.438 → 11.550 | 7.648 + 3.902 | 0.473 → 0.572 | 0.488 |
| 1 B | 1,972.863 → 1,364.755 | 1,005.132 + 359.623 | 359.623 → 179.812 | 44.953 |
| 4 KiB | 11.919 → 9.588 | 6.181 + 3.407 | 0.639 → 0.603 | 0.426 |
| 1,537 B | 13.716 → 10.261 | 6.673 + 3.588 | 0.673 → 0.673 | 0.448 |

Neither layout passed the original **8 GB/s** shared screen. Adding
an independent **4 GB/s** target channel and assuming **1.6 GB/s**
links admitted five coded cases and no triples. Pooling the same total
12 GB/s instead would admit the same five and one triple. The original
rate and split decisions held at 10 and 50 PB with proportionally
increasing provision and fixed foreground demand. With all donor links
reduced to a quarter, neither layout fit, even at the higher total.
The coded link floor alone rules out all seven. No independent channel
or multi-site failure behavior was established by these directories.

The equal-total control and explicit eight-link lower bound were
calculated from the measured bills and then added to `bench-code`.
The final release pair also ran a separate `--tier-work` comparison
on 144 × 4,095 bytes, width nine and five ranges per repair page.
All 864 outage points and 12 ordered recoveries per arm matched.
The 16 ranges fell from 1,817,688 to 1,211,824 stored bytes. At
2 PB the model required 9.557 GB/s shared or 6.159 + 3.398 GB/s
split; the peak link required 743 MB/s against a 425 MB/s ideal
floor. This run is not part of the seven-history totals.

### Replay of the previous 4 KiB inventory

Checked every original triple against its digest, copied one of each
to a private single tier, and seeded a new coded binding in six pages
on a copy of the preceding catalog. The 48 objects required 810,200
source bytes and 1,620,400 bytes of writes and read-back each. A scrub
read all 1,620,400 bytes and wrote none. The 8,832 proof bytes were
unchanged. With groups 0 and 2 absent the audit still matched, and
the previous operator `14547f101867` verified and restored a 2,428,928
byte portable package and audited the same 192 transactions.

Rebuilt group 1 with group 0 withheld, one range per command. The
survivors supplied exactly 810,200 bytes for 405,100 written and as
many verified. Every restored file matched the removed one. Slot 7
supplied slot 2 with exactly the predicted 143,472 bytes, equivalent
to **603,287,309 B/s** at the projected scale. This checks placement
accounting, not link throughput.

The codec test checked all six bases on every input byte pair. Process
aborts after one, two, three or four staged shards left the old route;
restart reverified the staged files in both recovery modes. Other tests
changed a shard before publication, interrupted repair, withheld all
valid donors, changed proof sources, tested an unassigned sibling,
and kept branch pins, search, retries and an outstanding delivery
through outages, new hot writes, proof backfill and restore.

With coding disabled, both unchanged width-eight concurrent performance
gates passed against `14547f101867`. At 4 × 64 × 1 KiB throughput was
732 → 728 commits/s and commit p95 7,116 → 7,078 µs. At 8 × 32 × 2 KiB
these were 1,097 → 1,186 commits/s and 8,070 → 7,714 µs. Median file
lengths were unchanged. These short samples do not attribute a speedup
to the disabled code path.

The final operator differs from the timed operator only in help text.
Formatting, minimal and branches-only checks, all-target all-feature
Clippy and **1,729 tests in each of debug and release** passed with
none ignored. The 49 multi-PB qualification checks remain separate.

## Compact sealing and balanced repair — 2026-12-15

Release checker `b5448f577535` passed **151/151** on both the default
and alternate plans against `14547f101867`. The prior operator
`130405d85414` passed 142, refused `--donors` at `tier.pool_balanced`
and left eight unchecked on each. The v14 checker still passed 142/142
on the new binary. The dashboard retained its first ten entries, added
both outcomes and ended at **G01 77/77**. It refused 13 altered reports,
including inconsistent classification with the same transaction count,
an oversized charge, wrong carried load and a different recovery member
from the pool inventory. `--against` also refused the last mismatch.

On the default history, 12 frames in four ranges fell from **4,245 to
1,572 bytes** with 3,753 canonical bytes charged on both paths. The
alternate run went from 4,305 to 1,572. The 27 pinned answers, retries,
kill/recovery, disabled restart, verified portable restore and audits
agreed. A forced second donor failed its hash on a 1,109-byte object;
both that read and the successful alternative were charged. The
previous release audited the original 128-position pool exactly like
the new release on the compact copy. It refused status, audit and
backup of the compact layout and created no package.

The [layout comparison](layout-benchmark.md) used the same release
pair of checker and operator. Each arm restored a common seed, then
appended as many live puts with interleaved reads of the seed. The
second column counts only the externally placed positions and objects.
The 8 KiB history retained nine more positions locally. The page limits
were 16, 7, 5, 64, 1 and 9 ranges respectively.

| Payload / width | Positions / ranges | One copy B, original → compact | Three copies allocated B, original → compact | Live commit p95 µs | Pinned point p95 µs |
|---|---:|---:|---:|---:|---:|
| 2 KiB / 16 | 128 / 8 | 304,640 → 276,056 | 983,040 → 884,736 | 5,156 → 4,147 | 119 → 117 |
| 128 B / 8 | 256 / 32 | 119,152 → 62,024 | 393,216 → 393,216 | 5,259 → 5,308 | 103 → 93 |
| 8 KiB / 16 | 119 / 17 | 1,015,222 → 988,544 | 3,133,440 → 3,133,440 | 5,251 → 4,775 | 155 → 144 |
| 1 KiB / 1 | 256 / 256 | 365,936 → 309,320 | 3,145,728 → 3,145,728 | 5,361 → 5,361 | 101 → 94 |
| 1 B / 16 | 32 / 2 | 10,502 → 3,480 | 49,152 → 24,576 | 6,155 → 4,798 | 84 → 62 |
| 4 KiB / 4 | 192 / 48 | 852,608 → 810,200 | 2,949,120 → 2,949,120 | 5,355 → 5,219 | 111 → 105 |

The independent encoder matched **983/983** replacements. One-copy
bytes fell 2,668,060 → 2,449,624 (8.19%); triplication saved **655,308
encoded bytes** but just **122,880 allocated bytes** (1.15%). The
repetitive LZ4 winner in the engine tests stayed byte-identical. Compact
preparation took longer on all six histories, e.g. 2,876 → 5,965 µs
total at 4 KiB. On that history writer time was 84,444 → 86,276 µs
and the worst outage point p95 was 58 → 75 µs. These are single
original-then-compact runs, not evidence of faster commits.

Across 72 two-pair outages, **11,796/11,796** historical points
matched in 19,660 attempts, with 5,898 failovers. All 192 selective
walks passed, 178 with nonempty losses. Each charged the lost size
once for donor reads, again for writes and again for read-back. On
the same objects, balancing lowered the target's peak donor load in
68 of 96 comparisons, tied in 27 and **increased it once**. It does
not guarantee an optimal assignment or a faster rebuild. On compact
8 KiB ranges, eight walks took 587 → 606 ms despite a lower peak.

### Two-petabyte planning sensitivities

All rates below are decimal, **modeled**, not measured. For the
same seven-day replacement and 30-day audit, compare 8 GB/s shared
and 400 MB/s per reduced donor link. Member and pair columns include
audit, donor, write and read-back. Each donor column compares first
versus balanced on **one immutable placement**. The final column adds
the illustrative shared growth, relocation, point and scan charges
to the compact single-member case.

| Payload | Member GB/s, original → compact | Original donor MB/s | Compact donor MB/s | Compact pair GB/s | Compact member with traffic GB/s |
|---|---:|---:|---:|---:|---:|
| 2 KiB | 9.897 → 10.273 | 1,441 → 961 | 871 → 870 | 12.885 | 11.624 |
| 128 B | 27.569 → 13.178 | 1,881 → 1,502 | 783 → 781 | 19.633 | 15.876 |
| 8 KiB | 9.096 → 7.673 | 608 → 405 | 789 → 395 | 11.224 | 8.960 |
| 1 KiB | 9.399 → 7.533 | 487 → 361 | 412 → 274 | 12.151 | 9.035 |
| 1 B | 4,015.522 → 1,330.605 | 543,568 → 543,568 | 179,812 → 179,812 | 1,330.605 | 1,508.353 |
| 4 KiB | 7.663 → 7.495 | 523 → 373 | 568 → 426 | 11.115 | 8.806 |

Two compact histories passed both isolated member screens, versus
one original with balancing. **None** fit both with foreground work
at 2 PB. The 1 and 8 KiB compact cases fit that single-member
sensitivity at 10 and 50 PB only with fixed foreground demand and
linearly increasing provision. No compact pair fit the shared floor.
Holding 4 KiB routes fixed predicted 355 MB/s with balancing; the
actual rehashed layout needed 426. At 2 KiB, shrinking the objects
increased the largest member from 190,438 to 207,032 bytes. The
sampled 128 B compact helper subsets alone require at least 489 MB/s.
Do not treat average placement, a lucky digest or one service mix as
a bound for an organisation's history.

### Shutdown cost and unchanged performance gates

With compact sealing off, an intermediate build `cdb53cddda6c`
failed the width-eight four-client file-size and amplification gates:
647,168 → 1,056,768 bytes. The larger length also appeared on controls.
Packing copies of the same 24 catalogs demonstrated reclaimable free
pages. The final operator checks small catalog slack after clean drain.
On paired copies of all 12 concurrent catalogs, alternating the order
of `--no-trim` and default, the total file length fell **18,030,592 →
9,715,712 bytes**. Median time from invoking `stop` through exit rose
**57.625 → 120.524 ms**. Each pair returned identical 256-transaction
audits. This is a real shift in cost, not free savings on the ACK path.

The final matched-width plan passed both unchanged concurrent gates
against `130405d85414`. At 4 × 64 × 1 KiB, median throughput was
722 → 683 commits/s, commit p95 7,175 → 7,355 µs and file length
1,056,768 → 462,848 bytes. At 8 × 32 × 2 KiB these were 1,053 →
1,034 commits/s, 8,149 → 7,819 µs and 2,109,440 → 1,171,456 bytes.
The ungated serial comparison regressed in four-client throughput
and point latency and in eight-client point p99. Close time is not
included in throughput. No tolerance, width or denominator changed.

Engine tests also aborted immediately before and after the compact
publication in both recovery modes and after page packing before a
clean close. Old snapshots, a concurrent tail, indexed branch pins,
pending deliveries, mixed codecs, checksummed malformed frames,
unmarked frames, corrupt donors and backup hydration were exercised.
Formatting, minimal and branches-only builds, all-feature all-target
Clippy and **1,677 tests each in debug and release** passed with none
ignored. This is local generated evidence, not joint qualification.

## Rotated tier pools — 2026-12-15

The [v14 checker](goal-framework.md#local-store-regression-check-store)
`00583a62ab43` passed **142/142** on default and alternate plans
with operator `130405d85414`. The previous operator `4a65cc0d58d8`
passed 136, failed `tier.pool_admission` and left five unchecked on
both. The v13 checker still passed 136/136 on the new operator.
The dashboard preserved all eight previous entries, recorded both
outcomes and reached G01 **68/68**. It rejected six altered reports.
`--against` also rejected a coordinated change to object lengths
and byte charges that contradicted the earlier frame inventory.

On the default fixture, four objects of 4,637 bytes total required
13,911 bytes of writes and as much verification. A bad first copy
cost 1,100 rejected bytes before the next verified successfully.
The six outages preserved all 162 answers and required exactly 150
failovers and 200 missing attempts. No unassigned sibling was used.

The [placement comparison](pool-benchmark.md) used operator
`a8e12492b547` and isolated goals build `a6e770190d47` with the
previous `check-store` module. Five generated histories, each with
six paired directory outages, gave **4,650/4,650 exact historical
points**. Of 7,750 attempted member reads, 2,325 successful lookups
used another member. Every outage also passed exact retry, feed
replay and audit. The unpaired placement model lost some bytes in
19/30 cases on those same inventories. This is not a claim about
failure probability. The engine tests also kept old branch pins,
an outstanding delivery and new hot writes through all six outages.

| Payload / rows | Positions / objects | One copy B | Largest member B | Share | Full / largest rebuild ms | Point p95 µs single / pool / worst outage |
|---|---:|---:|---:|---:|---:|---:|
| 2 KiB / 16 | 128 / 8 | 304,460 | 228,352 | 75.0% | 80.309 / 59.381 | 53 / 43 / 79 |
| 128 B / 8 | 256 / 32 | 119,116 | 70,760 | 59.4% | 284.881 / 169.093 | 40 / 53 / 54 |
| 8 KiB / 16 | 119 / 17 | 1,014,923 | 597,040 | 58.8% | 162.751 / 121.345 | 88 / 85 / 98 |
| 1 KiB / 1 | 256 / 256 | 367,180 | 162,052 | 44.1% | 1,784.037 / 803.251 | 37 / 47 / 56 |
| 1 B / 16 | 16 / 1 | 5,226 | 5,226 | 100% | 18.204 / 15.005 | 225 / 120 / 99 |

Rows are configured widths. The 8 KiB run had nine local positions
outside the external point pass. Page bounds were 64, 7, 5, 64 and 1
catalog ranges. The 40 member walks included 35 nonempty losses and
five empty members on the last history. Each paid exactly the lost
length once in donor reads, once in writes and once in read-back;
the full-copy control paid the same three charges on the entire
external length. Every member inventory matched after each rebuild.
Timings are single observations with local files, not repeated latency
gates. The 256-object case retained 1,101,540 bytes in three copies but
occupied 3,145,728 allocated bytes. Small objects are not free.

| Payload | Raw member GB/s | Raw pair GB/s | Encoded member GB/s | Busiest donor GB/s |
|---|---:|---:|---:|---:|
| 2 KiB | 9.756 | 12.235 | 11.330 | 0.961 |
| 128 B | 8.208 | 10.686 | 29.838 | 1.508 |
| 8 KiB | 8.151 | 10.485 | 8.486 | 0.810 |
| 1 KiB | 6.693 | 9.910 | 9.375 | 0.452 |

These are **2 PB planning sensitivities**, not measured rates. The
one-byte boundary case cannot reduce the loss share. The raw model
uses actual placement fractions but no representation overhead. The
encoded sensitivity charges external bytes per retained payload byte,
not catalog, search, backup or foreground work. Only the 1 KiB row
fit the 8 GB/s raw single-member budget; none fit at observed expansion.
Each busiest encoded donor exceeded the 0.4 GB/s reduced link. The
small samples are sensitive to the generated store identity. The
result rejects a guarantee from average balance, not all placements.

The integrated release comparison on 192 × 4 KiB, width four and
nine ranges per recovery call, produced 48 objects totaling 852,620
bytes and 144 copies. All 1,152 degraded points and eight rebuilds
passed. The largest member held 426,290 bytes. At observed expansion
the single-member screen required **7.887 GB/s**. This leaves only
113 MB/s before other service work and the busiest donor needed
448 MB/s against a reduced 400 MB/s link. The sixth history therefore
does not reverse the joint decision.

Aborting after one, two or three stage publications in each recovery
mode left the old route intact. Restart verified and reused only
already staged files. Changing any one before installation prevented
route publication. Tests exercised damaged frame and whole attempts,
changed bindings, exhausted donors, selective rebuilds that skipped
unrelated bodies and backup with two pairs absent.

The final operator `130405d85414` also migrated a copy of the preceding
renewal trial (64 transactions, 32 external positions) from its single
tier in four pages. The 16 originals retained their digests. A full
scrub verified 48 copies without writing; the 1,792 proof bytes were
unchanged. With slots 0, 1, 4 and 5 offline, audit still agreed.
The preceding operator verified and restored the 315,392-byte
portable package and audited the same history without a tier.

The first pool-disabled width-eight check missed the four-client
throughput tolerance (736 → 663 commits/s). Two candidate runs formed
only groups of two; the controls mixed scalar and larger groups.
After removing the second head read and redundant intermediate header
writes, both unchanged concurrent gates passed against `4a65cc0d58d8`:
724 → 693 and 1,000 → 930 commits/s. The non-gated serialized catalog
lengths grew from 679,936 to 1,056,768 and from 1,273,856 to 2,109,440
bytes. Do not attribute all variation to the code change. A dedicated
test reopened an eight-write group above an external pool prefix and
checked every receipt, time cut, text result and the final header.

Formatting, minimal and branches-only checks, all-target/all-feature
Clippy and **1,643 tests in each of debug and release** passed with
none ignored. The generated workloads do not establish production
placement, power-loss guarantees or multi-PB capacity.

## Tier renewal — 2026-12-15

The [v13 checker](goal-framework.md#local-store-regression-check-store)
`12a3045df795` passed **136/136** on default and alternate plans with
operator `4a65cc0d58d8`, adding eleven checks without regression or
lost coverage. On both plans the previous operator passed 125, failed
`tier.mirror_admission` on the new RPC and left ten unchecked.
The dashboard grew from six to eight entries, ending at G01 **62/62**.
It rejected six altered reports, including a coordinated byte-count
change that contradicted the first backfill length. `--against` also
rejected that input.

On the default probe the first bind copied 1,094 bytes and the next
copied the outstanding 3,519. A healthy sweep read 9,226 bytes with
no writes. Three separate renewal cases created four missing mirror
objects and repaired two primary and six mirror files. In the paired
missing and corrupt cases, shared verification charged 20,715 read
bytes against 25,241 with explicit donor rereads. All 27 answer
probes matched. The integrated release benchmark also passed three
repetitions on 96 × 1 KiB with a separate donor directory. Rebuilding
the 12-object prefix cost 391,854 versus 261,236 read bytes and
130,618 written bytes. The live repair arm restored ten objects but
its median commit p95 rose from 3,888 to 5,830 µs versus protection off.

The [recovery comparison](repair-benchmark.md) exercised release
operator `4a65cc0d58d8` with an isolated benchmark build
`aaab03883479` retaining the preceding `check-store` module.
All four workloads ran three alternating offline pairs and three
rotations of the three foreground arms. Each arm started from a
byte-checked catalog copy and a common donor inventory. All 24
rebuilds produced exactly the original object digests. A separate
healthy recheck wrote zero bytes. Feed replay and audit agreed with
the generated history. An old binary without `repair-tier` and a
fixture without an interior range both failed without medians.

| Payload | External positions / ranges | Pages | Separate read B | Shared read B | Written B per arm | Separate / shared ms |
|---|---:|---:|---:|---:|---:|---:|
| 2 KiB | 128 / 8 | 1 | 914,532 | 609,688 | 304,844 | 71.755 / 71.246 |
| 128 B | 256 / 32 | 5 | 358,884 | 239,256 | 119,628 | 268.236 / 267.649 |
| 8 KiB | 119 / 17 | 4 | 3,045,126 | 2,030,084 | 1,015,042 | 381.685 / 410.913 |
| 1 KiB | 32 / 16 | 6 | 133,710 | 89,140 | 44,570 | 247.732 / 252.932 |

Sharing verification saved **one third of the logical reads** in
this full-loss comparison: one donor read plus one target read-back
instead of those two reads and a separate donor verification. The
control actually read the donor separately. This is not a one-third
reduction in all I/O, nor a win over a repairer already sharing that
work. The 8 KiB run was slower despite the byte savings. All used one
local filesystem. Timings include opening the catalog per page.

### Foreground writes, intact historical reads and missing objects

Medians in **off / verify / repair** order. The repair arm lacks
every interior object at startup, but not the endpoints being queried.
The other two arms have an intact primary. Each live arm writes one
new namespace of the same size as the original seed and serves an
old point after each commit. The full history is checked after drain.

| Payload | New writes | Commits/s | Commit p95 µs | Point p95 µs | Repairs during load / total |
|---|---:|---:|---:|---:|---:|
| 2 KiB | 128 | 278 / 281 / 326 | 5,476 / 4,628 / 4,687 | 121 / 133 / 112 | 6 / 6 |
| 128 B | 256 | 411 / 424 / 388 | 3,938 / 4,049 / 4,674 | 122 / 126 / 144 | 30 / 30 |
| 8 KiB | 128 | 165 / 176 / 174 | 8,230 / 8,088 / 8,713 | 173 / 176 / 173 | 15 / 15 |
| 1 KiB | 32 | 266 / 256 / 266 | 6,980 / 6,513 / 6,608 | 100 / 149 / 173 | 2 / 14 |

Widths were 16, 8, 16 and 2; offline page limits 16, 7, 5 and 3.
The 8 KiB seed left nine local positions. With 5 ms job spacing the
2 KiB repair arm wrote 228,626 bytes and completed 7–9 sweeps before
the post-load observation. Its median protection charge was 4,877,504
read bytes versus 303,616 pinned point bytes. With 40 ms spacing in
the short 1 KiB run, 33,442 bytes remained to repair and the median
drain took another 635 ms. Normal throughput can conceal substantial
repair debt. No missing key was served speculatively.

Crash tests aborted during staging, after rename and after directory
sync, for both first creation and replacement in both recovery modes.
Retry reused the verified stage or the installed file without rewriting
it. A foreign stage, changed donor, directory swap, damaged catalog
proof, shared link and two bad copies were refused. The worker
published a verified file while the publication lock was held by
another thread. With no donor it stopped and fenced the next write.
The live service tests preserved a writable branch, an unacknowledged
delivery, pinned reads and an exact retry across protection and repair.
The preceding operator audited a rebuilt 128-position primary with
4,928 durable proof bytes intact. It also audited all 64 positions
after a portable restore of the short live repair arm, without either
external directory.

The v12 checker retained **125/125** on this operator. Both concurrent
width-eight comparisons with protection disabled passed unchanged
thresholds against `5ae6e44172d6` (713 → 710 and 1,055 → 1,082
commits/s). Formatting, minimal and branches-only checks, all-target
all-feature Clippy and **1,598 tests in both debug and release** passed
with none ignored. These figures do not qualify independent media, site
failure, power-loss safety or continuous multi-PB operation.

## Automatic tier reads — 2026-12-15

The [v12 checker](goal-framework.md#local-store-regression-check-store)
`7d0815bc0fdf` passed **125/125** on default and alternate plans with
operator `5ae6e44172d6`. Both comparisons added eight checks to v11
without losing or regressing a check. The previous operator
`737f099de9b1` passed 117 on both plans, failed `tier.cache_admission`
and left seven unchecked. The initial fixed-protection build
`d482b9874642` passed 120, failed `tier.cache_eviction` and left four
unchecked. These were actual operator runs. The archived v11 checker
also passed 117/117 against the final operator.

The default probe admitted a 224-byte record on a 1,109-byte miss.
Two subsequent reads fetched 679 bytes combined and saved 1,539.
The same budget survived a restart but its records and counters did
not. A 592-byte durable proof prefix took priority without transient
admissions. A changed selected frame fenced a warm server. Tests
also exercised concurrent fills, evicted in-flight hits, truncated,
missing and internally rechecksummed frames, stale maintenance after
policy changes, branch inheritance, request retries and whole audits.

The dashboard extended a copy of the previous history with all three
outcomes. G01 reached **51/51**. It rejected missing evidence and
altered resident bytes, hits, protected limit and a coordinated change
to first-fetch and saved bytes. The latter preserved the cache's own
arithmetic but contradicted the independently recorded first backfill.
`--against` also refused it. None of those attempts extended history.

### Matched sparse reads

[Bench-cache](frame-benchmark.md#automatic-cache-comparison) used
128 × 2 KiB, eight 16-position objects and a 1,384-byte budget (two
proof records). Three runs per mode and trace, rotating start order.
Each row gives external bytes charged to the same independent lookups.
Only the three operator modes have measured times. `Frame + build`
charges one complete backfill to that trace.

| Trace | Auto hits | Whole | Auto | Frame | Frame + build | Point p95 µs, whole / auto / frame |
|---|---:|---:|---:|---:|---:|---:|
| Cold | 0/8 | 304,588 | 304,588 | 18,960 | 323,548 | 202 / 231 / 147 |
| Reuse | 63/64 | 2,433,664 | 187,188 | 151,528 | 456,116 | 66 / 64 / 54 |
| Reverse sweep | 120/128 | 4,873,408 | 589,056 | 303,436 | 608,024 | 71 / 74 / 60 |
| Shifting hot spot | 10/26 | 989,626 | 632,856 | 61,600 | 366,188 | 78 / 87 / 72 |
| Alternating pair | 30/34 | 1,294,100 | 223,314 | 80,572 | 385,160 | 93 / 119 / 52 |

**Replacement mattered.** The first build kept the initial favourite
forever on alternation (1/34 hits, 1,258,440 bytes). The new build
remembered the return of a recently evicted range, paid the miss and
made space for the new pair. At the new run's exact lengths, fixed
protection also models to 1,258,440 bytes. Plain LRU and unlimited
retention model to 187,620 bytes: LRU beats the new policy by one miss.
On the shifting hot spot, LRU instead needs 846,918 bytes versus
632,856 measured and 347,228 with unlimited retention. With space for
four records, the disjoint turnover trace hit 20/30 versus 3 for fixed
protection and 23 for LRU; with sixteen it hit 80/120 versus 12 and 92.
The old policy failed the new byte-by-byte comparison. Neither it nor
the previous operator without the cache RPC produced comparison medians.

The reverse sweep saved **87.9%** at 2 KiB, **96.9%** at 128 B
(256 positions, width 64) and **73.5%** at 8 KiB (119 external
positions, 17 ranges, nine local positions). Singleton ranges and a
one-byte budget admitted nothing and saved nothing. With the 1 MiB
service default, all eight 2 KiB ranges fit in 5,536 encoded bytes
and the shift hit 18/26. A separate tier directory and a non-multiple
budget also passed. The nine configurations produced 297 samples.

**Costs and boundaries.** In the two-record case, median transient
construction time totaled 167 µs for cold reads and 17 µs for reuse.
The cache adds bounded queue, lookup and eviction-history metadata
beyond the encoded bytes. Reuse p50 improved from 50 to 34 µs, but
p99 rose from 169 to 188 µs. Durable backfill took 45.213 ms including
startup and observation, added 4,928 proof bytes, and reported 999,424
allocated catalog bytes versus 622,592 for the unindexed catalog.
Every arm separately charged 1,256,416 whole bytes to feed replay
and audit. Both operators reopened the unindexed catalog and agreed
on all 128 audited transactions and zero persisted proofs.

The first tier-disabled matched-width run missed the eight-client
throughput gate (1,207 → 1,028 commits/s). The policy and binding now
share one optional handle rather than growing every store with policy
state. On the final build both concurrent scenarios passed the same
three-pair width-eight plan: 722 → 717 and 1,167 → 1,150 commits/s,
point p95 77 → 78 and 92 → 89 µs. The non-gated serialized controls
regressed at point p99 (5.983 → 7.139 and 7.919 → 10.942 ms) and the
four-client file length grew from 516,096 to 720,896 bytes. Grouping
and timing varied; these measurements do not isolate a single cause.

Formatting, minimal and branches-only checks, all-target/all-feature
Clippy and **1,561 tests each in debug and release**, none ignored,
passed. This is local generated evidence, not physical device traffic,
a latency guarantee or representative multi-PB qualification.

## Verified frame reads — 2026-12-15

The [v11 checker](goal-framework.md#local-store-regression-check-store)
passed **117/117** on default and alternate plans with final operator
`737f099de9b1`. `1f2c676e` passed 109, failed `tier.frame_admission`
on the unknown read flag and left seven unchecked. The original v10
report still counted 109/109. G01 now has 43 local checks. Altering the
selected-frame byte count prevented a dashboard append.

On the default checker fixture, twelve points charged 13,875 whole
bytes or 4,257 selected bytes. The initial proof covered three positions
and read 1,097 bytes. After the kill, three jobs processed exactly nine
more positions and 3,528 bytes. The completed index occupied 592 proof
bytes. On a separate copy, automatic transfer and catch-up published
all 21 positions with 1,036 proof bytes. The two single-byte interior
faults each rejected just the damaged position, leaving 22 of 24
independent point probes intact. All twelve damaged copies failed audit.

[Paired point measurements](frame-benchmark.md) used identical external
objects and initially byte-identical catalogs. One catalog kept the
original whole verification path, the other gained [frame proofs](architecture.md#d022--verify-one-stored-transaction-at-a-known-external-location).
Each measured arm reopened with placement paused. The independent
checker matched each point's read charge to the range directory and
the answer to generated content. Feed replay and audit still read
whole objects. Operator `cb17527fda59`, three alternating pairs per
row; times are medians of the per-run p95s:

| Payload | External points / ranges | Whole bytes | Frame bytes | Reduction | Point p95, whole → frame |
|---|---:|---:|---:|---:|---:|
| 2 KiB | 128 / 8 | 4,877,504 | 303,692 | 93.8% | 57 → 55 µs |
| 8 KiB | 119 / 17 | 7,102,795 | 1,012,849 | 85.7% | 86 → 58 µs |
| 128 B | 256 / 4 | 7,594,752 | 117,324 | 98.5% | 56 → 48 µs |

The first two used 128 transactions and width 16. The 8 KiB workload
fit seven frames per range; the last nine positions stayed local and
were not included as external lookups. The small case used 256
transactions and width 64. External application bytes per payload
byte in the default workload fell from **18.61 to 1.16**. This is not
a measurement of physical device reads.

| Payload | Backfill bytes | Proof bytes | Writer-held time | Allocated catalog bytes, whole → frame |
|---|---:|---:|---:|---:|
| 2 KiB | 304,844 | 4,928 | 33.726 ms | 622,592 → 999,424 |
| 8 KiB | 1,014,685 | 4,964 | 58.033 ms | 2,285,568 → 3,051,520 |
| 128 B | 118,668 | 9,376 | 16.133 ms | 389,120 → 499,712 |

In the default case one complete point pass **including one backfill**
fetched 608,536 bytes instead of 4,877,504. Backfill startup and
observation took 47.559 ms in total. Point p99 rose from 79 to 106 µs.
File allocation includes preallocation; the record sizes are not a
prediction of physical growth. In the one-row boundary case, the first
pass plus backfill fetched 11,636 bytes versus 6,490 for whole reads.
The maximum configured width also passed with an early byte-bound
stop. Do not enable proofs based solely on the percentage reduction.

Crash tests covered file publication, route commits and separate proof
commits with both recovery modes. Changing an otherwise valid transaction
and recomputing its internal checksum still failed its catalog digest.
An intact transaction remained independently readable after damage to
a sibling; whole audit and backup refused the damage. A portable copy
restored without the tier and audited on the preceding operator.

The initial matched-width regression check with tiering disabled missed
the eight-client throughput tolerance (1,095 → 1,007 commits/s). All
six samples used 64 durable commits, with different grouping patterns.
After moving cold-route state out of the ordinary inline reader, the
unchanged gate passed both concurrent scenarios (645 → 658 and
1,083 → 1,147 commits/s). The latter serialized control still regressed
on point p99 (8.539 → 9.716 ms) and file length (1,585,152 → 2,109,440
bytes). These short runs do not establish a single cause or a general
throughput improvement.

The final operator and checker also passed a three-pair 96-position
1 KiB comparison (1,562,424 → 129,178 bytes) and the existing
whole-object placement comparison. Format, no-default and branches-only
checks, all-target/all-feature Clippy and **1,526 tests in both debug
and release** passed, none ignored. This is local generated evidence,
not a joint production qualification.

## External placement — 2026-12-15

The [v10 checker](goal-framework.md#local-store-regression-check-store)
passed **109/109** on the default and alternate plans with operator
`1e3fa9e15970`. `59a0ed53` passed 100 on the same inventory, failed
`tier.admission` on the new option and left eight unchecked. The v9
history remained 100/100. G01 now has 35 local checks. A report with
the external read charge removed was refused.

The checker parked after placing positions 1–3 externally. A point
and a two-row feed each fetched that 1,067-byte object once. After
three live writes, the process was killed at head 15. The recovered
server moved only 4–12 (3,438 more bytes), then three further writes
reached head 18. The four files contained 4,505 bytes, including 368
directory bytes. The catalog held 304 locator bytes for those ranges.
The portable restore kept all four ranges locally. On disposable copies
each missing file, changed bytes and a missing or incorrect binding
caused refusals. Tests also aborted at file publication and either
side of the catalog commit under both recovery modes. An already
published but unreferenced file was verified and reused after restart.

### What moving the bytes cost

[Alternating matched pairs](partition-benchmark.md#external-placement)
used three repetitions per row on the same filesystem. Medians are
**sealed in catalog → external**, with equal logical history:

| Payload | Catalog bytes | Total file bytes | Allocated file bytes | Foreground commits/s | Reopened point p95 |
|---|---:|---:|---:|---:|---:|
| 2 KiB | 1,511,424 → 1,056,768 | 1,511,424 → 1,589,912 | 1,511,424 → 1,630,208 | 428 → 386 | 63 → 74 µs |
| 8 KiB | 4,214,784 → 3,035,136 | 4,214,784 → 4,826,956 | 4,214,784 → 4,878,336 | 385 → 294 | 87 → 99 µs |
| 128 B | 696,320 → 512,000 | 696,320 → 717,984 | 692,224 → 741,376 | 493 → 472 | 42 → 59 µs |

The first two used 128 seed and 128 live writes, width 16, 32 protected
positions and 5 ms spacing. The small case used 256 + 256, width 64,
64 protected positions and 25 ms between seals. All used 5 ms between
external transfers. The 2 KiB case moved 224 positions in 14 objects,
208 by the end of foreground work. Median preparation took 83.216 ms;
installation held the writer for 25.858 ms. The catalog alone shrank,
but the combined median size grew in all three cases. File allocation
is variable; do not generalize a capacity ratio from these runs.

The 128 individual reopened seed lookups in the 2 KiB case returned
262,144 payload bytes but fetched **4,873,408 object bytes** (18.6×).
The 8 KiB and 128 B cases fetched 7.3× and 229.8× the payload. The
reported bytes matched an independent reconstruction from object sizes
and ranges in every run. This measures application reads, not physical
disk traffic.

Two further pairs used different filesystem device IDs: a disk-backed
catalog and a **volatile tmpfs test target**. Each moved 112 of 128
positions to eight objects. A separate portability test removed the
temporary binding after backup; the previous operator verified,
restored and audited all 128 transactions without it. These are routing
and process-loss tests, **not** evidence of device durability, independent
failure domains or multi-PB qualification.

With external movement disabled and publication width 8 matched,
the performance gate passed both concurrent workloads against
`59a0ed53` (716 → 719 and 1,026 → 1,048 commits/s). The ungated
four-client serialized control regressed on point p99, 5.831 → 6.690 ms.
Formatting, no-default and branches-only checks, all-target/all-feature
Clippy with warnings denied and **1,496 tests per build** passed in
debug and release, none ignored.

## Online partitioning — 2026-12-15

The [v9 checker](goal-framework.md#local-store-regression-check-store)
passed **100/100** checks on both default and alternate plans. Against
the same inventory, `3c24c057` passed 90, failed `partition.admission`
on the unknown flags and left nine unchecked. The dashboard retained
the original v8 result as 90/90. G01 now has 26 local checks. A changed
pre-crash byte count was rejected without appending a history entry.

The default checker killed the service at head 18 with positions 1–9
sealed. Recovery retained the same 3,174 packed bytes. The restarted
worker moved only 10–12 (1,095 stored, 972 decoded bytes), giving four
ranges and six hot positions. Backup and restore retained that layout.
A subsequent consumer held 16–18 across their move; the page and token
were identical, and two ACKs drained the stream through 24. On another
store, nine of ten compressible 900 KiB documents fit in a single
batch: 8,297,309 decoded bytes. A separate oversized stored frame moved
alone. These probes exercise different limits.

The [ordinary server](server.md#moving-older-main-frames) sealed older
main frames during live writes. Tests aborted the process immediately
before and after the route commit under both recovery modes. Recovery
kept the old two-position prefix or the new four-position prefix,
respectively, and all five business transactions. A held read snapshot
still saw the original rows. The current snapshot had no second live
copy. Tests also covered stale preparation, changed bytes during
installation, damaged ranges, a resealed incorrect cumulative cost,
inherited branch reads, old delivery tokens, guarded writes and
concurrent indexing. The `3c24c057` operator opened the unpartitioned
copy and refused the sealed one.

[Matched local comparisons](partition-benchmark.md) used the release
operator `8cd4b28392c8`. Each row below is the median across alternating
pairs, **control → sealed**, with movement the only policy change.

| Generated workload | Foreground commits/s | Commit p95, ms | Reopened seed point p95, µs | File bytes |
|---|---:|---:|---:|---:|
| 128 + 128 × 2,048 B | 352 → 430 | 4.558 → 4.213 | 58 → 61 | 1,216,512 → 2,105,344 |
| 128 + 128 × 8,192 B | 436 → 399 | 3.663 → 4.086 | 80 → 75 | 8,425,472 → 4,214,784 |
| 256 + 256 × 128 B | 510 → 494 | 2.117 → 2.203 | 38 → 35 | 1,056,768 → 696,320 |

The first two used three pairs, width 16, 32 protected positions and
5 ms spacing. The smaller frames used five pairs, width 64, 64 protected
positions and 25 ms spacing. All eleven sealed arms advanced during the
foreground loop. All source and live frame byte totals agreed across
copies at the measured cuts. In the default run, 224 positions moved
to 14 ranges, leaving 32 individual rows. The directories took 2,016
bytes in addition to the 531,128 original frame bytes moved. Median
preparation took 2.623 ms; durable installation held the writer for
40.014 ms across the 14 batches. The 8,192-byte workload fit only seven
frames per range and stopped at 210 with 46 individual rows left.

This bounds the active frame tree after drain, **not** total space or
latency. The default sealed file varied from 1,511,424 to 2,109,440
bytes. Its commit p95 rose in two of the three pairs despite the lower
median. File length includes allocation slack. Do not generalise an
ingest win or a storage saving from these runs.

Additional comparisons covered widths 1 and 256, a fully sealed tail,
triggering only on the first live write and payloads from 1 to 8,192
bytes. The old operator failed the unsupported protocol check without
producing comparison medians. Twelve invalid configurations failed
before creating work directories. The v8 checker still passed 90/90.
With movement off, [check-performance](performance.md) against `3c24c057`
passed both concurrent scenarios at matched publication width 8:
686 → 709 commits/s at four clients and 1,135 → 1,069 at eight, both
inside the declared tolerance. The final checker also passed a two-pair
4 KiB comparison and the existing three-way index benchmark. Formatting,
no-default and branches-only checks, all-target/all-feature Clippy with
warnings denied and **1,464 tests in each of debug and release** passed,
none ignored. This is local generated evidence only.

## Online maintenance — 2026-12-15

The [v8 checker](goal-framework.md#local-store-regression-check-store)
passed **90/90** local checks on both the default and custom plans.
The previous `406006c5` operator passed 83, failed `index.auto_admission`
at the unsupported `--maintenance` flag and left six unchecked. Its
v7 report loaded with seven additions. G01 has 16 local checks and
G07 has 13. An altered count for the resumed suffix was refused.

On the default plan, three selective scans activated a text index.
The worker published positions 1–2. A live replacement and deletion
reached position 29 with coverage still at 2. After killing the server
and recovering, automatic maintenance processed **only positions 3–29**
in 14 batches. Both that build and eager indexing from a byte-verified
copy decoded 92,806 frame bytes. An earlier search cursor resumed from
the index. Rankings, ties, deletion, restoration, commits and retries
agreed with independent replay and both stores passed audit.

Three release runs of [bench-maintenance](maintenance-benchmark.md)
used the default 128-transaction prefix, 128 live transactions and
2,048-byte payloads. These are medians across runs, in fixed arm order:

| Measurement | Unindexed | Prebuilt | Automatic |
|---|---:|---:|---:|
| Foreground commits/s including reads | 376 | 314 | 278 |
| Commit p95, ms | 3.849 | 4.333 | 7.029 |
| Point p95, µs | 78 | 77 | 67 |
| Scanned / indexed searches | 20 / 0 | 0 / 20 | 19 / 1 |
| Final search decoded frame bytes | 600,202 | 2,330 | 2,330 |
| File length, bytes | 1,216,512 | 2,105,344 | 1,343,488 |

Prebuilding took 24.466 ms before service. Automatic indexing covered
204 positions during foreground work and drained the other 52 in
96.877 ms. The worker used 64 batches and spent 177.438 ms installing
them under the writer. In **each** run, decoded bytes for automatic
search plus backfill equalled unindexed search alone. The first indexed
lookup offset only the frame decoding, not index writes or storage.
Automatic file length ranged from 1,343,488 to 2,109,440 bytes; allocation
slack varies. Do not infer a storage saving or a universal break-even
threshold. Both 16 × 32-byte and 256 × 4,096-byte boundary cases also
completed, with the automatic index catching up before writes ended.

With background work off and publication width 8 on both binaries,
the paired performance check passed both concurrent workloads. In the
ungated eight-client serialized control, median file length rose from
1,298,432 to 2,105,344 bytes for 524,288 logical bytes. That regression
is retained, not averaged away. Frame sizes remained near 607 KB.

Tests also covered legacy time gaps, alternating jobs, overlapping
commits, stale preparation, a bad predecessor and a missing time row.
Format, feature checks, all-target/all-feature Clippy and **1,429 tests
per build** passed in debug and release with none ignored. This is
local generated evidence, not a full autonomous policy or multi-PB
qualification.

## Grouped commits and performance checks — 2026-12-15

The [v7 checker](goal-framework.md#local-store-regression-check-store)
passed **83/83** on both local plans. The `cad40679` operator passed
78, rejected `--group-size` at `ingest.grouped` and left four checks
untested. Its original v6 report loaded with five additions. Eight
two-key writes on the restored store took two durable commits in the
default run. Independent replay checked every pin, tie, predecessor,
indexed winner and reverse retry. The pending delivery and committed
outcomes survived a writer kill.

The [paired performance check](performance.md) compared that previous
release build at width 1 with the new release build at width 8. The
[built-in plan](../examples/performance.json) used three pairs per
workload, alternating which side ran first. Each side exercised both
server modes. Below are the concurrent-snapshot medians. Each mode
committed 256 transactions interleaved with pins, points and feed reads.

| Measurement | 4 clients, 1 KiB per write | 8 clients, 2 KiB per write |
|---|---:|---:|
| Transactions/s | 397 → 730 | 278 → 1,044 |
| Useful payload B/s | 406,641 → 748,027 | 568,532 → 2,137,961 |
| Commit p95, ms | 12.754 → 7.069 | 30.129 → 7.914 |
| Commit p99, ms | 14.999 → 7.280 | 31.391 → 9.663 |
| Point p95, µs | 66 → 78 | 72 → 85 |
| Point p99, µs | 94 → 103 | 103 → 145 |
| File bytes | 1,056,768 → 1,056,768 | 2,105,344 → 2,109,440 |
| Candidate durable commits, each run | 127, 128, 128 | 64, 64, 64 |

The earlier operator did not expose publication counters. In a separate
same-build width comparison, 512 fresh 1 KiB requests from eight clients
took 512 versus 128 durable commits. The reader costs above rose within
the declared absolute bands. In the four-client **serialized** mode,
point p99 rose from 5.177 to 7.109 ms, a reported regression in a mode
not gated by this plan. Keep grouping opt-in. These results are from
short, closed-loop, generated workloads on one host.

All 12 raw reports matched their recorded hashes. All 6,144 acknowledged
positions survived process recovery and clean restart across the 24
mode runs. Reversing widths on the same binary for the eight-client
workload correctly failed throughput and commit tail checks. An operator
without grouped publication gave `incomplete`, not a zero measurement.
The runner rejected a zero tolerance before creating work.

Crash tests exercised both recovery modes immediately before grouped
publication and after durable publication but before replies. Another
test killed a server after receiving one of eight replies, then resolved
all IDs without duplication. A post-commit health failure returned
uncertainty to **every** member. Format, feature checks, all-target/
all-feature Clippy and **1,405 tests per build** passed in debug and
release with none ignored. These are not independent-storage failure
tests or joint multi-PB evidence.

## Concurrent local service — 2026-12-15

The ordinary [server and Rust client](server.md) passed **78/78** v6
local checks on the default and custom workloads. The previous
`974167c9` operator passed 68, failed `service.open` and left nine
unchecked. Reading its v5 report directly instead identified ten new
checks. The persistent dashboard retained its temporal observations.

Five release [benchmark](server-benchmark.md) runs each used four warmed
clients, 64 commits per client and 1,024 payload bytes per commit. Both
modes ran the same concurrent client program. The table shows medians
across the five runs, **not** percentiles pooled across requests.

| Local measurement | Reads under writer lock | Independent snapshots |
|---|---:|---:|
| Mixed-workload commits/s | 378.2 | 388.2 |
| Useful payload B/s | 387,235 | 397,495 |
| Point read p95 | 3.679 ms | 0.078 ms |
| Commit p95 | 9.690 ms | 12.882 ms |
| Kill to serving again | 12.750 ms | 13.097 ms |

Read latency improved in every pair, but commit p95 increased in every
pair. Serial ran first. The throughput ranges overlap: 322–382 versus
376–394 commits/s. This is a closed-loop mixed workload, not a publication
speedup claim. All ten measured writers were killed before clean close.
Every acknowledged position and payload survived recovery and a further
clean restart. The 38 benchmark checks also passed at 1 client × 1
one-byte write, 64 clients × 1 write and 8 clients × 32 writes of 8 KiB.
The comparison rejected both a different workload and a forged rate.

Tests covered snapshots with the writer reserved, five competing
claimants, filtered phantoms, exact retry after a lost reply, an
outstanding delivery across process death, stalled input and output,
connection saturation, socket ownership and release of a disconnected
subscriber's slot. Format, feature checks, all-target/all-feature
Clippy and **1,360 tests per build** passed in debug and release with
none ignored. This is one trusted user on one host with surviving
storage, not multi-site durability or multi-PB qualification.

## Temporal ranges and filtering — 2026-12-15

The [v5 checker](goal-framework.md#local-store-regression-check-store)
passed **68/68** on the default plan and a variant with negative epochs,
untimed data, changed ties and an extra event-time query. Against the
same checklist the previous `caef0760` operator passed 58, failed
`range.selectors` and left nine unchecked. Its original v4 report was
accepted with ten additions, not ten failures. G06 now has 13 local checks.

The default run compared 86 temporal queries with independent replay:
225 pages, including 56 empty pages and four cursor chains continued
on a restored copy. At `alpha` position 14, the effective winner at
time 500 decoded 438 frame bytes versus 1,494 for all three versions.
An intermediate build with correct rows but repeated frame decodes
failed only `range.seek_work`. A separate transaction containing 64
adjacent keys with 32 KiB each gave identical rows with and without
page-local frame reuse: **2,106,989 decoded bytes in one page** versus
134,847,296 in three.

On a store created by the previous operator, each of 512 transactions
wrote `order/42` at `(37 × position) mod 113` and an untimed counter.
An event-time query at 48 chose position 493. A correction at 513
won the new read but did not enter the earlier cursor's 13 changes.
After `index --time --limit 127`, reopening and finishing verification
preserved the store counters and answer at cut 512. That read went from
512 version checks and 1,303,142 decoded bytes to zero fallback checks
and 2,542 decoded bytes. A delete by the old writer at 514 left coverage
at 513. Neither fallback nor catch-up exposed the earlier payload.

Tests included missing, extra and misdirected entries, interrupted
verification, filter phantoms, sibling and nested origins, and cursor
binding. Formatting, feature checks, all-target/all-feature Clippy and
**1,307 workspace tests per build** passed in debug and release with
none ignored. These are generated local results. Frame decoding is not
device traffic, latency or joint multi-PB qualification.

## Writable forks — 2026-12-14

The ordinary store passed **58/58 local checks** on the default plan and
on a custom plan containing the same search term as the branch probes.
The previous `ac8cbd86` operator passed 49, failed `branch.fork` and
left eight unchecked. Reading the v3 report directly classified the
nine v4 checks as additions. The dashboard now shows local evidence
for G04, not a reclamation or multi-PB result.

Two siblings shared main through position 11, while main reached 13.
They reused a request ID at position 12 with different writes and
distinct creator IDs. The nested fork restored a key deleted in its
parent. Independent replay checked versions, time ties, rankings, feed
order, branches, counters and retry outcomes after restore. The two main
subscription checkpoints and main index remained consistent.

On a separate store created by the previous binary, forking 64 transactions
with 2,097,152 logical payload bytes added **zero local frames**. The
closed file length stayed 5,771,264 bytes; that does not mean there was
no metadata I/O. Replacing one value on the fork added one 468-byte
frame with eight payload bytes. Store-wide logical payload was 2,097,160
bytes, counting each ancestor only once.

Twelve child-process abort cases covered both sides of publishing a fork,
a two-key branch write and a conflict in both recovery modes. Negative
controls included a missing overlay index, an old head, a swapped sibling
frame and a re-sealed wrong predecessor. Format, feature checks, workspace
Clippy and **1,278 tests in each of debug and release** passed with none
ignored. These were single-host tests with surviving storage.

## Durable subscriptions and local goal history — 2026-12-14

The [local checker](goal-framework.md#local-store-regression-check-store)
passed **49/49** checks on the built-in and custom inputs. The previous
`caba0691` binary passed 39, failed `stream.create` and left nine
unchecked. The additional range test passed on both. Reading the previous
v2 report instead correctly identified 11 additions to its 38 checks.
These 49 local checks are **not** the 49 qualification checks.

The warehouse consumer received positions 9–10 including the two-event
order. Its next delivery ended at 11. Appending position 12 did not
expand that page, and an independent consumer caught up through 12.
After restore the pending page and token matched exactly. Acknowledging
11 released the new two-event transaction at 12; a stale ACK could not
skip it. The recorded feed remained identical to independent replay.

Fourteen child-process abort cases covered both recovery modes: before
and after creating the subscription, offering a page and acknowledging
it, plus after processing but before ACK. The latter redelivered the
same page, **not** exactly-once side effects. Tests also covered a blocked
output pipe, idle waits, live writes, checkpoint damage, a re-sealed
changed frame and a stale worker. These are local process and file tests.

The [progress view](goal-framework.md#persistent-local-dashboard-progress)
reloaded three compact entries, ignored an identical report and rejected
a changed plan and an altered file. Format, feature checks, workspace
Clippy and **1,261 tests in each of debug and release** passed with none
ignored.

## Guarded writes and durable outcomes — 2026-12-14

The [38-check runner](goal-framework.md#local-store-regression-check-store)
passed on the ordinary store with both the built-in and custom plans.
The previous `5f5230c8` operator passed the original 29 checks, failed
`txn.commit` and left eight unchecked. Comparing its original v1 report
instead classified the nine new checks as additions. Reversing the two
v2 runs detected one regression and eight losses of coverage.

On the default indexed history the seven guarded submissions made three
commits (four events), three conflicts and one read-only decision. All
seven returned identical outcomes on retry and lookup after restore.
The recovered transaction feed, latest points, indexed ranking, exact scan
and audit agreed with replay. In the [order example](../README.md#prevent-a-stale-cancellation)
on a store created by the previous build, the shipment and order appeared
together at position 5. Cancellation at the original cut recorded a
conflict, not a refund.

The engine tests covered write skew in both orders, a negative point
read, an insert followed by a delete inside a range, a nonmatching
write after a ranked read, damaged indexes and altered decisions.
Twelve child-process aborts tested both sides of publication for all
three decision types in both recovery modes. These test one host with
surviving files, not power loss or distributed transactions. Format,
feature checks, all-feature/all-target Clippy and **1,237 workspace
tests per build** passed in debug and release with none ignored.

## Ordinary-store search and local build comparison — 2026-12-14

`qoredb-goals check-store` ran the [same inputs](../examples/check-store.json)
against the previous operator (`fcc6e31e`) and the new one. The previous
build passed six checks and stopped at the unsupported `search` command:
**one failure, 22 unchecked**. The new build passed **29/29**. The reverse
comparison flagged one regression and 22 checks that stopped running.
The runner rejected a changed plan and a reused work directory. A plan
without a multi-hit query failed with pagination unchecked.

Fourteen indexed answers matched forced scans. The other four queries
used exact or effective-time selection. All 18 agreed with independent
replay, including scores, and agreed after backup and restore. The crash
harness checked six abort/retry cases with the index enabled and six
without it. Both workspace builds passed **1,218 tests** with none ignored;
format, feature checks and all-target/all-feature Clippy passed.

On a separate generated store created by the previous binary (128 groups
of 32 invoices), `damaged parcel` found the same one order using an exact
scan and the index. The scan examined 4,096 versions and decoded 1,922,800
frame bytes; the index examined one posting and decoded 14,924 bytes. A
write by the old binary left a visible coverage gap: the current read
scanned and the earlier cut still used the index. Catch-up, a new atomic
write, exact retry and restore preserved both answers.

The index isn't free. In two fresh stores with the same generated input,
the indexed file was 7,299,072 bytes versus 2,105,344 without indexing.
Searching for `parcel` matched every invoice and saved no frame decoding.
File length is not device traffic; these local checks don't establish
throughput, storage ratios for other data, or multi-PB qualification.

## Serving 013 — 2026-12-13

All 12 [shared-publication histories](research/serving-013.md) in
each build retained intermediate cuts, predicates, fork identity,
current erasure policy, feed order and retries after replacement.
Only 3/12 release and 2/12 debug cells met all operating screens.
In release 189 of 192 timed groups completed their foreground checks
before the two-second boundary, and 176 completed maintenance by then.
Late work was checked but not credited.

Format, no-default-feature and branches-only checks, workspace
all-target/all-feature Clippy with `-D warnings`, and **806 tests per
build** passed with none ignored. The 39 focused tests include actual
child-process aborts before a grouped sync and after two scalar commits.
Both builds also ran the process and comparison harnesses. In release
Branches 008 met 23/24 screens, Protection 011 met 0/9 and Interactive
012 met 10/12. These timing misses are retained alongside the passing
conformance checks. No earlier study's recorded result was replaced.

The local bundle
`/tmp/opencode/qoredb-serving-013.ueFmI7/serving-013-evidence.tar.gz`
(SHA-256 `7b30c6bc05af005b3b86af3e8196b6edd1a708ad2476291fe4298f6312907fe5`)
was unpacked. Its 168-file manifest, 625 source hashes, 454 tested
input hashes and frozen protocol matched. The extracted tools
reproduced the model and both sets of case files and cost tables,
rejected 52 altered logs and an existing output directory, retained
an injected timing miss and returned observation fourteen unchanged.

## Interactive 012 — 2026-12-13

The [interactive transaction comparison](research/interactive-012.md)
passed all 12 cells in both builds. Independent serial replay checked
324 release decisions: 156 committed writes, 48 read-only results
and 120 aborts. A lost reply and replacement preserved the individual
receipts. The largest healthy group close took 70.751 ms, takeover
56.723 ms and the switch 35.928 ms. These are bounded local cases,
not a general serializability proof or a throughput qualification.

Format, no-default-feature and branches-only checks, all-target and
all-feature workspace Clippy with `-D warnings`, and **767 tests per
build** passed with none ignored. Both builds also ran the interactive,
protection, live, quorum, branches and handoff harnesses, six abort/retry
scenarios and explicit repair. The Protection 011 regression met all
nine release screens but missed all nine debug operating screens.

The local bundle
`/tmp/opencode/qoredb-interactive-012.NtWLD5/interactive-012-evidence.tar.gz`
(SHA-256 `7857f66e5593cd924b8b448ba3e3055e70b5de60436af1abb1c918a8eb80b963`)
was unpacked. The 152-file manifest, 599 source hashes, 434 tested
input hashes and frozen plan matched. The extracted tools reproduced
the 4,096-word model, case files and cost tables, rejected 46 altered
logs and a reused output directory, retained an injected timing miss
and returned the original thirteenth non-promoting observation.

## Protection 011 — 2026-12-13

All nine [independently timed cases](research/protection-011.md)
passed the release screens. The 576 admitted transactions completed
and were copied before their four-second boundaries. All 576 refusals
were planned overload rejections. The debug run retained all nine
operating misses: 480 completed in time, with the rest checked after
the boundary. This is short single-host evidence at 16 admissions/s.

Format, no-default-feature and branches-only builds, workspace
all-feature/all-target Clippy with `-D warnings`, and **736 tests in
each of debug and release** passed without ignored tests. Both runs
also executed the protection, live, quorum, branches and handoff
harnesses, six abort/retry scenarios and explicit repair. The Live 010
regression had one debug timing miss (322.997 ms Replay write) and no
release misses. Performance data is distinct from test conformance.

The local bundle
`/tmp/opencode/qoredb-protection-011.lrXjDI/protection-011-evidence.tar.gz`
(SHA-256 `ee3e25b0785db9d47ab6d5d3655d6306831a237af6c16ce78d8187d97a7a6510`)
was unpacked. Its 143-file manifest, 576 source hashes, 420 tested
input hashes and frozen protocol matched. The extracted tools reproduced
the 12 planning rows, both case files and cost tables byte for byte,
rejected 47 altered logs and an existing output directory, and returned
the original twelfth design observation.

## Live 010 — 2026-12-13

All 12 [online replacement cases](research/live-010.md) passed in
debug and in the single measured release run. In release, the surviving
pair committed 72 new decisions during repair, including an erasure
in every learner outage. The replacement then served and wrote without
the donor. The longest exclusive switch took 36.024 ms and the longest
loss-to-election interval took 295.407 ms. This was one host, a protected
base and a scheduled workload, not a sustained capacity test.

Format, no-default-feature and branches-only checks, all-feature and
all-target workspace Clippy with `-D warnings` and **723 tests in each
build** passed with none ignored. That includes 21 new image and
learner tests. Both builds also passed the live, quorum, branches
and handoff harnesses, six abort/retry scenarios and explicit repair.
The verifier rejected 39 altered logs and an existing destination;
a consistent injected timing miss was reported as a miss.

The local bundle
`/tmp/opencode/qoredb-live-010.GJlWLU/live-010-evidence.tar.gz`
(SHA-256 `44301f89d8560a5493ee6cc17e4f43402a47613e6033cfb180ffaf9960e230a7`)
was unpacked. The 125-file manifest, 561 source hashes, 410 tested
input hashes and frozen protocol matched. The extracted verifier
reproduced the debug and release case files and cost tables byte for
byte, and reproduced the control results. Re-registering the decision
returned observation eleven unchanged.

## Quorum 009 — 2026-12-13

All 24 release [copy-loss cases](research/quorum-009.md) advanced on
two survivors before replacement and again with the donor offline.
The checks covered 4,560 point reads, 2,004 query pages and 648 feed
pages. The largest release takeover was 96.642 ms and the largest
offline repair 297.875 ms. Debug met 23 of 24 timing screens: one
277.832 ms write exceeded 250 ms. No run was repeated to erase a miss.
This was local directory loss, not a device or multi-host test.

Default and branches-only compilation, format, all-target/all-feature
Clippy with `-D warnings` and **702 workspace tests per build** passed
in debug and release with zero failures or ignored tests. Both also ran
the quorum, branch and handoff process harnesses, six single-file
abort/retry scenarios and explicit repair. The verifier refused 29
altered logs and an existing destination, and retained the debug miss.

The local bundle
`/tmp/opencode/qoredb-quorum-009.ll92zc/quorum-009-evidence.tar.gz`
(SHA-256 `25c554b6f6248fd3055ed5ec26f51f8e3c1a8e70d2aebacdb0eadc94c0612e1a`)
was unpacked. Its 101-file manifest, source and tested hashes and
frozen plan were checked. The archived logs reproduced both case
files and cost tables byte-for-byte. Recording the decision again
returned the original tenth observation.

## Branches 008 — 2026-12-13

The opt-in [branch and ranked search experiment](research/branches-008.md)
checked three layouts through concurrent sibling writes, movement,
lost ACK, projection withdrawal and recovery, and logical access and
erasure fences. The release oracle compared 1,050 point reads, 1,170
query pages and 336 feed pages. Each of twelve publisher restarts
decoded one decision. All 24 cost cells met the synthetic screens;
Adaptive never strictly beat the better fixed strategy at either price.
This is a bounded single-host result, not multi-PB qualification.

Format, all-target/all-feature Clippy with `-D warnings`, default and
handoff-only compilation, and **678 workspace tests in each of debug
and release** passed with zero failed or ignored. Both profiles also
ran the branch and handoff process harnesses, six one-file abort/retry
cases and explicit repair. The verifier refused 26 altered inputs
and an existing destination. A consistent injected timing miss was
accepted as a miss. Added post-run checks of block lengths and store
counters did not change the evidence.

The local bundle
`/tmp/opencode/qoredb-branches-008.ndanAF/branches-008-evidence.tar.gz`
(SHA-256 `db0945caeaaf338eb398f8c8e41700cdd805a8ebdb22b842bcc28e090d613d64`)
was unpacked and checked against its 94-file manifest, source hashes
and frozen protocol. The archived logs reproduced both case files,
cost tables and post-run schedule bounds byte-for-byte. Recording the
decision again returned the original ninth observation.

## Handoff 007 — 2026-12-13

The opt-in [three-process implementation](research/handoff-007.md)
passed all eight release cells, including 24 publisher and 16 owner
SIGKILLs with surviving storage. All 296 subscriber decisions matched.
Each recovery decoded one or two decisions. A separate 18-decision
move resumed from bounded copy cursors without increasing the recovery
cap. Participant-held decisions shrank the publisher's payload but
increased aggregate frame bytes in all four pairs. No replication,
power-loss, saturation or multi-PB claim follows.

The default engine check, format, all-target/all-feature Clippy with
`-D warnings` and **659 workspace tests per build** passed in debug
and release with no failures or ignored tests. Both profiles also
ran the handoff executable, six one-file process-abort/retry cases
and explicit repair. The verifier initially misread a passing test
name as a failure; it now recognizes the cargo error line. The
interrupted-phase and recorded-digest checks were tightened without
repeating the measurement. Twenty altered traces, four incorrect byte
reports, an edited recorded duration and existing outputs were refused.

The local bundle
`/tmp/opencode/qoredb-handoff-007.goo6EC/handoff-007-evidence.tar.gz`
(SHA-256 `6bc939320f82357b2b8d3e1652750bd651b7ec8481e8d01dbd00024a72ff9891`)
was unpacked and checked against its 82-file manifest, source hashes
and frozen protocol. The two archived logs reproduced their respective
case files and cost tables byte-for-byte. The decision replay returned
the original eighth observation.

## Architecture 006 — 2026-12-13

The [reconstruction study](research/basis-006.md) checked 1,370 real
local commits across 261 histories and clean reopens, including pinned
reads, temporal selection, joint deletion, feed order and exact retries.
The **placements and losses** of individual observations were modeled.
An independent grouping algorithm agreed with the [framework search](research/distinctions.md)
on all 25 minimal sets across three profiles after correcting a selector
mix-up. Under one loss, two of eleven minimal sets omitted a standalone
outcome list; no performance or distributed durability claim follows.

The solver also matched explicit loss enumeration on all 512 binary
three-world, three-channel tables at three loss budgets. The extraction
tool rejected twelve altered logs and an existing destination. Format,
all-target/all-feature Clippy with `-D warnings` and **641 tests per
build** passed in debug and release with zero failures or ignored tests.
Both also ran six process-abort/retry checks and explicit repair and
reproduced the seven focused evidence files byte-for-byte.

The local bundle
`/tmp/opencode/qoredb-architecture.qKIu4k/architecture-006-evidence.tar.gz`
(SHA-256 `9808be80efbbc901b4a2846661f3f81ecf078d0f3b043ba39879109998cc2488`)
was unpacked. Its 73-file manifest, source hashes and both versions
of the protocol were checked. Replaying the archived release log and
rebuilding the independent enumerator reproduced the results. Recording
the decision again returned the original seventh observation.

## Locality 005 — 2026-12-12

The [predicate placement screen](research/locality-005.md) compared
forwarding, co-location, a direct summary and 64 index layouts across
192 scenarios. The summary matched the unsplit index in every case.
Choosing a layout added eight index passes, six where co-location also
failed. With relevant writes, 56 of 128 scenarios missed the modeled
gate under every placement. No production timing or capacity claim.

The independent calculation matched all 18 fields in each of 192 rows.
The replay tool reconstructed 12,288 layout scores, reproduced identical
evidence from the focused, debug and release logs and refused 16 altered
logs and an existing destination. The logical controls include rejection
of a changed retry scope and exact receipt replay after an owner change.

Format, all-target/all-feature Clippy with `-D warnings` and **635
workspace tests per build** (debug and release, zero failed or ignored)
passed. Both builds also ran six process-abort and retry cases and the
explicit-repair harness.

The local bundle
`/tmp/opencode/qoredb-locality-005.Myoh0K/locality-005-evidence.tar.gz`
(SHA-256 `706f6421cda7e43fbde308ce162f3586919e8828b3720ab71a2d07e05dfc6d12`)
was unpacked and checked against its 62-file manifest, frozen protocol
and source hashes. The archived release log and independently rebuilt
enumerator reproduced their respective evidence files byte-for-byte.
Re-recording the decision returned the original sixth observation.

## Dependency 004 — 2026-12-12

The [dependent-read screen](research/dependency-004.md) compared nine
simple rules, a permission-constrained oracle and 8,104 dispatch tables
across 64 cells. With zero overhead the tables passed the same 55 cells
as the fixed controls. At one extra modeled tick per dispatch none
improved on the best passing control or converted a failure. The result
does not establish real inference costs or network timing.

Two independent enumerations matched all 64 cells' minima and peak
tie-breaks. The replay tool checked the policies, queue costs, traffic
and information bounds, reproduced identical evidence from focused,
debug and release logs, and refused twelve altered logs and an existing
output. No training or promotion occurred.

Project format, all-target/all-feature Clippy with `-D warnings`, and
**628 workspace tests per build** (debug and release, zero failed or
ignored) passed. Both builds also ran six process-abort and retry cases
and the explicit-repair harness.

The local bundle
`/tmp/opencode/qoredb-dependency-004.JPvl8E/dependency-004-evidence.tar.gz`
(SHA-256 `eb12c9671b5ab98bc99b4f7528677a4a51a020c548932eab4a007aad851c502d`)
was unpacked, its manifest, frozen protocol, independent tables and
source hashes checked, and the case file rebuilt from its release log.

## Renewal 003 — 2026-12-12

The [history renewal model](research/renewal-003.md) checked 576
schedules across two physical guard indexes, three descendant counts,
six release orders, two erasure timings and eight interruptions.
Both designs retired the old copy without a descendant walk. The
frontier used fewer mutations in the fixture but accumulated completed
tickets behind a stalled reader. An old backup alone could not establish
current permission. This tests logical visibility, not physical erasure
or live reclamation in the engine.

The independent verifier reproduced byte-identical evidence from the
focused, debug and release logs. It refused ten altered inputs and an
existing destination. The decision is a non-promoting observation.
Project format, all-target/all-feature Clippy with `-D warnings` and
**621 workspace tests per build** (debug and release, no failures or
ignored tests) passed. Both builds also ran the six local process-abort
and retry cases and the explicit-repair harness.

The local bundle
`/tmp/opencode/qoredb-renewal-003.Z5ScHE/renewal-003-evidence.tar.gz`
(SHA-256 `7c8c94d70b2cd2fad869650e595fbe8251165437a151de5d22bfb1336f298dac`)
was unpacked, the manifest, frozen protocol and source hashes checked,
and the case file reconstructed from its release log.

## Publication 002 — 2026-12-12

The [missing-owner model](research/publication-002.md) compared four
publication protocols in 40 histories. The 30 witnessed histories
progressed; the ten private-decision controls blocked. Across 140
modeled restarts, exact retries preserved transaction boundaries and
order. The separate race check exercised 32 orderings. These are
byte-image transitions under trusted journal assumptions, not real
network partitions or a proof of a replicated implementation.

The independent verifier reconstructed the same evidence from focused,
debug and release logs and refused seven altered logs and an existing
output. The pivot was recorded as a non-promoting observation.
Project format, all-target/all-feature Clippy with `-D warnings` and
**612 workspace tests per build** (debug and release, zero failures or
ignored tests) passed. Both builds also ran the six local process-abort
and retry cases and the explicit-repair harness.

The local bundle
`/tmp/opencode/qoredb-publication-002.qKwCVb/publication-002-evidence.tar.gz`
(SHA-256 `53c27841bd6da466947f40e8c0a7b5cc1edb1cd5e91ca21f40b93da30817ffed`)
was unpacked, its manifest, frozen protocol and source hashes checked,
and its case file reproduced from the archived release log.

## Architecture discovery 001 — 2026-12-12

The [design study](research/architecture-discovery-001.md) found no
post-fence coordination advantage for the shared interval versus batched
deltas. The two plans agreed with replay in 21 healthy cases and withheld
all 36 incomplete or stale-owner answers. The control retained 128 versus
168 logical records across 18 separately prepared lagged reads. A separate
dependency scheduler checked the exchange counts. Only phase changes had
positive placement headroom at both prices; exhaustive enumeration
confirmed the offline optimum on 10,922 additional short-trace/price pairs.
Neither result qualifies capacity, production timing or an ML policy.

Format and all-target/all-feature Clippy (`-D warnings`) passed in the
project environment. **605 tests passed in each of debug and release**,
zero failed or ignored, plus the six process-abort/retry cases and
explicit-repair harness. Both builds reproduced the same extracted
artifacts and non-promoting decisions. Altered logs and existing output
directories were refused. The [decision memory](goal-framework.md#architecture-decision-memory)
tests cover idempotence, changed evidence, stale predecessors and separation
from promotion and retrieval.

The local bundle
`/tmp/opencode/qoredb-discovery-001.bsqAYB/discovery-001-evidence.tar.gz`
(SHA-256 `ea73db2b3403bb5f0b9a88693437bf186f0760d280af528e4acf796fdcb690b8`)
was unpacked, its manifest and source hashes checked, and both evidence
files reproduced from the archived release log.

## Whole-domain architecture and gate — 2026-12-12

The [current profile](baseline-multipb.md) replaces the historical
capacity baseline. The release `qoredb.multi-pb.v1` export has 49
mandatory checks, a 2,000,000,000,000,000-byte lower bound in both the
gate and policy, and a suite for each G01–G09 plus joint history.
Tests reject the old floor, 1 PB, one byte short, a synthetic source
above the new floor, missing or failed suites, spliced evidence and
changed comparison plans. Declared evidence is not a qualified product.

The [finite design check](domain-history.md#observed-result) found the
nonmatching-insert counterexample. Separate integer enumeration reproduced
103,038 unchanged winners and 4,962 changed winners. These are finite
model results, not production searches or evidence of a cost advantage.

With the project's `direnv exec .` toolchain (Rust 1.100.1), format,
all-target/all-feature Clippy with `-D warnings`, the bounded Nushell
rehearsal suite and **593 tests per build** (debug and release, zero
failed or ignored) passed. Both builds also ran six process-abort and
retry cases and the explicit-repair harness. The 27-file local bundle
`/tmp/opencode/qoredb-domain-001.AS5O0e/domain-001-evidence.tar.gz`
(SHA-256 `e6af4b4a753955880cbfe0d7eda06f1b9bc97c10d156fc7e16a326df3eb46f06`)
was unpacked and checked, including the frozen design and source hashes.

## Initial verification — 2026-12-11

For the subsequent matched clean/unclean comparison and the executable
research replay, see [R01](studies/recovery-001.md). This document preserves
the earlier verification cut.
For resumable imports, mixed serving and the matched model retrieval pilot,
see [P02](studies/pilot-002.md).
For the audit reader, concurrent verification and matched service window,
see [A03](studies/audit-003.md).
For longer instrumented audit runs and repeated model controls, see
[A04](studies/audit-004.md) and [R04](studies/retrieval-004.md).
For the audit-off syscall control, disposable import/restore rehearsal, and
the capped reasoning comparison, see [W05](studies/write-005.md),
[the rehearsal](import-rehearsal.md), and [R06](studies/reasoning-006.md).

For the controlled competing-writer intervention and executable calibration,
see [L06](studies/sync-load-006.md), [R07](studies/operational-007.md), and
[R08](studies/coupled-008.md).

The [campaign receipt](campaign.md) recorded both existing synthetic import
packets and correctly blocked separate missing-verify and stale-restore
controls. Release reproduced all four debug receipts byte-for-byte. Format,
all-target/all-feature Clippy with `-D warnings`, and **388 tests per build**
(debug and release, zero failures or ignored) passed, along with the six
process-abort scenarios and explicit-repair harness in each build. The local
bundle `/tmp/opencode/qoredb-campaign-001.75EWHd/campaign-001-evidence.tar.gz`
was unpacked and checked against its file manifest (SHA-256
`2b5da3e6c07b55deb3f02352824bd0347cf305f85e021216e3df21e72820cbe7`).
This was a receipt check, not an operator-time comparison or qualification.

The [generated rehearsal](generated-rehearsal.md) exposed and fixed multi-page
cursor handling, passed 119/119 checks on its verified restore, and produced
a checked non-qualification receipt. The [size ladder](scale-model.md#observed-holdout)
matched 63 source/feed chunk digests; its 514 MB holdout was within both
frozen prediction bounds. Rust format, both generator unit tests, the bounded
Nushell rehearsal suite (with multi-page regressions), and the new probe's
admission guards passed. The engine and goal binaries were unchanged.
The [campaign](campaign.md) treats both results as design evidence, not as a
human workflow win or a capacity qualification.

The compact local evidence bundle
`/tmp/opencode/qoredb-generated-001.tXGfSz/generated-001-evidence.tar.gz`
(SHA-256 `48bdef0ba8ece1f76b2b90e7946f26f4707bea545b37aefce571b3a0a6ef0f29`)
was unpacked and checked against its 108-file manifest. It includes compact
receipts, frozen predictions, failure logs and reproduction source. The
larger generated payloads and store files are separate scratch artifacts.

The [two-unit publication proof](two-unit-proof.md#observed-result) passed
six real process-abort cases, reference-read comparisons, relocation,
fragment corruption controls and a clean-open fan-out check. Format and
workspace all-target/all-feature Clippy with `-D warnings` passed.
**400 workspace tests passed in each of debug and release**, with zero
failures or ignored tests. Both builds also passed the one-file abort/retry
and explicit-repair harnesses and emitted identical two-unit evidence rows.
The opt-in catalog is not a backup-capable product format or a capacity claim.

The local evidence bundle
`/tmp/opencode/qoredb-two-unit.j9UVwg/two-unit-001-evidence.tar.gz`
(SHA-256 `11df139d35e697cfe981849cb35060e484f726edea6d30298ebdf130056bfd5d`)
contains the frozen protocol, tested source snapshot and verification logs.
The unpacked file hashes were checked.

The [catalog recovery contrast](catalog-recovery.md#observed-work) admitted
all 18 cells. Clean and valid-snapshot paths passed the work screen; dirty
Scan and both forced-repair paths read about 700 KB at the largest prefix
with just 19 application payload bytes. The
[packed-unit proof](packed-unit.md#observed-result) passed eight real aborts
around seal and relocation publication. Reference reads and retry receipts
matched, and lookup verified only the requested slices.

Format and all-target/all-feature Clippy with `-D warnings` passed.
**410 workspace tests passed in each of debug and release**, with no
failures or ignored tests. The packed proof rows matched between builds.
The unpacked
`/tmp/opencode/qoredb-catalog-001.gB0JcY/catalog-pack-001-evidence.tar.gz`
(SHA-256 `8a6e2c3d4ac72cfa33fceace72daf5116d288ab53c4b1f3400995179b52dd07a`)
was checked against its manifest. It has separate pre-pack measurement and
final packed source snapshots, frozen protocols, the decision and raw logs.

The [checkpoint fallback](checkpoint-replay.md#observed-fallback) restored
five acknowledged decisions after removing the newest generation. Release
read 8 KiB from the older checkpoint at all three cold sizes; debug's
additional catalog checks grew the reads and refuted the work screen for
that build. Four publication-abort cases and the missing/damaged-evidence
controls passed. Rotation and the older-generation cap preserved receipts.

Format and all-target/all-feature Clippy with `-D warnings` passed.
**440 workspace tests passed in each of debug and release**, with zero
failures or ignored tests. The local bundle
`/tmp/opencode/qoredb-checkpoint-001.2QbbW3/checkpoint-001-evidence.tar.gz`
(SHA-256 `3fa8f43308a50a8a8f1e6ce3dfb65d0ff594a6e653c60261706481c847df911e`)
was unpacked and checked against its manifest. It retains the two build
profiles, raw measurements, decision, frozen protocol and tested source.

The [write-pressure contrast](checkpoint-write-pressure.md#observed-result)
verified all 780 receipts after six process aborts. Its three checkpoint
arms recovered from the older generation after the newest was removed.
The journal failed the byte screen; rotation passed. Two latency-admitted
pairs missed the candidate ACK budget; the third reference missed its own
budget. Replaying the screen from the raw timings gave the same decision.

Format, all-target/all-feature Clippy with `-D warnings`, and **441
workspace tests in each of debug and release** passed with no failures or
ignored tests. Both builds passed the write-pressure smoke case as well as
the one-file abort/retry and explicit-repair harnesses.
The unpacked
`/tmp/opencode/qoredb-write-pressure-001.HLhvWk/write-pressure-001-evidence.tar.gz`
(SHA-256 `20f39e759fa0894fd1c24cf6dd3f18db945b16c2173ef92448b1b1c76b2af17f`)
was checked against its manifest.

The [redo assay and matched lossless test](redo-compaction.md#timed-result)
reduced the journal mean from the previous 76,040 bytes per ACK to
14,334, while the latency screen still failed. All 780 matched receipts
and older-checkpoint recoveries verified. Mixed-format replay, four
lossless publication aborts and damaged-record refusal passed.

Format, all-target/all-feature Clippy with `-D warnings`, and **465
workspace tests in each of debug and release** passed with no failures
or ignored tests. The local evidence bundle
`/tmp/opencode/qoredb-redo-001.X7inCh/redo-001-evidence.tar.gz`
(SHA-256 `48b8900af298d9f00071768bd5300a807dbff880fe858b0a82352c881213848e`)
was unpacked and checked against its manifest. It retains the frozen
selection, both source snapshots, raw runs and independently replayed
pressure screens.

The [ACK phase contrast](durable-phase-attribution.md#observed-result)
independently reconciled every timing roll-up and retained all 780 ACKs
after abort and checkpoint-loss recovery. The two latency-comparable
pairs confirmed the frozen publication-wait rule. The third reference
missed its latency budget and did not count toward the finding.

Format, all-target/all-feature Clippy with `-D warnings`, and **469
workspace tests in each of debug and release** passed with no failures
or ignored tests. The local
`/tmp/opencode/qoredb-ack-phases-001.fjcgYS/ack-phases-001-evidence.tar.gz`
(SHA-256 `2e25dd48af56939dd35efd604763e250090edeb5189645f5b1048d1aa137fd40`)
was unpacked and checked against its manifest. It retains the frozen
attribution rule, tested sources, paired traces and timing cross-check.

The [two-decision publication proof](group-publication.md#observed-result)
passed all three crash points. The paced pairs halved root sync calls and
verified all 780 receipts after abort and older-checkpoint recovery. They
reduced service time without passing the ACK latency gate; journal
barriers were unchanged. Format and all-target/all-feature Clippy with
`-D warnings` passed, as did **478 tests each in debug and release**,
with no failures or ignored tests. The ordinary smoke check exercised
the singleton wait deadline.

The local evidence bundle
`/tmp/opencode/qoredb-group-001.6YKBxE/group-001-evidence.tar.gz`
(SHA-256 `4955c7d6c74f5b44e53c80d7c757b8c035b20079ebbb25cca67313edb4e28623`)
was unpacked and verified against its manifest.

The [shared-journal proof](journal-bundle.md#observed-result) passed
three process-abort points, the mixed-chain replay cap, and missing or
corrupt member refusal. The paced contrast verified all 780 receipts
from the older checkpoint. Root and payload sync counts stayed fixed
while journal syncs halved. All three pairs improved commit service but
missed the ACK latency budget.

Format and all-target/all-feature Clippy with `-D warnings` passed.
**491 workspace tests passed in each of debug and release**, with no
failures or ignored tests. Both paced smoke tests covered the singleton
deadline. The local bundle
`/tmp/opencode/qoredb-journal-bundle-001.9GSGfA/journal-bundle-001-evidence.tar.gz`
(SHA-256 `a657e0696251806bf50f064db855da22ce1513a104758686050cbd1edfe28fff`)
was unpacked and checked against its manifest. Both trace recomputations
matched the archived outputs byte-for-byte.

The [write-path pivot](write-path-pivot.md) used the same verified
traces without running the storage workload again. All **88 offline
model assertions** passed, including rejection of inconsistent traces.
An independent calculation matched the observed and modeled tails
and the fused publication work envelope.

The local bundle
`/tmp/opencode/qoredb-write-pivot-001.IhLBwT/write-pivot-001-evidence.tar.gz`
(SHA-256 `b45f7d5754a741969eea247d68f1328022c49a2e76a58e3b5fcf3e78738d7182`)
was unpacked and checked against its manifest. Its archived source and
trace reproduced the model report byte-for-byte.

The [fused-publication proof](fused-publication.md#observed-result)
passed eight real aborts, final-unit loss and corruption refusal,
older-checkpoint fallback and the eight-decision cap. The cost assay
admitted the paced run. All three candidate arms met the 40 ms ACK
gate with no queue at the sampled boundaries; all 780 matched receipts
and 32 cost-assay receipts were verified after recovery.

Format and all-target/all-feature Clippy with `-D warnings` passed.
**536 workspace tests passed in each of debug and release**, with no
failures or ignored tests. Both builds exercised singleton publication
in the paced smoke case without running the full assay.

The local bundle
`/tmp/opencode/qoredb-fused-001.gwADYo/fused-001-evidence.tar.gz`
(SHA-256 `823f9430a6c120805114df793fc6c66feaf11804a9cfb63454ceddd50be3da47`)
was unpacked and checked against its manifest. Its archived source
hashes matched, and the cost, pressure and rotation calculations
reproduced byte-for-byte.

The [indexed-checkpoint proof](indexed-checkpoints.md#observed-result)
passed the changed-page and growth screens, two process aborts and
exact fallback after losing the newest generation. With an 8.21×
increase in logical catalog size, writes grew only 1.21–1.32×. Four
of six rotations missed the foreground time envelope; no paced
latency claim was made.

Format and all-target/all-feature Clippy with `-D warnings` passed.
**580 workspace tests passed in each of debug and release**, with no
failures or ignored tests. The damage controls accepted a refusal
instead of panicking when the error surfaced during a feed read.
The final build also checks malformed header arithmetic.

The local bundle
`/tmp/opencode/qoredb-indexed-001.zNtwyO/indexed-001-evidence.tar.gz`
(SHA-256 `e5e7228e3f33b995433b4a7c3700ad998efeebf0af6584423c84ac02d390a2b3`)
was unpacked and verified. It retains separate measured and final
source snapshots; the release ladder was not repeated after the
verification fixes. The recorded work screen reproduced byte-for-byte.

In the L06/R07/R08 cut, format and all-target, all-feature Clippy with
`-D warnings` passed. **382 tests passed in each of debug and release**,
with zero failures and zero ignored tests. Both builds also passed the six
engine process-abort scenarios and the explicit-repair admission harness.
Workspace logs and hashes are in `/tmp/opencode/qoredb-l06.lqfoEY/`.

The regression run caught an inode-reuse cleanup hole. Scratch cleanup now
pins the original identities, the competing writer retains its created
descriptor, and the staged recovery executable is pinned without holding
a writable descriptor. Replacement-preservation and actual child-spawn
tests pass. No measured run was repeated after these fixes.

The operator-private R07/R08 evidence archive is
`/tmp/opencode/qoredb-l06.lqfoEY/operational-calibration-evidence.tar.gz`
(SHA-256 `153fc638bee7635b2dfa840570e91495e026462bd090d4389ad7ea4cb89766ea`).
The matching calibration receipts re-scored byte-for-byte offline. Both
holdouts remained sealed; no guidance comparison was run.

In the W05/R06 workspace cut, format and all-target, all-feature Clippy
with `-D warnings` passed. **353 tests passed in each of debug and release**,
with zero failures or ignored tests. Both builds also passed six engine
process-abort scenarios and the explicit-repair admission harness. Logs and
their hashes are in `/tmp/opencode/qoredb-w05.oUVfNY/workspace-final.sha256`
and its sibling files, including the bounded Nushell rehearsal tests.

The operator-private typed reasoning evidence is in
`/tmp/opencode/reasoning-f4/bundle/reasoning-005-006-evidence.tar.gz`
(SHA-256 `9619882c0578f3d1a2c0c0cd45f140aebdf95f844b5cdee4047da2304448bc61`).
It retains the earlier refusal, cap probes, fresh paired receipts and
matched result. No prior holdout was rerun.
An offline recheck tightened cap accounting, rejected duplicate answers
without crediting the first, and bound scored answer bytes to each raw
response. The fresh matched result was byte-identical. The recheck archive
`/tmp/opencode/reasoning-f4/bundle/integrity-recheck.tar.gz` has SHA-256
`0cc2a9245041225cdc8a1b3448f7f40f97421e154b88e5a6bf24e93e15084b14`.

The operator-private [import rehearsal](import-rehearsal.md) outputs and
source are in `/tmp/opencode/qoredb-import-rehearsal-archive/import-rehearsal-evidence.tar.gz`
(SHA-256 `5b2d15259115b8428dfc30b9dbbe340fe831aa342bbd8f30109a413497fafacb`).
Both finalized profiles were synthetic, including the one that exercised
the approved-profile checks.

No existing application data or prototype authority was used. The initial test
profile was single-host Rust/Linux on a sync-honoring local filesystem. These runs
used Linux 7.3.7, XFS and rustc 1.100.1. There is no multi-PB or G01–G09 qualification,
power-loss/media guarantee, bounded full-repair time, multi-host result, or
production throughput claim.

## Build and correctness

| Check | Observed result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings` | pass |
| `cargo test --workspace --all-features --locked --offline -- --test-threads=2` | 117 tests passed, zero failed/ignored, plus four process-abort scenarios |
| `cargo test -p qoredb -p qoredb-cli --release --locked --offline -- --test-threads=2` | 57 tests passed, zero failed/ignored, plus the same four scenarios in release |

The process-abort harness tested both recovery modes with a staged but uncommitted
batch and a completed commit whose caller did not receive the result. After reopen it
checked prior data, atomic visibility, retry identity and grouped feed payloads. It
does not inject a crash inside a sync syscall or simulate loss of power. Other controls
include an altered unselected event in a read frame, missing index entries, a failed
second mutation, changed backup bytes, an attempted restore over an existing empty
directory, and CLI replay accounting across separate processes.

The goal framework passed paired held-out promotion and retention fixtures, rejected
unmatched environments and reused holdouts, preserved a rejected comparison without
moving its champion, pinned gate/policy content, and derived research scores from
labels in the presence of contradictory supplied scores. The retrieval output is
exercised, not yet shown to improve a research agent on unseen tasks across domains.

## Release screen and complete local lifecycle

On fresh disposable roots, ran the release CLI at `--entities 256`, `--cache-bytes
1048576`, `--page-rows 64`, `--reopen-every 1024`, with defaults for the logical-byte
cap. Ran two interleaved repetitions for each recovery mode and each of two
`--events-per-entity` settings:

| Requested events/entity | Retained events | Logical bytes | Mode | Ingest interval across two runs |
|---|---:|---:|---|---:|
| 16 | 4,096 | 860,016 | Scan | 9.845–10.393 s |
| 16 | 4,096 | 860,016 | AllocatorSnapshot | 10.294–10.524 s |
| 64 | 7,118 | 1,500,000 | Scan | 15.802–16.124 s |
| 64 | 7,118 | 1,500,000 | AllocatorSnapshot | 16.368–16.839 s |

All eight screen reports passed their checks. The second profile reached the byte
cap before its requested event cap. The rates are descriptive for synthetic,
sequential, small-batch writes with clean reopens. This did not control device
cache, run concurrent mixed traffic or measure repair latency versus history size;
it does not select a recovery mode for the whole domain.

A separate release run raised the disposable cap to `--max-logical-bytes 6000000`
with `--events-per-entity 64`. It retained **16,384 events in 8,224 transactions**,
3,465,024 logical payload bytes, after eight intermediate reopens and checked final
reopen. A pinned `audit` walked **33 pages** across all transactions, checking the
forward history, time and retry indexes. `backup`, `verify`, and `restore` agreed on
10,407,936 copied file bytes and the same SHA-256. The restored audit matched every
reported page total and retained the same cut. The goal tool took that actual JSON
screen report and returned `Refuted` with exit 3 under the then-current
`qoredb.10tb.v1` gate: it was
synthetic, despite passing its own checks.

## Product storage learning

The Burn Flex CPU training run used 140 synthetic frames and 105 separate holdout
frames. It made **68 compression attempts versus the rule's 105**, with the same
322,895 measured savings bytes on those fixtures. That establishes functionality
and a narrow screening result, not a throughput or cost win on the owner's workload.
The explicitly loaded artifact also ingested and read back a separate 6,200-byte
payload in a 346-byte encoded frame. Rerunning that input returned one replay and
zero newly committed transactions. See [storage policy](storage-policy.md) for
the model's measured-size envelope and deterministic fallback.

## Evidence identity and limits

- Compiled workspace source plus fixtures and lockfile manifest SHA-256:
  `09f58e11e73326c5d74ba823a40456fa91fa503710244fe30796f298e281c23c`.
- Release operator binary SHA-256:
  `cc42dc9f743e24944e1df34bdd93ed19da6b445aa37a0db10727c7715f4829d7`.
- Raw local logs and artifacts: `/tmp/opencode/qoredb-final-gates.7aAv8j/`,
  `/tmp/opencode/qoredb-release.HLZq2P/`, `/tmp/opencode/qoredb-e2e.kgjJsc/`.
  These are development paths, not durable archive guarantees.
- Actual multi-PB qualification needs the read-only dataset inventory, import mapping,
  placement and predeclared bounds in [the baseline profile](baseline-multipb.md).
  This run supplied none of them.
