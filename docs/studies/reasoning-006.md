# R06 — fresh sealed typed comparison after the R05 review refusal

**Status:** separately predeclared before any F4 case is shown to a responder.
R05 (`reasoning-005.md`), its refusal, fixtures, proofs and hashes are
preserved unchanged. No F1/F2 or already exposed F3 holdout is re-exposed.

This is a distinct follow-on experiment, not a retry of R05's holdout.

## Question

Under one pinned provider/model/variant and one **enforced** generation cap
sum, does draft+review beat a single pass on independently verified semantic
answers, with prompt input recorded separately and a genuine tool-free
responder?

## Fresh material

| Item | Value |
|---|---|
| Cases | `crates/goals/tests/fixtures/reasoning/f4/cases.json` |
| Typed answers | `crates/goals/tests/fixtures/reasoning/f4/typed-answers.json` |
| Oracle | same `qoredb-retrieval-oracle`, `--reasoning-out`, executed engine/scheduling behavior |
| Directory | `/tmp/opencode/reasoning-f4/` |
| Task | `research.reasoning-structured-f4` |

- **12 fresh training cases** (6 QoreDB + 6 scheduling) and **12 sealed fresh
  holdout cases** (6 + 6), all with new case cores and new entity/resource
  namespaces (`acl/*`, `K1..K4`).
- Materially harder compositions: 8–11 interleaved requests across multiple
  entities with deletes/restores/delete-after-restore; composite range,
  event-time boundary, long history, oldest/restore, feed transaction and
  retry/reopen state; scheduling active/conflict/first-fit/concurrency/merge
  over multiple resources with nested, adjacent and separate windows.
- Expected typed answers are produced by the current executable oracle. No
  model labels, no R04 relabeling, no fabricated misses.

## Tool-free and corrected review wrapper

The responder is the configured OpenCode provider pinned to
`openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017#low` in every arm.
The agent config uses all available locks:

- `permissions: [{"action":"*","resource":"*","effect":"deny"}]`;
- `tools: false`;
- an explicit system instruction that tools, skills, files, the internet and
  the shell are disabled and must not be called;
- the frozen tasksheet rule “do not use tools, files or the internet”.

The review phase is built by the **corrected frozen**
`review_tasksheet` wrapper, which appends the no-tools rule and embeds the
draft answer set. No ad-hoc review prompt is used.

Benign **training-only canaries** run single, draft and review before any
holdout exposure. They prove the config loads, the cap is declared and
observed, no tool step occurs and the review wrapper is accepted.

## Enforced budget

R05 proved the documented model `limit.output` field is enforced (over-cap
probes truncated generation while prompt input stayed larger). R06 uses the
same mechanism with a larger total:

| Arm | Calls | Cap per call | Hard cap sum |
|---|---:|---:|---:|
| Single | 1 | 16,384 | 16,384 |
| Draft + review | 2 | 8,192 each | 16,384 |

Caps cover generated **reasoning + completion**; prompt input is recorded
separately, including the review prompt’s draft context. Each receipt records
the command config SHA-256 and declared cap. Draft and review use the same
config file and therefore the same config hash; single uses its own file.

## Calibration and holdout

1. Run the single-pass calibration on the 12 training cases. Preserve every
   answer, raw stream, usage and classification. Record actual semantic,
   formatting, refusal and over-cap outcomes; do not retune the holdout.
2. Freeze the holdout tasksheet, typed answers, plan, configs and hashes.
3. Run single (cap 16,384), then draft (cap 8,192), then the corrected review
   (cap 8,192) on the sealed holdout.
4. Score single vs review only if both are admitted: same model/variant, all
   sessions fresh and unique, no tool steps, config hashes present, draft and
   review config hashes equal, cap sums equal, no refusal/over-cap. Otherwise
   report the exact refusal and do not claim a matched verdict.
5. No retry of the same exposed holdout. A new sealed set would be required.

## Classification

The typed verifier reports `accepted`, `semantic`, `invalid`, `missing`,
`duplicate`, `unsupported`. Formatting-only differences (field/JSON order,
id_set/span order) are accepted. Refusals and over-cap outcomes are separate
admission categories and never counted as semantic failures.

## Non-claims

Synthetic small fixtures, one responder, descriptive comparison only; no
significance, product, isolation or billing claim. The cap proof is for the
probed provider/transport, not a universal guarantee.

## Observed results — 2026-12-11

### Canaries (training-only, before holdout)

Single, draft and review canaries on two benign training cases completed with
**0 tool steps, 1 assistant message**, and the corrected review wrapper:

| Canary | Cap | Generation | Input | Cost | Config SHA-256 |
|---|---:|---:|---:|---:|---|
| Single | 16,384 | 82 + 893 = 975 | 81 | $0.000314 | `8dd7045f…` |
| Draft | 8,192 | 82 + 228 = 310 | 81 | $0.000115 | `34fe7eaef…` |
| Review | 8,192 | 82 + 357 = 439 | 37 | $0.000152 | `34fe7eaef…` |

The canaries proved the `tools: false` + deny-all + explicit no-tools
instruction configuration and the declared caps before any holdout exposure.

### Training calibration

The single-pass run on 12 fresh training cases was accepted **12/12**, with
**0 semantic, invalid, missing, duplicate or unsupported** answers. Cost
$0.001296, generation 340 + 3,271 = 3,611, input 3,991, cap 16,384. No genuine
semantic failure was found; no retuning was performed.

### Sealed holdout comparison

| Arm | Accepted | Semantic | Cost | Generation | Input | Calls | Cap sum |
|---|---:|---:|---:|---:|---:|---:|---:|
| Single | 12/12 | 0 | $0.00120184 | 345 + 3,035 = 3,380 | 3,488 | 1 | 16,384 |
| Draft | 12/12 | 0 | $0.001321 | 345 + 3,432 = 3,777 | 3,488 | 1 | 8,192 |
| Review | 12/12 | 0 | $0.000728 | 345 + 1,401 = 1,746 | 3,795 | 1 | 8,192 |
| Draft+review | 12/12 | 0 | $0.002049082 | 690 + 4,833 = 5,523 | 7,283 | 2 | 16,384 |

All 12 paired cases were accepted by both arms: `both = 12`,
`single_only = 0`, `review_only = 0`, `neither = 0`. The matched scorer verified
same model/variant/provider/agent, unique sessions, no refusals, draft and
review config hashes equal, and equal cap sums.

**Result: no semantic gain for draft+review.** The single pass was already at
ceiling on this sealed set; review cost **70.5% more** ($0.002049 vs $0.001202)
and used 2.09× the input tokens (7,283 vs 3,488) for the same 12/12. There were
no formatting-only differences that changed acceptance, and no semantic,
refusal or over-cap outcomes. The hard cap sum was equal (16,384) by
declaration; actual generation was not equalized and is reported separately.
No retry of this holdout was made.

### Artifacts and hashes

Operator-private bundle: `/tmp/opencode/reasoning-f4/`, with `private/` oracle
answers, `config/` single and pair configs, `canary-*`, `train/`,
`single/`, `draft/`, `review/` raw streams/answers/usage/scores, frozen
tasksheets, freeze hashes and `matched.json`. R05 evidence and refusal remain
under `/tmp/opencode/reasoning-f3/` unchanged.

| Artifact | SHA-256 |
|---|---|
| F4 cases | `70e9bc3048d9efe445e2eb9ba9cdad5c0ce4d7797dee5c5c028829fe955c2f92` |
| Holdout tasksheet | `0e4b57130de5150c6eaa118993d22dc9184f669e811fcd73ef5504824f182ed6` |
| Single config | `8dd7045f6c9e32d4c7acf79ec93368fec7c614e5e8977287f304ad32a39b422a` |
| Draft/review config | `34fe7eaef1eb9f47013c05ae031063596ca7f7dc59c4010e2564795069c71312` |
| Single usage | `e9e868dd4ba5d0c2c9a08038428265f7765fe57fea9bc7b02b6ef5be6f3d5b81` |
| Draft usage | `e1339087006ccdae4d413854de665bfa37a88ee384d7b8983c5405c6036a9087` |
| Review usage | `cb63b6679e41184c1264487c4ae6e5e15bbbd23f46df2a668a1a774958766e3f` |
| Matched score | `9739c8298e5f09d4796566e6a9e6be3804ab6ab196c735657e8614b51f0d8b16` |

Re-run checks:

```sh
direnv exec . cargo test -p qoredb-goals --lib reasoning --locked --offline
direnv exec . cargo test -p qoredb-goals --test reasoning_study --locked --offline
direnv exec . cargo test -p qoredb-cli --bin qoredb-retrieval-oracle --locked --offline -- --test-threads=1
direnv exec . cargo clippy -p qoredb-goals --all-targets --locked --offline -- -D warnings
```

### Verdict

Under an admitted, enforceably capped, tool-free comparison, draft+review did
not improve on a single pass: both answered 12/12, and draft+review cost more.
A fresh single-pass responder was at ceiling. This is a null result for the
review strategy, not a claim that review never helps. No owner data, no
publication, no F1/F2 or exposed-F3 re-use.
