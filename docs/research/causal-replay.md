# D072 causal replay

Reproduce D072 from [causal-plan.json](causal-plan.json) through `causal-space`, `causal-order --generated`,
`verify-causal` and retained XFS reflink replay. See [protocol](causal-protocol.md), [evidence boundaries](causal-evidence.md),
[sources](causal-sources.md), [D071 findings](native-071.md), [D071 replay](native-replay.md), [D070 replay](lifecycle-replay.md),
[campaign](../campaign.md) and [D072 findings](causal-072.md). Exit zero or `verified: true` means finite local checks passed,
not a price, availability, deployment or qualification decision. Do not repeat the trial or overwrite retained evidence.

## Pins and trust boundary

* File digests: [causal-plan.json](causal-plan.json) `15607b9ad32353c281d73aa65b961527419e17c61cce36c0d29557206a6de510`; [causal-protocol.md](causal-protocol.md) `e8666e41231addda0502cd3dc660116d27381902b66b33f2b4a575b1d36350de`;
  [causal-sources.md](causal-sources.md) `9a829b3460ca1f658502ad4b6ec13f195fc37ce400a1d43f060c86c71d35790e`; [causal-evidence.md](causal-evidence.md) `25ee89e8a37a3a60b045d8724c83108a166a4479b9089ea2f5717c0514457e2b`.
* Plan pins: prices `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322`
  (`/tmp/opencode/qdb-prices.J8QqMZ9X/priced.json`); upstream `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d`
  (`/tmp/opencode/qdb-upstream.cMti9WdD/routing.json`); owner `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70`
  ([fixture](../../crates/goals/tests/fixtures/owner-066.receipt.json)); layout `16d669fdc364a5fe0beb39a5458a2ac7bde4bb4e346c739a9e5ea9f098b4a52f`
  ([fixture](../../crates/goals/tests/fixtures/layout-069.receipt.json)); lifecycle v2 `6ab6e62b6ff6e925c37b69233bc5772a1bda20fe680ba2d3628f519e302959bb`
  ([fixture](../../crates/goals/tests/fixtures/lifecycle-070.receipt.json)); native `0d57c1cde85ac8182f710775250bf4a3c9f7b0903e4dbe85f21f1d0876bd40d6`
  ([fixture](../../crates/goals/tests/fixtures/native-071.receipt.json)); native space `01314dab30942d09217ebed7d30451cbcf38ada3ec468ea2f00271d3f6361890`.
  Plan fixes width 8, windows 3, repetitions 8, members 3, contexts 4, transfer 31,232 B, transfer passes 61,440 B, order 1,083,273,391 B/s,
  seal period 3 and `qualification_evidence: false`.
* Retained `/tmp/opencode/qdb-causal.Nne980Uo` (read only, temporary local files, not an archive or attestation): `before.json` `2eb1d7c051254d98047e66e2371662315de16ade5f23ab3d7c232dd715873396`;
  `space.json` `fb4f29bdd857d768308d671a349a5faa2586954641d433dfb9051779c6701218`; `live/report.json` `a2be60f3e80249f9a09f159ac6c26a4b149a26e09fc09c3c76a8962073d1c714`;
  `verified.json` `2024a2b763955fc64f37a259ad405a17edf175278d521a70e05907803a023fb9`; `qoredb-goals` `9c2d5372a27d97e71cd0020e082e1de9065439237987fb81368a71c0df3dfdfa`;
  `qoredb-reference` `66d8465825cdf2baee96321e3dd9d198248fdf670b25236d260dd378e5e54ddf`. The pinned producer is `qoredb-reference`
  (matching `report.json.binary_sha256`); the pinned checker is `qoredb-goals` (matching `before.json.binaries`). A later workspace build need not reproduce either binary.
* Raw `live/report.json` (`qoredb-reference/causal-order/v1`) has qualification `none`, domain
  `[249,242,44,204,202,54,28,148,178,119,99,191,173,194,13,240]`, genesis `6c8c47e52edec3a7ada9bc313b1901b2e4bf756830f889a93bce05115e8e8725`
  and 192 sample pins. `verified.json` (`qoredb-goals/verify-causal/v1`) says `verified: true`, pins report/plan/binary/space/receipt, reports
  physical inventory `5ffca62362b46ed4ae8284562eef915591f1c20baa1cfe6fb845d095e4c51496`, and sets hardware, deployment, representative and
  qualification flags false.

