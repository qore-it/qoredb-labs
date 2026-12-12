# QoreDB campaign: product and framework

**Keep two goals in view.** QoreDB needs to hold and serve at least 10 TB of
retained representative payload under owner-declared limits, without dropping
the [nine product goals](contract.md) or the path to petabyte scale. The
[goal framework](goal-framework.md) needs to help us make those decisions with
less work and no weaker verification. Burn's physical storage policy is separate.

| Milestone | QoreDB decision | Framework decision |
|---|---|---|
| **1. Model and screen the path to 1 PB** | Rehearse an interrupted import and verified restore once. Test storage and ingest scaling with the same generated shape at a few sizes; hold back the largest to test the fit. | Can an evidence receipt replace manual stitching without hiding a blocker? Check it on the same decision, and keep the simpler default if the result is inconclusive. |
| **2. Prove the scalable layout** | Test two bounded units through publication, interruption, retry and pinned reads; separate cold history from the work needed for readiness. Test larger bytes only when they can resolve a remaining resource or layout decision. | Reuse checked evidence and work on the uncertainty most likely to change the design, not the benchmark easiest to rerun. |
| **3. Qualify the actual baseline** | Measure retained representative bytes, all required modes and costs against the [10 TB gate](baseline-10tb.md). Exercise serving, recovery, and maintenance on intended placement without weakening ACKs or pruning the nine product goals. | Keep verifiers fixed. Reuse the smallest workflow that works; claim transfer only after it helps on a different task. |

## Current decision: can checkpoint preparation leave the writer without growing replay?

