# R05 — typed answers, calibration failures, and matched single vs draft/review

**Status:** predeclared before any F3 holdout packet exists or is shown to a
responder. Frozen on 2026-12-11. Results are appended only after the declared
runs finish. F1/F2 case material, scores and contracts are untouched.

This study follows R04. R04's exact-string verifier could not tell a format
slip from a wrong rule, and its training set was at ceiling, so the selector
had no negative evidence. R05 first separates representation from semantics
with a typed answer contract, collects real checked calibration failures, and
then only tests single-pass vs draft/review if an **enforceable** equal
generation budget is proved.

## Question

1. With a typed answer schema, which failures are genuine semantic mistakes
   rather than JSON formatting?
2. Under an equal, enforceably capped generation budget, does draft+review
   beat a single pass on independently verified semantic answers?

## Frozen material

| Item | Value |
|---|---|
| Cases | `crates/goals/tests/fixtures/reasoning/f3/cases.json` |
| Typed oracle answers | `crates/goals/tests/fixtures/reasoning/f3/typed-answers.json` (operator-private; produced by the retrieval oracle from executed behavior) |
| Oracle | `qoredb-retrieval-oracle` version `1`, narrow `--reasoning-out` extension |
| Task | `research.reasoning-structured` |
| Failure family | `format-vs-semantics` |
| Typed verifier | `qoredb-goals` `reasoning` module |

### Cases

- **12 fresh training cases**: 6 QoreDB + 6 scheduling.
- **12 sealed fresh holdout cases**: 6 QoreDB + 6 scheduling, created but not
  shown until the calibration, typing, budget and scoring contract are frozen.
- New entities, payloads, resources, minutes and interleaved requests. No F1/F2
  core is reused. Cases are compositional: scope-bearing sequences, event-time
  with deletes/restores, ranges with mixed live/deleted/restored entities,
  scheduling concurrency over the same resource, and first-fit around small
  and large gaps.
- Gold phrases stay operator-side and are substring-checked against the public
  tasksheet. They are never shown to a responder.

### Typed contract

The responder returns one JSON object per run:

```json
{"schema":"qoredb-reasoning/answers/v1","run_id":"<frozen>","answers":[
  {"case_id":"...", "answer": { ...typed... }}
]}
```

Typed answer variants (strict, `deny_unknown_fields`):

| Kind | Shape | Used for |
|---|---|---|
| `scalar` | `{"kind":"scalar","value":"deleted"}` | latest/event/oldest/reopen/deleted-content/retry |
| `integer` | `{"kind":"integer","value":4}` | counts, first fit, concurrency |
| `sequence` | `{"kind":"sequence","entity":"art/x","ops":["put","delete","restore"]}` | ordered mutation history |
| `id_set` | `{"kind":"id_set","namespace":"entity","ids":["art/a","art/b"]}` | ranges, active resources, conflicts |
| `status` | `{"kind":"status","value":"booked"}` | boundary status |
| `spans` | `{"kind":"spans","resource":"H1","spans":[{"start":0,"end":10}]}` | merged half-open spans |

**Representation is not semantics.** Field order, JSON whitespace, object key
order, and the order of an `id_set` or `spans` list are normalized before
comparison and never count as a miss. A typed parser rejects unknown fields,
missing fields, wrong JSON types, malformed enums and non-integer integers as
`invalid`. A valid typed answer with a wrong value is `semantic`.

**Explicit classification.** The verifier reports one of:

- `accepted` — typed value equals the executed oracle value.
- `semantic` — valid typed answer with a wrong value, wrong ordered operation
  sequence, wrong scope, wrong span set, or duplicate IDs.
- `invalid` — schema/type/field/enum violation, unknown extra field, or an
  unparsable answer object.
- `missing` / `duplicate` — answer coverage violation.
- `unsupported` — a case ID or family outside the frozen fixture.

Changed ID namespaces are rejected: an `id_set` namespace must match the case
domain, and sequence/spans scope must equal the scenario's probe entity or
resource. IDs not present in the scenario are semantic misses.

### Oracle

Expected typed answers are produced by the **current** engine and scheduling
executable behavior. The same `qoredb-retrieval-oracle` executes each scenario;
a narrow `--reasoning-out` projection serializes the executed result into the
typed shape above. It never reads a model answer, never relabels R04, and never
uses a model to decide correctness. The string-oracle output remains unchanged.

## Calibration