## Fresh workflow

Replace placeholders literally, not as environment variables. `FRESH_SPACE.json`, `FRESH_VERIFY.json` and `FRESH_CAUSAL_DIR` must be new; commands are identical in Nushell and Bash. Stop unless `causal-space` reports `summary.admitted: true` before engine work.

```nu
cargo build --release --locked -p qoredb-reference --bin qoredb-reference
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
sha256sum target/release/qoredb-reference target/release/qoredb-goals
target/release/qoredb-goals causal-space --plan docs/research/causal-plan.json --prices /tmp/opencode/qdb-prices.J8QqMZ9X/priced.json --upstream /tmp/opencode/qdb-upstream.cMti9WdD/routing.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --out FRESH_SPACE.json --json
sha256sum FRESH_SPACE.json
target/release/qoredb-reference causal-order --generated FRESH_CAUSAL_DIR
sha256sum target/release/qoredb-reference FRESH_CAUSAL_DIR/report.json
target/release/qoredb-goals verify-causal --plan docs/research/causal-plan.json --prices /tmp/opencode/qdb-prices.J8QqMZ9X/priced.json --upstream /tmp/opencode/qdb-upstream.cMti9WdD/routing.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --bin target/release/qoredb-reference --work FRESH_CAUSAL_DIR --sha256 FRESH_REPORT_SHA --out FRESH_VERIFY.json --json
sha256sum FRESH_VERIFY.json
```

`causal-order` rejects an existing directory, creates genesis/seed, `history-000..191`, `wave-000..191.json`, `sample-000..191.json`,
288 `selected-*.q71` exports for native arms and canonical `report.json`, printing its fresh digest. Fresh timing bytes differ from
`a2be...`; never reuse that pin for a fresh run. `verify-causal` requires `--bin` to hash to `report.binary_sha256`, recomputes
`causal-space`, requires admission and replays stores.

## Retained and XFS reflink replay

These commands use the pinned binaries and reproduce deterministic `space.json` (`fb4f29...`) and `verified.json` (`2024a2...`) with fresh
outputs; they are identical in Nushell and Bash. Omit `--stores` to use the `--work` root, or pass the common store root when traces and
stores were copied separately.

```nu
sha256sum /tmp/opencode/qdb-causal.Nne980Uo/before.json /tmp/opencode/qdb-causal.Nne980Uo/space.json /tmp/opencode/qdb-causal.Nne980Uo/live/report.json /tmp/opencode/qdb-causal.Nne980Uo/verified.json /tmp/opencode/qdb-causal.Nne980Uo/qoredb-goals /tmp/opencode/qdb-causal.Nne980Uo/qoredb-reference
/tmp/opencode/qdb-causal.Nne980Uo/qoredb-goals causal-space --plan docs/research/causal-plan.json --prices /tmp/opencode/qdb-prices.J8QqMZ9X/priced.json --upstream /tmp/opencode/qdb-upstream.cMti9WdD/routing.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --out FRESH_SPACE.json --json
/tmp/opencode/qdb-causal.Nne980Uo/qoredb-goals verify-causal --plan docs/research/causal-plan.json --prices /tmp/opencode/qdb-prices.J8QqMZ9X/priced.json --upstream /tmp/opencode/qdb-upstream.cMti9WdD/routing.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --bin /tmp/opencode/qdb-causal.Nne980Uo/qoredb-reference --work /tmp/opencode/qdb-causal.Nne980Uo/live --sha256 a2be60f3e80249f9a09f159ac6c26a4b149a26e09fc09c3c76a8962073d1c714 --out FRESH_VERIFY.json --json
sha256sum FRESH_VERIFY.json
```

The work tree contains `genesis/`, `seed/members`, `history-000..191`, `wave-000..191.json`, `sample-000..191.json`, 288 selected `.q71`
exports and `report.json`; `genesis/` is not read as a second independent copy. Physical replay opens `seed/members` and every history store
read-only through pinned descriptors and read-only redb, checking the seed seal, extension, frame encodings, votes, proofs and catalog/owner frames.

