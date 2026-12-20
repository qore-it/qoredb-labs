# D070 lifecycle replay

Reproduce the D070 projection/proof lifecycle price comparison from [the protocol](lifecycle-protocol.md) and
[frozen plan](lifecycle-plan.json). See the [findings and decision](lifecycle-070.md); this page
covers commands, pins, formulas and report fields. Exit zero or `verified: true` means finite local checks passed, not a
durability, price or qualification decision. Do not repeat the [D069](layout-069.md) trial or overwrite retained evidence.

## Pins and trust boundary

* Plan bytes hash to `64b76e1e02589fd65690efc7692d202ff529d76a74228d1d44da237ba752d28e`; embedded
  `protocol_sha256` is `d7c262284435756efac5686420cb089008762df6f31b43d2b49ab106319e5869`, matching
  [lifecycle-protocol.md](lifecycle-protocol.md). The plan pins width 8, 3 windows, 4 repetitions, 4 contexts,
  `ledger_bytes: 49152`, `projection_bytes: [196608, 81920]`, `receipt_bytes: 4096`, `observer_ns: 1000`,
  `additional_stages: 3`, `local_ns: [1000, 2000, 4000, 16000]`, `order_bps: 573287379`, `decision_rate: 12563`,
  `extra_memory: 16777216` and `qualification_evidence: false`; digests identify bytes, not provenance or permission.
* Plan prior pins: `prices_sha256` `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322` (D063 compact
  finite-prices report), `upstream_sha256` `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d`
  (D064 compact upstream study), `owner_receipt_sha256`
  `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70` (bundled
  [D066 receipt fixture](../../crates/goals/tests/fixtures/owner-066.receipt.json)), `layout_space_sha256`
  `343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6` (D069 layout space) and `layout_receipt_sha256`
  `16d669fdc364a5fe0beb39a5458a2ac7bde4bb4e346c739a9e5ea9f098b4a52f`, the frozen
  [D069 receipt fixture](../../crates/goals/tests/fixtures/layout-069.receipt.json), matching
  [layout-069.json](layout-069.json) `evidence_sha256`. `--layout` is that receipt, not the D069 `space.json`:
  `lifecycle-space` recomputes D069 layout space from `--prices`/`--upstream`/`--owner`, checks digest `343f...`,
  D068 online linkage inside [layout.rs](../../crates/goals/src/convergence/layout.rs), and D069 Base calibration
  (24 histories, useful 996,864 B, ledger growth 2,615,112 B, projection growth 11,483,872 B, peak 43,369 ≤ 49,152 B).
  It does not replay D069's live histories or decision.
* Retained D070 evidence under `/tmp/opencode/qdb-frontier.GJDgqrBp` (read only, local temporary artifacts, not a public
  archive or attestation): `before.json`
  `05856bd70e9963c8c43845593d7149980c9c92f18247a9f7addec5f728ee2ea8`; `space.json`
  `0d3543e8692fab8334920068e49cd3c8785182dbbd0f933c24671d1c81a45fe0`; `live/report.json`
  `9ae9870a7763610af9461ab7457294996afc124f08ce02108105d9f1f474ac96`; **v2** `checked-physical.json`
  `6ab6e62b6ff6e925c37b69233bc5772a1bda20fe680ba2d3628f519e302959bb`; producer `qoredb-reference`
  `1db6a7dc6b3eb4c90830bc3e65fe38c07775f3cc9c8a504def513272fa244b2d`; **v2** checker `checked-goals`
  `0995f3223e780acc47ca5e44b39e22d360306472c2f06358eb6e91d7157404f2`. `before.json` records the original source/binary
  digests, selected frontier cell (`g=100`, `projection=81920`, `pending=false`, `best_clock_ns[0]=1132`,
  `joint[0][0]=1`), `screen: true`, and archive prior `observation-2d91f8f5993ce2980e855282144d254885799e97b57b6683768d7aa77caeea83`
  (40 entries, valid/same true). Report `binary_sha256` must equal the exact `--bin` file; `checked-physical.json` records
  `report_sha256=9ae9...`, `plan_sha256=64b7...`, `space_sha256=0d35...` and `layout_receipt_sha256=16d6...`.