One tool-free single-pass responder over the 12 training cases identifies
genuine semantic failures under the typed verifier. The responder is the
configured OpenCode provider, pinned to
`openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017#low`, with a
deny-all tool agent and a fresh session. Transcript, raw JSONL, answers,
tokens, cost, session and hashes are retained. No failure is fabricated; if
the model makes none, the result is zero semantic failures.

## Enforceable budget

R04's `$0.05`/`240 s` per-call limits were observed post hoc, not enforced
generation caps. R05 investigates a native per-model output cap:
OpenCode's documented `limit.output` on a project model override. A harmless
synthetic over-cap probe must show that a prompt needing more generation than
the cap is truncated at the cap, while prompt input tokens remain separate.
The probe is recorded with its config, raw stream, tokens and cost.

If enforcement is proved, the matched holdout comparison uses:

- same pinned model and `low` variant, tool-free agent, fresh sessions;
- **single pass:** one call, `limit.output = 8192`;
- **draft+review:** two calls, draft `limit.output = 4096` and review
  `limit.output = 4096`, so the declared cap sum is 8192 in both arms;
- review prompt includes the draft; its input tokens and cost are recorded
  separately but do not count against the output cap;
- holdout expected answers frozen before either arm runs; no tuning, no
  learning weights, no success-based selection, no retries after exposure.

If enforcement is not proved, no live holdout is run. The study then reports
the exact blocker and still delivers the checked calibration plus locally
executable fail-closed plan/score mechanics.

## Gate and reporting

For calibration: report accepted/semantic/invalid/missing/duplicate counts by
domain, and the semantic failure IDs. For the matched comparison: report
paired per-case `accepted`, `semantic`, `invalid` and coverage; generation
tokens, reasoning tokens, input tokens, cost and wall time per arm; and the
declared cap sums. A result is descriptive, not a significance claim. The
review arm is credited only on changed semantic outcomes, never on format-only
changes.

## Controls

- Strict typed parser and canonical comparison; formatting-only differences
  accepted.
- Coverage: exactly one answer per case; missing, duplicate and unsupported
  cases rejected.
- Atomic output reservation; existing output refused.
- Provider/model/variant/tool-free receipt; per-call output cap, wall and cost
  recorded.
- No raw HTTP, no secret discovery, no arbitrary installs, no global config,
  no model tool override.
- Files ≤500 lines; no VCS writes; no owner data.

## Non-claims

Synthetic small fixtures, one responder, no significance claim, no product
qualification, no isolation claim, no bill reconciliation. The cap probe proves
the configured output-token field is enforced for the probed calls; it is not a
universal provider guarantee. Typed JSON removes representation noise but not
task ambiguity.

## Observed results — 2026-12-11

### Typed contract

The oracle executed all 24 frozen cases and produced typed answers from the
current engine/scheduling behavior. The primary calibration answered 12/12
training cases and the additional 8-case stress calibration answered 8/8.
There were **zero semantic, invalid, missing, duplicate or unsupported**
answers. The only observable difference was representation-only: in `r3q05`
the model returned `["art/six","art/eight"]` while the oracle returned
`["art/eight","art/six"]`; the typed verifier normalized the set and accepted
it. Under R04's exact-string verifier this would have been a false miss. That
is the format-vs-semantics separation working.

| Calibration | Accepted | Semantic | Invalid | Cost | Generation | Input | Cap |
|---|---:|---:|---:|---:|---:|---:|---:|
| Primary 12 | 12/12 | 0 | 0 | $0.000586 | 338 + 1,001 = 1,339 | 3,425 | 4,096 |
| Stress 8 | 8/8 | 0 | 0 | $0.001075 | 238 + 2,877 = 3,115 | 2,529 | 4,096 |

The stress set was created and run after the primary calibration returned
12/12, as calibration-only evidence; it was not used for the holdout or for
tuning. A supplementary run with the cheaper configured
`deepseek/deepseek-v4-flash-0731` was refused: it attempted tools and returned
no valid typed answer. It is retained, not used as a trial arm.

### Enforceable generation cap

The documented OpenCode model `limit.output` is enforced. Harmless synthetic
probes with the same pinned model/variant:

| Cap | Prompt input tokens | Output + reasoning | Finish | Refused |
|---:|---:|---:|---|---|
| 8 | 144 | 0 + 8 = 8 | length | yes |
| 64 | 126 | 0 + 64 = 64 | length | yes |
| 1,024 | 440 | 90 + 21 = 111 | stop | no |

The cap bounds generated reasoning+completion, not prompt input: at cap 8 the
prompt had 144 input tokens but only 8 generation tokens. The cap is therefore
a real per-request generation allowance, not R04's post-hoc dollar/wall
observation. `retrieval-repeat`'s `limit.output` model override, full-model
copy, and probe configs/raw streams are retained with hashes.

