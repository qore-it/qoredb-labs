# R07 — executable operational failures and conditional sealed comparison

**Status:** predeclared before any R07 case is shown to a responder. R05/R06
fixtures, refusals, scores and no-retry policies are preserved separately. No
F1/F2/R05/R06 exposed holdout is reused.

This is an independent operational calibration around real QoreDB workflow
decisions, not a retrieval or style study.

## Question

Do genuine bounded workflow mistakes appear in import/cursor identity and
constrained scheduling decisions, and if they do, does a fixed
failure-derived advisory checklist beat an unchanged baseline on distinct
sealed cases under one enforceable generation cap?

## Frozen material

| Item | Value |
|---|---|
| Cases | `crates/goals/tests/fixtures/operational/f1/cases.json` |
| Expected import decisions | `crates/goals/tests/fixtures/operational/f1/expected.json` |
| Import data source | actual `qoredb init/import/ingest/status` on bounded fresh synthetic stores |
| Scheduling verifier | independent finite max-weight conflict-free subset solver |
| Task | `research.operational-failures` |
| Directory | `/tmp/opencode/r07/` |

- **4 training cases** (2 import, 2 scheduling) and **4 sealed holdout cases**
  (2 import, 2 scheduling), new case cores and new namespaces.
- Import cases are decision matrices over concrete cursor/manifest/store
  observations. Expected outcomes are the actual CLI refusal/acceptance classes
  from generated states: matching resume, manifest change, same-store/same-head
  divergent receipt with the same request ID, different store, cursor ahead,
  missing cursor, existing cursor under `--start`, corrupt cursor, and
  lost-ACK match/mismatch.
- Scheduling cases ask for a subset of candidate jobs. The independent finite
  solver computes the maximum total weight over conflict-free, required-resource
  covering subsets. Any subset with that optimum is accepted; ties are
  semantically equivalent.

## Typed answers

```json
{"schema":"qoredb-operational/answers/v1","run_id":"<frozen>","answers":[
  {"case_id":"...","answer":{"kind":"decision_matrix","decisions":[
    {"candidate_id":"A","outcome":"resume_ok"}]}},
  {"case_id":"...","answer":{"kind":"subset","ids":["J2","J4"]}}
]}
```

Import outcomes: `resume_ok`, `missing_cursor`, `cursor_present`,
`manifest_changed`, `cursor_store_mismatch`, `cursor_ahead_of_store`,
`cursor_last_receipt_mismatch`, `cursor_invalid`, `lost_ack_conflict`.

Formatting (JSON whitespace, key order, decision/subset order) is ignored.
Wrong outcomes, suboptimal/conflicting subsets and wrong coverage are semantic.
Malformed typed answers are invalid; unknown cases/candidates are unsupported;
duplicates/missing are counted separately. Tool refusal and over-cap are
admission categories, never semantic misses.

## Model and cap

Configured OpenCode provider, pinned
`openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017#low`, fresh sessions,
the R06 tool-free config (`tools: false`, deny-all permissions, explicit system
instruction), and the proven `limit.output` cap. Single call, cap 16,384. Every
receipt records config SHA-256, prompt/answer/raw digests, tokens, cost and
declared cap. Same model/config for calibration and any comparison; no provider
change.

## Predeclared calibration threshold

Before any response:

- **Cross-domain support:** at least **2 genuine semantic misses** in import
  decisions and at least **2** in scheduling decisions, or a total of at least
  2 misses with at least one genuine miss in **both** families/domains.
- **Domain-scoped support:** if only one family/domain produces at least 2
  genuine semantic misses, the follow-on comparison is scoped to that domain
  only; the other domain is not used.
- **Null/blocked:** fewer than 2 genuine semantic misses in every family/domain
  means stop **before** exposing any holdout, report the measured null, and do
  not manufacture an error.

Invalid format, refusal, over-cap and missing coverage are not counted as
genuine semantic misses.

## Conditional rollout

If calibration clears:

1. Freeze a fixed advisory checklist derived only from the observed calibration
   misses (decision rules for the affected family/domain), plus the sealed
   holdout tasksheet, expected outcomes, config hashes and cap before exposure.