## Why the physical replay is mandatory

The [first observation](lifecycle-logical-070.json) used `qoredb-goals`
`17570299312c78fbc7dfd174ec54389bdb7ef20038ef643d41e880ada45c83a0` and
`verified.json` `4b3af8fef1cf08857a7cb44ed312987461e8ab36b94aeccab4f0fceb67b0c43e`.
**Do not use those files for verification.** Two of 90 adverse cases
passed the logical checker. A syntactically valid replacement genesis
digest was accepted. So was a change to the first vote of voter 0
from 17,457 to 17,456 B in all 16 Guarded histories, with consistent
marks, audit, Publish and LearnRun charges and repinned traces.

`verify-lifecycle` now emits **`qoredb-goals/verify-lifecycle/v2`**
only. The same producer and original raw report were used. Supply
the closed `seed/members` package and `history-000` through
`history-047` trees in `--work`, or point `--stores` at their
common root when replaying separately copied traces. Report and
traces alone are insufficient. Preserve these files without opening
them for writing. `genesis/` is not used as a second independent copy.

* The [storage reader](../../crates/goals/src/order_check/lifecycle/physical/store.rs)
  opens regular single-link files through pinned descriptors on Linux.
  It uses read-only redb, not the QoreDB engine or an executable from
  the evidence tree. It checks the metadata, frame count and sequence,
  `QTF1` length and hash, deterministic raw or LZ4 encoding, decoded
  put transaction, event identities, sizes and counters. This generated
  profile bounds stores at 16 MiB, transactions at 1 MiB and seed
  manifests at 8 KiB. It does not support arbitrary store layouts.
* The [physical checker](../../crates/goals/src/order_check/lifecycle/physical.rs)
  recomputes the external seal from all 16 seed stores, their manifests,
  members, terms, owner identities, actual bytes, initial head and
  decoded costs. Every history must extend that exact prefix. It checks
  the two active voters' wire volumes, terms 2–4, all acceptance and
  proof mutations, installed tags and owner object keys. The charges
  come from sequences 4/6/8 for votes and 5/7/9 for proofs, eight
  catalog frames and one frame per owner per window. The other voter
  and learner must still have the seed frames.
* `physical` records 768 history stores, 4,848 frames (23,072,768 B
  including seed prefixes and elections), 288 votes, 288 seals and 288
  projection checks. `inventory_sha256` hashes the ordered history,
  member, store name, file length and file digest tuples. Retained pin:
  `3eb8127b0ed3513ff96d3f1b5e34d27d52a00b7bd3e61af0af6d50be3ce9c4bd`.
  This is a new audit of existing closed files. It does not authenticate
  their source, program execution, historical clocks or arbitrary indexes.
* All 90 cases failed under v2 as did eight additional physical faults.
  See `challenges/results.json` for the original mutations and
  `checks-physical/{rejections,physical}.json` for the revised outcomes.
  The v2 receipt differs only in its schema and new physical section.

## Fresh, retained and reflink workflows

Replace uppercase placeholders literally, not as environment variables. `D063_JSON`/`D064_JSON` are compact reports
hashing to the pins above (reuse existing pinned files or produce per [finite-replay.md](finite-replay.md) /
[upstream-replay.md](upstream-replay.md); D070 never replays those producers). Use a fresh `--out` path and a new
`FRESH_LIFECYCLE` directory; `--out` rejects existing paths and `lifecycle-order --generated` creates its directory with
`mkdir` (rejecting an existing directory), genesis, seed, 48 `history-000..047` directories, 48 `wave-000..047.json`
traces, then `report.json` (canonical bytes ≤ 4 MiB). `EXACT_LIFECYCLE_PRODUCER` is the exact binary that ran
`lifecycle-order` (its hash must equal `report.binary_sha256`); `REPORT_SHA256` is the fresh digest printed by the
producer. `lifecycle-space` is deterministic and reproduces `0d3543...`; `verify-lifecycle` recomputes lifecycle space
and D069 layout space. Omit `--out`/`--json` for a pretty summary; with `--out` the goals tool writes compact JSON with
`sync_all` and still prints its digest; without `--out`, `--json` prints the full report. Never reuse retained
`9ae987...` for a fresh run: timed samples change bytes.