For XFS reflink replay, copy the complete retained `live` tree to a new destination on reflink-capable XFS (`/dev/mapper/crypted` here; destination must not exist;
`--reflink=always` fails rather than falling back), recheck pins, then run `verify-causal` with `--work COPY_DIR` (and `--stores COPY_DIR` if explicit) and a fresh `--out`;
it reproduces `2024a2...`. Files stay regular, single-link and distinct inodes. Reflink shares extents and is not an independent copy, medium, backup or proof of provenance.

```nu
^cp --reflink=always -a /tmp/opencode/qdb-causal.Nne980Uo/live COPY_DIR
```
```sh
cp --reflink=always -a /tmp/opencode/qdb-causal.Nne980Uo/live COPY_DIR
```

## Flags, caps and boundaries

* Flags ([usage](../../crates/goals/src/usage.rs), [checker](../../crates/goals/src/order_check/causal.rs)): `causal-space --plan --prices --upstream --owner --layout --lifecycle --native [--out] [--json]`;
  `verify-causal` adds `--bin --work --sha256 [--stores]`; `--json` is global and unknown flags fail `unexpected flag --...`. Producer syntax is positional: `causal-order --generated FRESH_DIR`.
* Caps: `--plan` hashes `1560...` (≤64 KiB); prior inputs match plan pins (≤4 MiB each); `--bin` is regular ≤256 MiB matching
  `report.binary_sha256`; `--work` is a real directory whose canonical `report.json` is ≤4 MiB and hashes `--sha256`; outputs are ≤4 MiB, written with `create_new` + `sync_all`.
  Each `sample-NNN.json` is canonical, ≤256 KiB, pinned by `report.samples`, single-link and unique inode; each `wave-NNN.json` is ≤2 MiB pinned by `wire_sha256`;
  each selected `.q71` is ≤98,304 B, single-link and unique, regenerated byte-for-byte from scalar history and policy (widths, trailers, seals checked), and absent on
  View/Index controls. Live timings must be in `1..=120,000,000,000` ns.
* `causal-space` deterministically reports the 96-case, 9-cut, 3-survivor-pair model: 1,440 forced majorities, 4 schedules, 8 field projections.
  `before` is the only safe schedule (2,592 observations; 2,544 recovered, 48 unavailable at entry, post-vote peak 8, 0 post-vote failures); `between` has
  2,280 recovered, 312 unavailable, 216 failures, peak 16; `after` 1,776 / 816 / 720; `omit` 624 / 1,968 / 1,872. Fenced pairs count as unavailable; highest
  visible vote is an adoption obligation, not an ACK. Only mask 7, retaining all three parent/term/value fields, removes ambiguity (0 incompatible; mask 0 leaves 1,080).

## Pricing and trace semantics

* `causal-prices/v1`: four arms (`complete`, `private`, `rebuild`, `stream`) × link 50/100 Gbit/s × pending false/true = 16 groups. Each group has 144 grid points
  (3 check × 3 write × 4 byte rate × 4 flight) paired across early/late loss: 2,304 paired prices, 4,608 priced losses, 13,824 vote thresholds
  (16,000/32,000/646,641 ns), 55,296 local menu checks (1,000/2,000/4,000/16,000 ns) and 13,824 equal/zero checks. Boundaries are exhaustive: all passed,
  12 last-fit and 12 failing-neighbour checks (min 498 ns, max 2,208 ns), substitution and zero implication verified; every binding check is elapsed-bound
  (CPU-bound 0). Only `stream` at 100 Gbit/s fits: `best_local_ns = [1248, null, null]`, `joint[0][0] = 1`, equal-price count 0, cold fit true; both pending
  values match, admission uses pending false. Other groups have no fit.
* Inherited D069 Base/Index rows (112 base rows, 14 per case, 4 contexts, 20% reserve) and D070 Frontier cold are charged in full: projection 81,920, per
  823,328,768, hot 2,469,986,304, stock 213,406,816,665,600, space 533,517,041,664,000, audit 82,332,877, repair 117,618,396, search 835,584,000, order
  690,905,775 → 1,083,273,391 B/s. Of seven calendars, 50 Gbit/s one-cycle fails growth at 300%; 100 Gbit/s two-fixed fits at 297% first / 296% preceding failure.
  No hot retirement is claimed; the no-retirement ratio 20.83× exceeds its 16× limit. Two 30,720 B extents fit the inherited 65,536 B hot cap.