### Matched single vs draft/review

The predeclared cap sum was 8,192: single 8,192; draft 4,096 + review 4,096.

| Arm | Semantic result | Cost | Generation | Input | Declared cap |
|---|---:|---:|---:|---:|---:|
| Single | 12/12 accepted | $0.001843 | 340 + 5,153 = 5,493 | 3,649 | 8,192 |
| Draft (first phase) | 12/12 accepted | $0.000725 | 340 + 1,426 = 1,766 | 3,649 | 4,096 |
| Review (second phase) | **refused** | $0.000525 | 601 + 357 = 958 | 4,137 | 4,096 |

The review arm was **not admissible**. Its stream contained one tool event:
the model attempted `skill:agent-browser`, which the deny-all permission
rejected, producing three assistant messages and three completions. The
receipt retains the refusal and the exact telemetry. The ad-hoc review
tasksheet used for this run did not retain the frozen “do not use tools” rule;
the corrected `review_tasksheet` builder now appends that rule and is covered
by a regression test. Per the predeclaration, no retry was made on the
exposed holdout, so there is **no single-vs-draft/review verdict**. The
matched scorer refuses the refused receipt; the plan refuses unequal cap sums
or invalid budget evidence.

Single and draft both answered the sealed holdout 12/12, so even a successful
review could not have improved a ceiling result. The single-vs-review question
remains **unanswered** for this holdout; the blocker is the review arm's
tool-use admission failure, not the cap. A future authorized sealed holdout can
use the corrected review tasksheet.

### Artifacts and hashes

Operator-private bundle: `/tmp/opencode/reasoning-f3/`, with:
`private/` oracle string and typed answers; `budget/` evidence, plan and raw
probe streams; `cal/`, `stress/`, `calf/`, `single/`, `draft/` and `review/`
raw JSONL, answers, usage and scores; frozen holdout tasksheet and freeze
hash. No F1/F2 case, score or contract changed.

| Artifact | SHA-256 |
|---|---|
| `cases.json` | `9bf3d5bf37d100e325109d4a61eda60e8e9c5bdbdb4149d4dbcdb104787a346a` |
| `typed-answers.json` | `7e78e1c69c849584f876626f5146433deefad626d1dcd7fa36ceceb1f7e41ef2` |
| `stress-cases.json` | `65719c6dbdf9b753b50b1a91b4b9759d2bac464d552dd3c52e9853e43d752fcc` |
| `stress-typed-answers.json` | `fa2a7e014b06fca27e774d06e127028f6c3d15988fb81e91d311b3fdfcf2494a` |
| Budget evidence | `6ece81b4ebe8f14c17c4062e3f461a8dc918cf8473bfebc3a754c586bd9929c0` |
| Matched plan | `9a1ca43631b533683cfe84fd29902624b32b715075e737bd66f97168836a2dd4` |
| Holdout tasksheet | `d7e3e2b234373bd607797afb6a50dd93780c7112729f3c5d60cf8a79cf83ccd5` |
| Single usage | `ed21a9710eebb0bb8733beb9771a52f566e77ed511d9d2a896ff12c1b0eafb14` |
| Draft usage | `850dcf7e167815da4312ff6b633d2dd7130fb96dc745acfb9f1eaadcac284deb` |
| Review refusal | `308ae410875c2c8a73c5aff1657e97d14b5144ffd96f30933deb8fe33a7646db` |

Re-run checks:

```sh
direnv exec . cargo test -p qoredb-goals --lib reasoning --locked --offline
direnv exec . cargo test -p qoredb-goals --test reasoning_study --locked --offline
direnv exec . cargo test -p qoredb-cli --bin qoredb-retrieval-oracle --locked --offline -- --test-threads=1
direnv exec . cargo clippy -p qoredb-goals --all-targets --locked --offline -- -D warnings
```

### Verdict

- The typed contract separates representation from semantics: field order,
  JSON whitespace, and ID/span order are accepted; wrong values, wrong ordered
  operation sequences, wrong scopes/namespaces, wrong types, extra fields,
  duplicate IDs and coverage violations are classified/rejected.
- The calibration found **no genuine semantic failures** on 20 training/stress
  cases; the model is at ceiling on these fixtures. This is a real null result,
  not a fabricated failure set.
- The enforceable equal-cap test was **not completed**: the review arm was
  refused for tool use. No matched verdict is claimed.