Fresh workflow — commands are identical in Nushell and Bash:

```nu
cargo build --release --locked -p qoredb-reference --bin qoredb-reference
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals lifecycle-space --plan docs/research/lifecycle-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --out FRESH_SPACE.json --json
sha256sum FRESH_SPACE.json
target/release/qoredb-reference lifecycle-order --generated FRESH_LIFECYCLE
sha256sum target/release/qoredb-reference FRESH_LIFECYCLE/report.json
target/release/qoredb-goals verify-lifecycle --plan docs/research/lifecycle-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --bin EXACT_LIFECYCLE_PRODUCER --work FRESH_LIFECYCLE --sha256 REPORT_SHA256 --out FRESH_VERIFY.json --json
sha256sum FRESH_VERIFY.json
```

Retained workflow — commands are identical in Nushell and Bash; `D063_JSON`/`D064_JSON` may be the recorded
`/tmp/opencode/qdb-prices.J8QqMZ9X/priced.json` and `/tmp/opencode/qdb-upstream.cMti9WdD/routing.json` or any
byte-identical files matching the pins:

```nu
sha256sum /tmp/opencode/qdb-frontier.GJDgqrBp/before.json /tmp/opencode/qdb-frontier.GJDgqrBp/space.json /tmp/opencode/qdb-frontier.GJDgqrBp/live/report.json /tmp/opencode/qdb-frontier.GJDgqrBp/checked-physical.json /tmp/opencode/qdb-frontier.GJDgqrBp/qoredb-reference /tmp/opencode/qdb-frontier.GJDgqrBp/checked-goals
/tmp/opencode/qdb-frontier.GJDgqrBp/checked-goals verify-lifecycle --plan docs/research/lifecycle-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --bin /tmp/opencode/qdb-frontier.GJDgqrBp/qoredb-reference --work /tmp/opencode/qdb-frontier.GJDgqrBp/live --sha256 9ae9870a7763610af9461ab7457294996afc124f08ce02108105d9f1f474ac96 --out FRESH_VERIFY.json --json
sha256sum FRESH_VERIFY.json
```

A fresh verifier output from those inputs and checker reproduces bytes hashing to `6ab6e6...`. For a reflink replay,
copy the complete `live` tree to a new destination on a reflink-capable filesystem (it must not already exist;
`--reflink=always` fails rather than falling back), recheck the hashes above, and run `verify-lifecycle` against the copy
with `--work COPY_DIR` and fresh `--out`; it should reproduce the same `6ab6e6...` receipt. A reflink saves space and shares extents; it is not
an independent copy, medium or backup and proves no provenance.

Nushell:

```nu
^cp --reflink=always -a /tmp/opencode/qdb-frontier.GJDgqrBp/live COPY_DIR
```

Bash:

```sh
cp --reflink=always -a /tmp/opencode/qdb-frontier.GJDgqrBp/live COPY_DIR
```

## Formulas, report fields and checks

* Flags are fixed in [usage.rs](../../crates/goals/src/usage.rs) and [order_check.rs](../../crates/goals/src/order_check.rs):
  `lifecycle-space --plan --prices --upstream --owner --layout [--out] [--json]`; `verify-lifecycle` adds
  `--bin --work --sha256 [--stores]`; `--json` is global and unexpected flags raise `unexpected flag --...`. Inputs in
  [progress.rs](../../crates/goals/src/order_check/progress.rs): `--plan` hashes `64b7...` (≤64 KiB); `--prices`,
  `--upstream`, `--owner`, `--layout` match plan pins (≤4 MiB); `--bin` is a regular file ≤256 MiB matching
  `report.binary_sha256`; `--work` is a real directory whose `report.json` canonical bytes are ≤4 MiB and hash `--sha256`;
  each `wave-NNN.json` is ≤2 MiB and pinned by `history.wire_sha256`; outputs are ≤4 MiB, each cold calendar ≤512 KiB.
  Producer is [dispatch_order/lifecycle.rs](../../crates/reference/src/dispatch_order/lifecycle.rs) with
  [order/lifecycle.rs](../../crates/goals/src/order/lifecycle.rs), [dispatch_order/layout.rs](../../crates/reference/src/dispatch_order/layout.rs),
  [dispatch_order.rs](../../crates/reference/src/dispatch_order.rs), [publication.rs](../../crates/engine/src/quorum/replica/publication.rs)
  and [closure/observation.rs](../../crates/engine/src/quorum/replica/closure/observation.rs).
