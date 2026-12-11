# QoreDB campaign: product and framework

**Keep two goals in view.** QoreDB needs to hold and serve at least 10 TB of
retained representative payload under owner-declared limits, without dropping
the [nine product goals](contract.md) or the path to petabyte scale. The
[goal framework](goal-framework.md) needs to help us make those decisions with
less work and no weaker verification. Burn's physical storage policy is separate.

| Milestone | QoreDB decision | Framework decision |
|---|---|---|
| **1. Rehearse one approved slice** | Can we interrupt, resume and verify a restored copy against the source? Use observed time and space to choose the next size or one fix. | Can an evidence receipt replace manual stitching of reports without hiding a blocker? Check this on real operator work, not just a synthetic pass. |
| **2. Scale on the intended placement** | Run the smallest larger test that resolves the measured constraint. Exercise sustained ingest, temporal serving, maintenance, recovery and restore under declared limits. Compare recovery modes only where that choice matters and keep the same ACK guarantees. | Reuse the checked workflow and record costly misses. Change one part of the workflow only when a fresh comparison can tell whether it helps. |
| **3. Qualify the actual baseline** | Measure retained representative bytes, all required modes and costs against the [10 TB gate](baseline-10tb.md). Keep the nine product guarantees and larger-scale design constraints visible. | Keep the verifier fixed across each comparison. Reuse the smallest workflow that works; claim transfer only after it helps on a different task. |

## Current decision: can an approved slice be rehearsed?

**No real rehearsal is admitted yet.** The disposable import/restore mechanism
has passed; rerunning the fixture won't answer the next product question. The
owner needs to supply an approved read-only export (start with a slice within
the [64 MiB rehearsal bound](import-rehearsal.md)), the pinned manifest/mapping
for IDs, transactions, event time and deletes, matching signoff, and writable
placement with headroom for the store, backup and restore. Declare the scope and
deadline first. The larger qualification also needs agreed ingest, latency,
audit and recovery/restore limits. Do not use an old prototype's authority.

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

Keep the existing runbook as the baseline. On the first real campaign cycle,
compare runbook review with runbook plus the receipt on up to four matched pairs
of fresh operator tasks. Match by scope and the decision needed; vary the order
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

The adapter smoke test used two existing disposable packets (both 149/149
runner checks, 237 retained payload bytes) and two separate negative controls:
a missing verify receipt and a stale restore receipt from the other store.
Both valid packets were recorded; both altered packets were blocked and retained.
No import matrix was rerun, and this did not measure operator time or prove a
workflow win. Receipts, inputs and history are in
`/tmp/opencode/qoredb-campaign-001.75EWHd/` (local scratch).

## When to refine

Name the next decision, the cheapest trustworthy observation that could change
it, and the stopping rule before starting. Reuse existing evidence where it
answers that decision. After the result, choose one action: advance, fix a
measured blocker, or record the external input needed. Don't start another
synthetic matrix or learning study unless a concrete decision is still in doubt
and the study can resolve it. Update this page when the decision changes; keep
the details in the runbook, gate or evidence record that owns them.
