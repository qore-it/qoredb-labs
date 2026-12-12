# Retrieval pilot: relevance-only vs outcome-weighted memory

**Status:** one matched model pilot executed on 2026-12-11. See the
[observations](#observed-holdout). Nothing here is a product qualification,
a general model-quality claim, or a capacity claim.
The [R04 replication](studies/retrieval-004.md) uses fresh cases and four
paired repeats with identical-prompt controls.

**Question.** With the same responder class, the same query/scenario text, the
same retrieval count, the same byte budget and the same tool budget, does
selecting memory by audited training outcomes beat selecting memory by plain
relevance on fresh exact-answer cases in two domains?

## Domains and executable labels

Two independent domains, each with a deterministic executable oracle:

| Domain | Oracle | What it executes |
|---|---|---|
| `qoredb` | `qoredb-retrieval-oracle` | The current engine API: `Store::commit`, `point`, `event_time`, `oldest`, `history`, `deleted_content`, `range`, `feed`, and request-id retry |
| `scheduling` | the same binary | Fixed half-open `[start,end)` rules: active-at, boundary status, conflict detection, first fit, maximum concurrency, span merge |

The oracle reads operator-written scenarios and writes exact answers. It does
not run candidate output, a model or a reference. QoreDB cases exercise concrete
current semantics: default latest including delete markers, effective event-time
selection, history including deletes, deleted-content view, restore, default
range omission, oldest-retained, feed transaction grouping, request-id
idempotency, and reopen/recovery of committed state.

The oracle command is:

```sh
target/debug/qoredb-retrieval-oracle \
  --cases crates/goals/tests/fixtures/retrieval/cases.json \
  --out "$LAB/private/oracle-answers.json" \
  --audit "$LAB/private/oracle-audit.json"
```

`$LAB` is private operator storage, for example
`/tmp/opencode/retrieval-pilot`. The answers file contains expected answers and
is operator-private.

## Case material

`crates/goals/tests/fixtures/retrieval/cases.json` has 28 cases: 14 training and
14 holdout, with 8 QoreDB and 6 scheduling cases in each split. Each case has a
query, a scenario, a family and a gold phrase.

- **Families are shared between splits; concrete inputs are new.** The holdout
  changes entities, payloads, timestamps, resources and booking windows. It does
  not repeat a query/scenario byte string. `retrieval-pilot audit` refuses a
  training core digest that reappears in the holdout. The core digest is
  SHA-256 of the exact query plus scenario. This proves byte-level new inputs,
  not semantic novelty, and the shared families are disclosed.
- **No case text contains its gold phrase.** The audit scans every supplied
  corpus note and every public input. This is a substring control, not a full
  leak proof.
- Case IDs are opaque (`q01`, `s07`); the public task sheet carries no family,
  split, expected answer or oracle digest.

`crates/goals/tests/fixtures/retrieval/corpus.json` has 31 memory notes: 19
QoreDB and 12 scheduling notes. Some notes are plausible stale rules. They are
not deliberately ranked down; the baseline is a real BM25 ranker and may retrieve
them. Training outcomes decide whether the utility arm moves them.

`crates/goals/tests/fixtures/retrieval/oracle-answers.json` is the fixture copy
of executable answers used by tests. It is an operator-private file; regenerate
it with the oracle rather than sharing it with a responder.

## Arms and frozen scoring

Both arms use the same query, scenario, instructions, `k=4` notes and
`slot_bytes=1024` per note. Each note slot is padded or truncated to exactly
1024 bytes, so each case has the same packet byte length in both arms. The
prefix and footer are identical. The only difference is which four notes are
selected.

- **Baseline (`baseline`):** BM25 over `title + text` with `k1=1.2`, `b=0.75`,
  standard IDF, deterministic tokenization, a fixed small stopword list for
  instruction words, and `doc_id` tie-break. This is a meaningful relevance
  ranker, not a weakened one.
- **Utility (`utility`):** normalized BM25 plus `0.35 * utility(doc)`, where
  `utility(doc) = (accepted_exposures + 1) / (exposures + 2)` from checked
  **training** outcomes. Unseen docs use the prior `0.5`. The formula is
  Laplace-smoothed acceptance rate. No weights are trained; the 0.35 constant
  and the formula are frozen before any holdout run.

The utility index is produced from an operator-run **training** responder whose
answers are checked by `qoredb-goals verify-replay`. A training outcome row is
audited, not hand-written. The index records the manifest and evidence digests
that produced it.

Co-retrieval is a real limitation: all four notes in a case share that case's
accept/reject outcome. Utility is a retrieval-set signal, not a causal per-note
effect. A null or noisy result is possible and must be reported as such.

## Files

For each `packets` run, the producer writes:

| File | Visibility | Contents |
|---|---|---|
| `public/tasksheet.json` | responder | `schema`, `pilot`, `run_id`, frozen instructions, `[{case_id,input}]` only |
| `private/reference.json` | operator | `qoredb-goals/replay-reference/v2` with exact inputs and expected answers |
| `private/manifest.json` | operator | arm, split, retrieval config, budgets, case inputs, selected notes, scores |
| `private/work_frame.json` | operator | arm identity, budgets and case-core digests, independent of any score |

The private reference is directly eligible for `qoredb-goals verify-replay`:
reference v2, answers v1, context v1. Do not give the reference, manifest, work
frame, context, evidence or report to a responder. Give only the task sheet.

## Parent protocol

Use the same responder class/session default for training and for both fresh
arms. Do not set an explicit model override. Give the responder only the task
sheet and collect the answer from its response; no repository reads, no tools,
no web. The task sheet's instructions are the same text in both arms. Run IDs are
neutral (`retrieval-cal-1`, `retrieval-fresh-1`, `retrieval-fresh-2`) and do not
name an arm; the arm mapping stays in the operator's private directories.

Set once:

```sh
direnv reload
ulimit -c 0
cargo build -p qoredb-cli --bin qoredb-retrieval-oracle --locked --offline
cargo build -p qoredb-goals --bins --locked --offline
LAB=/tmp/opencode/retrieval-pilot
CASES=crates/goals/tests/fixtures/retrieval/cases.json
CORPUS=crates/goals/tests/fixtures/retrieval/corpus.json
GOALS=target/debug/qoredb-goals
PILOT=target/debug/retrieval-pilot
ORACLE=target/debug/qoredb-retrieval-oracle
```

### 1. Oracle answers (operator-private)

```sh
"$ORACLE" --cases "$CASES" \
  --out "$LAB/private/oracle-answers.json" \
  --audit "$LAB/private/oracle-audit.json"
```

### 2. Training packets (baseline relevance only)

This calibration run is required: the utility index must be frozen from checked
training outcomes **before** any holdout packet is generated. It is not one of
the two fresh arms.

```sh
"$PILOT" packets --cases "$CASES" --corpus "$CORPUS" \
  --answers "$LAB/private/oracle-answers.json" \
  --split train --arm baseline --run-id retrieval-cal-1 \
  --public "$LAB/train/public" --private "$LAB/train/private"
```

### 3. Training responder

Run the responder on `$LAB/train/public/tasksheet.json` only. It writes
`$LAB/train/answers.json` with schema `qoredb-goals/replay-answers/v1`, run ID
`retrieval-cal-1`, and one answer per case. Missing or null answers are
rejected by the verifier.

### 4. Training context and evidence

```sh
"$PILOT" context --reference "$LAB/train/private/reference.json" \
  --run-id retrieval-cal-1 \
  --candidate-name relevance-training --candidate-version 1 \
  --out "$LAB/train/context.json"

"$GOALS" verify-replay \
  --reference "$LAB/train/private/reference.json" \
  --answers "$LAB/train/answers.json" \
  --context "$LAB/train/context.json" \
  --out "$LAB/train/evidence.json" --json
```

### 5. Audited outcomes and frozen utility

```sh
"$PILOT" outcomes \
  --manifest "$LAB/train/private/manifest.json" \
  --evidence "$LAB/train/evidence.json" \
  --out "$LAB/train/outcomes.json"

"$PILOT" utility \
  --outcomes "$LAB/train/outcomes.json" \
  --corpus "$CORPUS" \
  --out "$LAB/train/utility.json"
```

`outcomes` maps verifier labels by exact input digest. `utility` is the frozen
index used by the utility arm. Do not refit it after seeing holdouts.

### 6. Fresh packets for both arms

```sh
"$PILOT" packets --cases "$CASES" --corpus "$CORPUS" \
  --answers "$LAB/private/oracle-answers.json" \
  --split holdout --arm baseline --run-id retrieval-fresh-1 \
  --public "$LAB/arm-a/public" --private "$LAB/arm-a/private"

"$PILOT" packets --cases "$CASES" --corpus "$CORPUS" \
  --answers "$LAB/private/oracle-answers.json" \
  --split holdout --arm utility --run-id retrieval-fresh-2 \
  --utility "$LAB/train/utility.json" \
  --public "$LAB/arm-b/public" --private "$LAB/arm-b/private"
```

### 7. Control audits

```sh
"$PILOT" audit --cases "$CASES" --corpus "$CORPUS" \
  --public "$LAB/arm-a/public" --private "$LAB/arm-a/private"
"$PILOT" audit --cases "$CASES" --corpus "$CORPUS" \
  --public "$LAB/arm-b/public" --private "$LAB/arm-b/private"
"$PILOT" pair \
  --baseline-manifest "$LAB/arm-a/private/manifest.json" \
  --utility-manifest "$LAB/arm-b/private/manifest.json"
```

Do not proceed if any audit fails. `pair` checks the same task, holdout split,
case IDs, core digests, `k`, slot bytes, per-case packet bytes, and a utility
source; it reports whether note selection differs. Identical selection is a
valid null manipulation, not an audit error.

### 8. Two fresh responders

Run the responder class once per arm. Each receives only its own task sheet:

- `$LAB/arm-a/public/tasksheet.json` -> `$LAB/arm-a/answers.json`,
  run ID `retrieval-fresh-1`
- `$LAB/arm-b/public/tasksheet.json` -> `$LAB/arm-b/answers.json`,
  run ID `retrieval-fresh-2`

Do not show either arm the other's task sheet, answers, reference or manifest.

### 9. Fresh contexts and evidence

```sh
"$PILOT" context --reference "$LAB/arm-a/private/reference.json" \
  --run-id retrieval-fresh-1 \
  --candidate-name relevance-only --candidate-version 1 \
  --out "$LAB/arm-a/context.json"
"$GOALS" verify-replay \
  --reference "$LAB/arm-a/private/reference.json" \
  --answers "$LAB/arm-a/answers.json" \
  --context "$LAB/arm-a/context.json" \
  --out "$LAB/arm-a/evidence.json" --json

"$PILOT" context --reference "$LAB/arm-b/private/reference.json" \
  --run-id retrieval-fresh-2 \
  --candidate-name outcome-weighted --candidate-version 1 \
  --out "$LAB/arm-b/context.json"
"$GOALS" verify-replay \
  --reference "$LAB/arm-b/private/reference.json" \
  --answers "$LAB/arm-b/answers.json" \
  --context "$LAB/arm-b/context.json" \
  --out "$LAB/arm-b/evidence.json" --json
```

The two arms have different input bytes, so their case digests differ. Keep
separate archives if seeding; do not present the pair as a promotion round and do
not use one archive's freshness check for both arms.

### 10. Score

```sh
"$PILOT" score \
  --baseline-manifest "$LAB/arm-a/private/manifest.json" \
  --baseline-evidence "$LAB/arm-a/evidence.json" \
  --utility-manifest "$LAB/arm-b/private/manifest.json" \
  --utility-evidence "$LAB/arm-b/evidence.json" \
  --out "$LAB/score.json" --json
```

The score reports per-arm accepted counts and rates, per-domain and per-family
breakdowns, and paired both/accepted-only/neither counts. It makes no
significance, seed, token, dollar, isolation or product-capability claim.

## Integration names

| Item | Value |
|---|---|
| Task | `research.retrieval-pilot` |
| Failure family | `relevance-vs-outcome` |
| Oracle | `qoredb-retrieval-oracle`, version `1` |
| Runner | `operator-exact-replay`, version `1`, `audited: true` |
| Environment | `retrieval-pilot-local`, host `operator-host`, `mixed`, `fs_sync: true` |
| Candidate names | `relevance-training`, `relevance-only`, `outcome-weighted` |
| Run IDs | `retrieval-cal-1`, `retrieval-fresh-1`, `retrieval-fresh-2` |

Operator-private mapping: `arm-a` / `retrieval-fresh-1` is baseline;
`arm-b` / `retrieval-fresh-2` is utility; `retrieval-cal-1` is the training
calibration run. These names are not in the responder-visible task sheet beyond
the neutral run ID.

`reviewed: true`, `audited: true`, run IDs and environment values are operator
declarations. They are not proof.

## Controls

| Control | Where |
|---|---|
| Same query, scenario, instructions text | packet builder |
| Same `k=4` and same 1024-byte note slots | packet builder and `audit` |
| Selected notes fit their slots without truncation | `audit` |
| Equal per-case packet bytes across arms | `audit pair` |
| No expected answers, gold phrases, family, split or oracle digest in public task sheet | `audit` |
| Opaque case IDs and no sibling answers | task-sheet schema and separate directories |
| Training and holdout cores disjoint | `audit` |
| Oracle rejects unknown domain or probe | oracle tests |
| Missing oracle answer is refused | producer tests |
| Score refuses swapped arms or mismatched budgets | scorer tests |

## Negative control tests

```sh
direnv exec . cargo test -p qoredb-goals --test retrieval_pilot \
  --locked --offline -- --test-threads=1
direnv exec . cargo test -p qoredb-cli --bin qoredb-retrieval-oracle \
  --locked --offline -- --test-threads=1
```

The tests exercise determinism, exact v2 verifier acceptance, leakage refusal,
duplicate-core refusal, unsupported-case refusal, matched packet bytes, utility
formula, and score pairing. A deterministic fixture utility index is used only
to exercise ranking mechanics; it is not a pilot result.

## Known budgets and non-claims

Recorded by `work_frame.json`:

- `k=4`, `slot_bytes=1024`, packet bytes per case in the manifest; the builder
  currently produces 4443..5278 bytes per case. Both arms must match each case
  byte-for-byte.
- Frozen instruction text and its digest; one answer response; no tools.
- The packet generator does not measure inference or enforce a time limit.
  The trial's operator runner separately recorded actual model identity,
  visible prompt bytes, provider tokens/cost and session time.
  Isolation and the provider's sampling seed are not proved.
- Reference/evidence chronology: declared by the operator, not proved.
- The verifier does not prove the reference predates the answers or that the
  responder saw only the task sheet.
- Case digests are hashes of input bytes, not encryption. Low-entropy inputs can
  be guessed. Treat digest lists as sensitive.
- Gold-phrase scanning is substring-based; it is not a semantic answer-leak
  proof.
- Shared scenario families are disclosed; only concrete inputs are new.

## Current operator artifacts

This session produced, under `/tmp/opencode/retrieval-pilot/`:

- `private/oracle-answers.json` and `private/oracle-audit.json` — executable
  answers for all 28 cases;
- `training/public/tasksheet.json`, `training/private/reference.json`,
  `training/private/manifest.json`, `training/private/work_frame.json` — frozen
  training baseline packets, audited and verifier-eligible;
- `arm-a/public/tasksheet.json` and `arm-a/private/*` — frozen holdout baseline
  packets, audited and verifier-eligible;
- `smoke/` — a deterministic mechanics check with deliberately synthetic
  accepted/rejected answers and a synthetic fixed score. **It is not a pilot
  result and must not be reported as one.** The utility arm is regenerated from
  real training outcomes in step 6.

## Observed holdout

The oracle executed all 28 cases. One real baseline training responder scored
14/14, so the frozen utility index had positive exposures only. The
pre-exposure pair audit reported four holdout cases with a changed retrieved
set. No holdout answer updated the index.

The two fresh responders were the same `deepseek/deepseek-v4.1-flash-1017`
configuration. Each received **67,155 visible UTF-8 bytes**, one selected
four-note packet per case, and no file attachments. The operator
`tools/model-pilot-receipt.nu` check observed one user message and one assistant
response, with zero tool steps per arm. Both returned complete answer sets.

| Checked result | Relevance only | Outcome-weighted |
|---|---:|---:|
| QoreDB | 6/8 | 8/8 |
| Scheduling | 6/6 | 6/6 |
| All holdout cases | 12/14 | 14/14 |
| Provider-reported cost | $0.0024315 | $0.00385332 |
| Reported cost per correct case | $0.000202625 | $0.000275237 |
| Session elapsed time | 14.17 s | 36.79 s |

Both arms were correct on 12 cases; only the outcome-weighted arm was correct
on two. **One of the two gains (`q11`) had identical case input and retrieved
notes**; only `q09` improved on a changed packet. The outcome-weighted run also
used more reported reasoning tokens (9,770 vs 2,538), and provider cache usage
differed. Equal visible input and tool budgets did not equalize inference work.

**Decision: keep relevance-only as the default.** The single matched pilot
shows how to measure gain, not that the selector generalizes or caused both
improvements. Cost per correct case was about 36% higher. Use a new holdout,
training with observed failures as well as successes, and repeated or
counterbalanced responders before changing the default.

The scorer initially mixed aggregate buckets from the two arms. A regression
now checks that each arm's domain and family totals reconcile to that arm's
accepted count. The corrected report was generated from the original verified
labels without exposing the holdout again.

Local artifacts: `/tmp/opencode/qoredb-f1.lXNwhv/`. Corrected score SHA-256:
`8a2a19b3b2431d5d5e1d1bd8d1a921c36495ae6baa23f9fe9e75780aea746b67`.
Paired-case projection SHA-256:
`cee407739416292723c4e51d34b35407cffb89de2a45efaa27608461991e878c`.