* Cold calendar in [upstream/lifecycle.rs](../../crates/goals/src/convergence/upstream/lifecycle.rs) (`qoredb-goals/upstream-lifecycle/v1`,
  two entries: full 196,608 and frontier 81,920): `per=ceil((projection+49152)/2)*12563`, `hot=3*per`,
  `stock=hot*86400`, `space=ceil(stock*2*100/80)`, `audit=ceil(stock/2592000)`, `repair=ceil(per*86400/604800)`,
  `order=573287379+repair`, `search=835584000` for frontier else 0. Adds 16 MiB above D069's 9,854,976 B reserve
  (`EXTRA_MEMORY=9854976+16777216`); pool `3*hot+audit+2*repair+search` (first-phase search scaled by scenario burst),
  source `ceil((2*hot+audit+search)/6)+repair`, target `2*per+repair`; charges CPU for a pass over
  `hot+audit+repair+2*search` per second at each point's byte rate.
  Sweeps three owner/width points `(2,11)`, `(3,8)`, `(6,4)` on 50 Gbit/s `one-cycle` and 100 Gbit/s `two-fixed`,
  100–300% provision, retaining first fit plus preceding failure or max-capacity failure. Flat no-retirement sensitivity
  is reported, never assumed as a storage policy. `cold` fields include `schema`, `plan_sha256`, `prices_sha256`,
  `projection`, `projection_kind`, rates, `no_retirement`, `fits`, `links` with `route`/`service`/`points`/`first_fit`/`witness`,
  and false qualification/hardware/representative/deployment flags.
* Clock grid in [clock.rs](../../crates/goals/src/convergence/lifecycle/clock.rs): 2,304 cells = 1,152 Base/View
  points × 2 projections; rows 112 (14 D069 clock rows × 4 link/pending × 2 losses) filtered from the D069 layout
  space. At `rate=bytes_ns`, `extra_ns=ceil((49152+2*projection+2*4096)/rate)` and
  `support_cpu_ns_s=ceil((hot+audit+repair+2*search)/rate)`. For each D069 Base row (`turns=checks+3`):
  `work=ceil(work/rate)+ceil(online/rate)+ceil(extra/rate)+caller+extra_ns`,
  `booked=checks*check_ns+3*write_ns` for the original D069 work. The three additional serial durable stages after
  the vote each charge D elapsed and 2D CPU. Require
  `time=local+count*(work+booked+wire_ns+2*flight_ns*turns+1000+vote+3*D)` ≤ `budget` and
  `cpu=local+count*(work+4*booked+2000+6*D)+ceil(support_cpu_ns_s*budget/800000000)` ≤ `4*budget`. Check D in
  `[1000,2000,4000,16000]` and vote protection steps `[16000,32000,646641]`; `max_local_ns` is the largest funded
  integer D, `next_ns=max_local_ns+1` must fail (null => 0 must fail), `binding` names the worst row, `cpu_binding`
  records CPU binding, `fits[4]` covers the four D values, `equal_fit` covers D equal to the vote step. Cold fit comes
  from the corresponding projection's calendar link. `qoredb-goals/lifecycle-space/v1` fields: `schema`, `plan_sha256`,
  `layout_space_sha256`, `layout_receipt_sha256`, `calibration`, `cold`, 2,304 `cells` (`price`, `projection`,
  `cold_fit`, `extra_ns`, `support_cpu_ns_s`, `limits[3]`), `summary` (`cells`, `vote_ns`, `local_ns`, 8 `groups` with
  `projection,g,pending,paired,best_clock_ns[3],joint[3][4],equal_price_counts[3]`, `scalar_admitted`,
  `combined_positions: 8`, `second_full_over_pending: false`), false flags and `limits`. Each group pairs 144 early/late
  prices; joint counts require the same price across early/late, all 14 rows, CPU and cold fit. Observed: only
  `projection=81920` at `g=100` has fits — `best_clock_ns=[1132,null,null]`, `joint[0][0]=1`,
  `equal_price_counts=[0,0,0]` for pending false/true; `scalar_admitted: true`; full projection has none. Eight cells
  have any fit: `projection=81920`, `g=100`, flight 500 ns, bytes/ns 32, check/write 500/500 or 500/1000 or 1000/500
  early and 500/500 late, each for pending false/true.