* Warm transfer is 31,232 B (28,672 B warm max = 24,576 B body + 4,096 B trailer, plus 2,048 B receipt and 512 B control). Per decision charge once
  `ceil(225280/rate)` for inherited 163,840 B plus 61,440 B transfer passes, rotation `ceil(31232*8/g)`, two extra flights and one write overhead; 1,500 ns elapsed /
  3,000 ns CPU observation; seals `ceil(count/3)` with D and 2D CPU. `complete` and `private` are optimistic lower bounds: they retain separate ledger payload work
  and pay two install stages per decision. `rebuild` and `stream` remove that separate pass (extra = 0) and pay no install stage; `stream` also assumes one combined
  canonical, entry and padded-body traversal cutting 6H to 2H **across the two voters** while retaining all hashes and exact input checks. These are application-phase prices only,
  not a measured closed conversion, live Complete close path or shared output change.

## Live replay, metrics and what it does not establish

* `causal-order` runs 8 repeats × 3 workloads (Guarded, sequential Reply, pending Reply) × 8 arms (View, Index, late/early Scan, Fixed-16,
  Adaptive) = 192 histories, 576 windows, 12,096 jobs, 4,416 rounds, 4,800 prefixes, 9,216 reopened values, 1,152 voter marks, 384 current
  probes, 1,152 reopened probes and 288 native query counts. Observed `live_fits` is 0/576 and `best_later_fits` is 0 in every mode.
  `verify-causal` replays 16 genesis stores, 3,072 history stores, 19,392 frames and 116,430,976 stored frame bytes with 1,152 votes/seals/projections and inventory `5ffca6...`.
* Phase definitions ([metrics](../../crates/goals/src/order_check/causal/metrics.rs)): per-voter stamps carry `stage_ns`, `bind_ns`,
  `activate_ns`; window `stage`/`bind`/`activate` are maxima over the two voters, but `construct_ns` is the **maximum of per-voter sums**
  `stage + bind + activate`, not the sum of separate maxima. `feature_ns`/`encode_ns` are max over the two voters (0 on View/Index). `first`
  is window 0 medians (n=8 per arm/mode); `later` is windows 1–2 medians (n=16). `wins` counts later comparisons out of 16 in order `stage,
  bind, construct, through_read, complete`, against matched late for early arms and View otherwise. `through_read_ns`/`complete_ns` run from
  each window's start; `current_ns` is the median of 16 current rank probes (hit plus `absent-d070`) taken after timed windows.
* Build bounds and charges ([evidence](../../crates/goals/src/order_check/causal/evidence.rs)): early feature time must fit `stage_ns`,
  encode must fit `bind_ns`, and late `feature_ns + encode_ns` must fit `bind_ns`. Late feature time includes decoding and allocation;
  early feature time covers per-input preparation, not the deferred selection and allocation in bind. Stamps must match member, offered cut, accepted/applied
  cut `(g+1)*8` and record digest. Each native arm has 144 build records: early arms feature all inputs and discard the noncommitting part
  (75,520 B / 4,800 tokens per width), with `feature_bytes` 2,069,248 vs late 1,993,728 and `reparsed_bytes` 0 vs 2,598,336; frame bytes
  are 3,444,016 scan, 3,696,912 fixed and 3,652,320 adaptive, packed bytes 0 / 252,896 / 208,304. Early wins bind 16/16 and construct
  14–16/16 later windows, but no arm reaches a complete-window fit.
* Distinctions: real Complete durable ledger, proof drain and materialized view stay mandatory and authoritative in every history;
  native/early arms change serving construction and add diagnostic envelopes, which are not votes. The handoff safety and price results
  are bounded models, not live pair rotation. Prior D070 v2 receipt and D071 receipt are pins, not D072 live evidence; neither
  prior D070 stores nor its raw timed report is read here. Raw `live/report.json` is the producer manifest, not verification;
  `sample-*.json` and `wave-*.json` are retained evidence, and `selected-*.q71` are exported frame trees, not additional quorum votes.
* Limits: one fixed responder pair (two-voter InlineSeal, silent third), trusted local clocks and generated histories; no authenticated
  transport, independent storage, media/power-loss guarantee, hardware timing inference, representative workload, deployment authority or
  qualification. Rank probes follow timed windows; current anomalies are not a frequency or availability target. `verified: true` is finite local replay only.