There is no owner export available. The authorized generated rehearsal passed
with **576 transactions, 618 events, 32.1 MB retained**, and a verified restore.
The [size ladder](scale-model.md#observed-holdout) checked the same generated
shape up to 514 MB. It supports a planning model for that shape, not 10 TB
qualification or a reason to keep increasing data volume now.

The [two-unit proof](two-unit-proof.md#observed-result) passed all three crash
windows in both recovery modes. Relocation preserved pinned reads, and cold
fragment count did not increase payload opens on clean startup or a fixed
lookup. This supports the local publication protocol, not the file-per-fragment
layout or the cost of catalog recovery.

The [catalog contrast](catalog-recovery.md#observed-work) kept payload fixed
at 19 bytes. Clean opens and dirty opens with a valid allocator snapshot
stayed under the work budget. Dirty Scan and both forced repairs did not:
catalog reads grew from roughly 82–86 KB to about 700 KB.

The [checkpoint fallback](checkpoint-replay.md#observed-fallback) preserved
the same ACK, retry, pack and read contract after losing the newest
checkpoint. Release read 8 KiB from the older checkpoint at all three
tested cold sizes, plus five bounded journal records. Debug's additional
catalog checks still walked cold metadata. The [packed-unit proof](packed-unit.md)
reduces referenced payload files, not catalog repair.

The [write-pressure contrast](checkpoint-write-pressure.md#observed-result)
kept the older-generation recovery bound and verified every receipt. It
missed the latency screen in both comparable pairs. Journal bytes exceeded
the budget in all three; checkpoint rotation passed its component screen.
The [lossless record](redo-compaction.md#timed-result) then met the byte
screen in all three pairs, but the queue still grew.
[ACK phase timing](durable-phase-attribution.md#observed-result) showed
about 7.5 ms in journal and root syncs per ACK in the two comparable pairs.
Root syncs were the larger measured wait; encoding was small.

The [shared-root proof](group-publication.md#observed-result) halved
root sync calls and cut mean commit service by 11–19%. The pair was
atomic across crashes and exact on retry, but the latency screen still
missed. The journal still synced each decision individually.

The [journal-bundle contrast](journal-bundle.md#observed-result) halved
journal sync calls, verified all 780 receipts and cut mean commit service
by 11.6–12.4%. Bundled ACK p99 was still 684–730 ms against the 40 ms
work budget. Payload syncs are now the largest measured wait at about
5.5 ms per ACK, but targeting that phase in isolation is not enough.

The [write-path pivot](write-path-pivot.md#what-local-tuning-can-buy)
ruled out payload-only tuning. A [single durable authority](fused-publication.md#observed-result)
then passed the crash and final-unit loss controls and the paced gate:
13.1–14.3 ms ACK p99 versus 599–614 ms for the matched control. All
780 receipts recovered from the older checkpoint. Keep fusion opt-in;
this is not a reason to tune the same writer further on the same fixture.

The [indexed checkpoint proof](indexed-checkpoints.md#observed-result)
reused unchanged pages and recovered after newest-generation loss.
With the same tail requests, an 8.21× larger catalog increased
generation writes only 1.21–1.32×. Four of six rotations still missed
the 21.4 ms foreground planning envelope. Keep the indexed format
opt-in and do not count bounded bytes as a latency pass.

**Test bounded overlap next.** Build the smallest proof of preparing
a checkpoint from an earlier immutable cut while the writer continues
to publish. Model the space left in the eight-decision window first:
with the current four-decision cuts, the writer can already be at the
cap when rotation starts. Verify the root switch, stalled-builder
backpressure, and older-checkpoint fallback under real aborts. Stop
if overlap needs a larger replay window or merely hides maintenance
debt. Keep reclamation of shared packs and payload placement separate
from this test.

Representative qualification still needs a read-only source and approved
placement and limits; it does not block developing the architecture.

## Record rehearsal evidence

After the [bounded rehearsal](import-rehearsal.md#commands), record its evidence:

```sh
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals record-rehearsal \
  --evidence-dir "$work/evidence" --archive "$archive" --json
target/release/qoredb-goals history --archive "$archive" --task import-rehearsal
```

Keep the archive in a private location outside the source. The command reads
only `summary.json`, `checks.json`, `backup.json`, `verify.json` and `restore.json`
in the evidence directory (regular files, at most 4 MiB each). It checks the
required reconciliation and guards, resume counts, and that the separate package
receipts agree with this store and backup. It binds the exact file hashes and
keeps compact reported counts, wall time and space in the existing goal archive,
without storing paths or payloads there. Keep the raw evidence separately.

- **Exit 0 (`checked`):** the packet is consistent. For a reviewed real slice,
  use the reported time and space to plan the next run; don't extrapolate a
  qualification.
- **Exit 3 (`blocked`):** a completed packet is missing or contradicts evidence;
  resolve the named blocker before scaling. The blocked attempt stays archived.
- **Exit 1:** no readable completed rehearsal summary or an I/O/archive error.
  An early launcher refusal has no completed summary; keep its bounded logs.

Identical observations return the existing entry. Observations are not
qualification records, champions, promotion rounds, or research holdouts.
`declared_approved` is only a source declaration, not an approval by the
framework. The receipt checks recorded outputs, not the source, package bytes,
or whether the operator really ran independent commands. Use a current goal CLI
to open archives containing observations; older readers don't know that entry type.

## Measure whether the workflow helps

Keep the existing runbook as the baseline. Compare runbook review with runbook
plus the receipt on up to four matched pairs of fresh operator tasks. Match by
scope and the decision needed; vary the order
and don't let the same reviewer see both copies of an identical packet. Pin the
expected decisions from the raw evidence before review, and score against those
checks without knowing the workflow used. The decision is to repair a packet,
obtain missing owner inputs, or use a verified slice to plan the next size.

Record active operator minutes (including setup and corrections), retries, and
false approvals per task. Do not substitute rehearsal wall time for operator
time. Keep the assisted workflow only if it makes no false approvals, is at
least as correct on the other decisions, and either cuts active time by at least
20% without extra retries or removes retries without increasing active time.
Stop after the four pairs or 45 active operator minutes, whichever comes first.
If real tasks are unavailable or the comparison is inconclusive, keep the
runbook as the default. Do not manufacture failures or open a sealed holdout to
show improvement.

The [first operational review](generated-rehearsal.md#workflow-result)
agreed on the product decision but did not show that the receipt improved the
workflow. Keep it as an optional record, not a required extra step.

## When to refine

Start with the global shape: what must remain true at 1 PB and what actually
grows? Write the simplest model, then attack the assumption whose failure
would change the layout or workflow. Choose the cheapest trustworthy check
and a stopping rule. If useful evidence already exists, reuse it. After the
check, either advance, fix the measured blocker, or identify the external input
needed. Apply the [refine-or-pivot rule](goal-framework.md#experiment-admission-refine-or-pivot)
whenever an absolute gate fails. Update this page when the decision changes,
not for every detail.