* Live report `qoredb-reference/lifecycle-order/v1`: `schema`, `plan_sha256`, `binary_sha256`, `qualification: "none"`,
  `domain[16]`, `genesis_sha256`, 48 `samples`. Each sample: `arm` (`{frontier,passive}`), `base` (layout sample:
  `case`, `history`, `records[3]`, `rounds`, `frames`, `voters`, `readback[2]`, `startup_ns`, `cpu_ns`, `audit_ns`),
  `receipts[3]`, `drained[3][2]`, `mailbox_bytes`, `ranking` (3 cuts × 2 probes of hit tuples
  `[key,transaction,ordinal,numerator,denominator,sha256(text)]`, ≤64), `groups[3][2]`, `search_ns[3][2]`. History is
  the wave sample (`case`, `wire_sha256`, timestamps, 3 `steps` with `ack/read/flushed/end` and two `members` marks,
  `totals`, `cuts`/`recovered`, `views_sha256`, `reopened_views_sha256`, `live_retries_sha256`, `retry`,
  `reopened_head`). Each observation is `{capture: null|[Capture;2], sync_end_ns: u64|null, checked_ns, audit:[Mark;2]}`;
  `Capture` has `member, term, domain, generation, through, policy, digest, interval[2]`; each drained `Reading` has
  `ledger, projection, blocks, block_bytes, postings, installed, proof_through, catalog_commits, owner_commits`.
  Observed domain `[168,35,75,61,34,166,21,151,100,199,109,44,187,213,21,195]`, genesis
  `dd3c56f0d8293c09e759c3cf2556353d16fe997dcf75b673ea8c7c9d1756bdd5`.
* Controls and marks in [dispatch_order.rs](../../crates/reference/src/dispatch_order.rs) and
  [dispatch_order/lifecycle.rs](../../crates/reference/src/dispatch_order/lifecycle.rs): 4 repeats × 3 workloads
  (Guarded, scalar Reply, pending Reply) × 4 arms (full/sync, full/passive, frontier/sync, frontier/passive) = 48
  histories × 3 windows = 144 windows, arms rotated through all four positions. Frontier enables
  `enable_search_frontier` on both voters (omits derived postings on subsequent local writes; existing tile formats and
  all decisions/domain unchanged); passive enables `enable_activation_receipts` (per-voter bounded slot; loss/duplicate/
  overwrite/stale evidence fails the trace, not a vote). Synchronous arms take two marks immediately after ACK and before
  the first post-ACK broadcast (`sync_end_ns` recorded; `capture: null`); passive arms take no inspection in that gap and
  consume a bounded per-voter activation mark once after read (`capture: Some`; `sync_end_ns: null`;
  `mailbox_bytes=2*ACTIVATION_BYTES=512` ≤ 4,096). Both reconcile marks against a full post-read audit before drain;
  each window requires `ack < read < checked < flushed < end`, `sync_end` inside the gap, capture interval inside the
  two voter applications with term 2, domain, generation 1, `through=(g+1)*8`, policy 0 and tip digest, one LearnRun
  charge per voter (`checked_frames=1`, `checked_bytes=vote_bytes`), and `buffer_bytes` (receipt + members JSON plus
  mailbox) ≤ 4,096 (observed peak 1,744 B). No receipt is a vote; all audit work is charged to the complete interval,
  and no whole gap is subtracted.