2. Run two single-pass arms on the distinct sealed holdout: **baseline** (no
   checklist) and **advisory** (checklist appended to instructions). Same model,
   variant, tool permissions, config except the checklist text, and equal total
   generation cap; one call each. No extra reasoning passes, no weight training,
   no retuning.
3. Score both with the frozen verifier; account for input tokens, cost and
   semantic/format/refusal/cap. Report paired outcomes.
4. Do not reuse or retry the exposed holdout; a fresh sealed set is required for
   any later comparison.

If calibration does not clear, no holdout is exposed.

## Non-claims

Synthetic bounded stores, one responder, descriptive only; not a product,
durability, capacity or significance claim. The import oracle is the actual CLI
behavior on the generated fixtures, not a model label.

## Observed results — 2026-12-11

### Calibration

The tool-free responder answered all **4 training cases** correctly:
**4/4 accepted, 0 semantic, 0 invalid, 0 missing, 0 duplicate, 0 unsupported**.
Cost $0.001796, generation 255 + 4,620 = 4,875, input 6,546, cap 16,384,
wall 25,018 ms. Both import decision matrices and both scheduling subsets were
correct.

The predeclared threshold required at least **2 genuine semantic misses**
covering both families/domains (or at least 2 in one family/domain for a scoped
comparison). The observed count was **0**.

**Decision: stop before exposing the R07 holdout.** No checklist was derived,
no holdout arm was run, and no comparison verdict is claimed. The measured null
is the result; no error was manufactured.

### Executable import evidence

Expected import outcomes were taken from actual bounded
`qoredb init/import/ingest/status` runs on fresh synthetic stores, not from
model labels:

| Actual CLI outcome | Source state |
|---|---|
| `resume_ok` | matching cursor/store and matching lost-ACK replay |
| `cursor_last_receipt_mismatch` | same store ID, head, event count and request ID, divergent transaction content |
| `manifest_changed` | same chunks, changed manifest bytes |
| `cursor_store_mismatch` | same head/events, different store ID |
| `cursor_ahead_of_store` | cursor acknowledges a prefix the store lacks |
| `missing_cursor` | empty cursor directory without `--start` |
| `cursor_present` | existing cursor with `--start` |
| `cursor_invalid` | corrupt cursor checksum |
| `lost_ack_conflict` | store ahead with non-matching next chunk records |

The model also selected optimal subsets for the independent finite
max-weight conflict-free solver, including tied optima. Formatting-only
decision/subset order was normalized and accepted; wrong outcomes and
suboptimal/conflicting subsets are classified as semantic.

### Artifacts and hashes

Evidence archive: `/tmp/opencode/r07/` with actual CLI summaries, cursor JSON,
store statuses, fixture/expected files, calibration raw stream/answers/usage/
score, and the sealed holdout tasksheet (not shown to any responder).
R05/R06 evidence remains under their own directories.

| Artifact | SHA-256 |
|---|---|
| Cases | `40f0d15cce674748d338189fb6179b12274c306a9d79cba5142f16a36eeadedd` |
| Expected import decisions | `c836ba9f4df75a3683d4a76c608c23e6d5a1df96af03aa38b0f05322b362c3c0` |
| Calibration usage | `6758c3251af6135a794c70e1f423d21ad82741fe756b927d1d2572d6b2b8af85` |
| Calibration score | `24de4835c28f1ea31425598557a19365d037d539400d25077269d5f92f4fb57c` |
| Sealed holdout tasksheet | `2ef50032bdcc9d958c92c28dd84098c5772b0773b9fe16f8da788e3859900dfb` |

Re-run checks:

```sh
direnv exec . cargo test -p qoredb-goals --lib operational --locked --offline
direnv exec . cargo test -p qoredb-goals --test operational_study --locked --offline
direnv exec . cargo clippy -p qoredb-goals --all-targets --locked --offline -- -D warnings
```

No owner data, no global/user credential edits, no publication. F1/F2/R05/R06
case material and scores were not modified.