* Time intervals and growth in [order_check/lifecycle.rs](../../crates/goals/src/order_check/lifecycle.rs) and
  [metrics.rs](../../crates/goals/src/order_check/lifecycle/metrics.rs): `gap_ns` = first post-ACK broadcast begin minus
  `ack_ns`; `sync_ns` = `sync_end_ns-ack_ns` (0 passive); `capture_ns` = max activation interval (0 sync); `verify_ns`
  = `checked_ns-read_ns`; `drain_ns` = `flushed_ns-checked_ns`; `accounting_ns` = `end_ns-flushed_ns`;
  `through_read_ns`/`complete_ns` come from the replayed layout windows. Per window over both voters, `ledger` and
  `projection` are drained growth increments, `block_bytes`/`postings` are drained block/work increments validated against
  [blocks.rs](../../crates/goals/src/order_check/lifecycle/blocks.rs), and
  `frame_fit = ledger <= 49152 && projection <= (196608 full or 81920 frontier)`; `frame_bytes` remains the stored vote
  frame growth through ACK from the layout replay. Observed `summary`: 48 histories, 144 windows, 288 records,
  2,304 reopened values, 1,200 prefixes, 288 ranked queries, 288 post-read audits, 3,024 jobs, 1,104 rounds, peak buffer
  1,744 B, 128/144 `frame_fits` (72/72 full, 56/72 frontier; max ledger 37,891; max projection 181,044 full and 88,516
  frontier), 0/144 `live_fits`; growth totals by frontier flag: ledger 2,615,544 both, projection 11,480,624 full vs
  5,485,248 frontier, block bytes 9,388,192 full vs 983,392 frontier, useful 996,864 per subset (repeated data, not
  distinct retained history). `passive_marks` and `sync_marks` count **voter marks**: 72 windows × two voters
  for each observer. `wins` are `gap/through_read/complete`
  versus control; `controls` are `self/full_sync/full_sync/frontier_sync`; each mode has 4 arms with `first`/`later`
  medians and `later_wins`, and `best_joint_later` 0.
* Independent checks: verify pins plan, D063/D064, D066 receipt and D069 receipt fixture; recomputes lifecycle and D069
  layout spaces and requires `scalar_admitted: true`; validates canonical report bytes, schema, `qualification: "none"`,
  exact producer binary, wave trace audit, `layout_ledger` readback/charge agreement, selected records/voters, ranked
  oracle in [rank.rs](../../crates/goals/src/order_check/lifecycle/rank.rs) (exact scores `num/den` with
  `num=4*freq*total_len`, `den=num+total_len+3*doc_len*n`, descending ratio then key/transaction/ordinal, misses,
  historical cuts 8/16/24, positive term and `absent-d070`,
  group counts `[1,0]`/`[g+1,0]` full and `[work.groups,work.groups]` frontier, `search_ns` 1..=120,000,000,000),
  independent block/posting reconstruction, storage drain slots
  (`installed=proof_through=(g+1)*8`, `catalog_commits=slot/8`, `owner_commits=slot/4`), budget/ordering checks,
  balanced arm rotation, and matched tip/records/input digest/member marks across samples of the same shape with equal
  drained readings when frontier matches and equal mailbox bytes when passive matches. A second independent integer model
  in [lifecycle_prices/replay.rs](../../crates/goals/tests/lifecycle_prices/replay.rs) validates the space report and
  checks mutation/CLI input rejection inside the `finite_prices` integration suite using the D063/D064 reports
  generated by that suite. `verify-lifecycle`
  replays the 48 histories and 144 windows without making a decision or rerunning D063/D064/D068/D069 producers.
* Limits: local trusted generated voters only — no authenticated remote transport, independent storage, power-loss,
  media/device guarantee, filesystem durability, attested clock or hardware timing inference; no equivalent physical
  device or qualification claim. Reported ledger, projection and frame growth counts stored frames or serialized
  growth, not physical traffic, media writes, RSS or measured read bytes. Reserves are limits to test, not device
  predictions; no hot prefix is retired and no retirement credit is allowed without separately checked cold coverage;
  the conditional cold calendar and short local service are sensitivities, not observed protection or a durability
  guarantee. No representative workload, deployment authority or qualification is established. Stop on changed
  semantics, unpriced work, missing evidence, failed absolute budgets or changed result.
