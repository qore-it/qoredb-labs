# Exact holdout replay verifier

**Status:** implemented 2026-12-11 in `crates/goals` (`qoredb-goals verify-replay`).
**Reference schema:** `qoredb-goals/replay-reference/v2`.
**Answers/context/report schemas:** unchanged at v1; the reference identity is the
only schema break.
**Scope:** the domain-neutral research loop. It is not a database qualification,
an audit proof or a model-update mechanism.

## Why this exists

The research profile already derives `verified_case_fraction` from
`Evidence.labels`, not from a supplied score. This path computes labels from an
operator-held exact reference and a candidate answers file:

- the reference owns the case IDs, the exact candidate-visible `input` text, the
  exact expected UTF-8 answers, the task and the oracle identity;
- the answers file supplies only a run ID and per-case answers; it cannot supply
  labels, costs, eligibility or a denominator;
- the context supplies the operator's task, runner, environment, run, candidate,
  independently declared cost and reviewed-oracle declaration, and binds itself
  to the reference bytes.

The candidate may see a task sheet built from `case_id` + `input` only. Do not
give the candidate the reference file itself: it contains expected answers. Do
not give the candidate the context, the report, or the resulting `Evidence`; they
contain the answer-laden oracle digest or operator declarations.

That separation is procedural, not enforced by this binary. The verifier does
not prove process isolation, does not prove the oracle was reviewed, does not
prove the reference predates the answers, and does not execute candidate output
or arbitrary commands.

## Files

All three files are strictly typed JSON with `deny_unknown_fields`, bounded to
4 MiB each. A malformed or unknown field is a hard error.

### Reference (`qoredb-goals/replay-reference/v2`)

```json
{
  "schema": "qoredb-goals/replay-reference/v2",
  "task": { "task": "research.replay-example", "failure_family": "exact-answer" },
  "oracle": { "name": "operator-reviewed-answers", "version": "1" },
  "cases": [
    {
      "case_id": "fresh/translation/check-1",
      "input": "Translate 'hello' into French.",
      "expected_answer": "bonjour"
    },
    {
      "case_id": "fresh/translation/check-2",
      "input": "Translate 'hello' into German.",
      "expected_answer": "hallo"
    }
  ]
}
```

- `input` is the exact candidate-visible task text, non-empty, at most 1 MiB. It
  must not contain a gold label; the expected answer belongs in
  `expected_answer`, which the candidate must not see.
- Case IDs must be non-empty, at most 256 bytes, and unique.
- Expected answers are exact UTF-8 strings; the empty string is allowed, up to
  1 MiB.
- At most 10,000 cases.
- The case count is the only denominator.
- Two cases with the same exact `input` bytes are rejected even when their case
  IDs or expected answers differ. Exact duplicate inputs cannot become fresh
  cases.

### Answers (`qoredb-goals/replay-answers/v1`)

```json
{
  "schema": "qoredb-goals/replay-answers/v1",
  "run_id": "candidate-run-1",
  "answers": [
    { "case_id": "fresh/translation/check-1", "answer": "bonjour" },
    { "case_id": "fresh/translation/check-2", "answer": null }
  ]
}
```

- `run_id` must equal the context `run_id`.
- A missing case entry, `answer: null`, and a wrong string are all **rejected**;
  only an exact byte-for-byte UTF-8 match is **accepted**.
- Unknown case IDs and duplicate case IDs are hard errors.
- A top-level or per-case `label`, `cost_micro_usd`, `eligible` or any other
  unknown field is a parse error. Answers cannot alter the denominator.
- Answers are never executed, interpolated, or treated as instructions.

### Context (`qoredb-goals/replay-context/v1`)

```json
{
  "schema": "qoredb-goals/replay-context/v1",
  "run_id": "candidate-run-1",
  "nomination_id": "n-exact-replay-1",
  "task": { "task": "research.replay-example", "failure_family": "exact-answer" },
  "runner": { "name": "operator-exact-replay", "version": "1", "audited": true },
  "environment": {
    "profile": "research-exact-replay",
    "host": "operator-host",
    "cold_state": "mixed",
    "fs_sync": true
  },
  "candidate": { "name": "candidate-policy", "version": "1" },
  "oracle": { "name": "operator-reviewed-answers", "version": "1" },
  "reviewed": true,
  "reference_digest": "<lowercase sha256 of the exact reference file bytes>",
  "cost_micro_usd": 100,
  "charged": ["verification"]
}
```

- `task`, `oracle`, and `reference_digest` must match the reference. A different
  task/oracle or a stale/forged digest is refused.
- `reviewed: true` and `runner.audited: true` are **declarations**. This tool does
  not prove either. The research gate requires them; the product gate does not
  accept this evidence anyway.
- `cost_micro_usd` and `charged` are operator declarations, not measured costs.
- `nomination_id` is optional; it binds a challenger to a nomination. Omit it for
  a seed or incumbent re-run.
- `reference_digest` is SHA-256 of the **entire reference file bytes**, including
  inputs, expected answers and case order. It is an answer-laden operator
  artifact. Keep it in the operator lane and do not share it with the candidate.

Bind the context with the raw file digest. For example:

```sh
sha256sum crates/goals/tests/fixtures/replay/fresh.reference.json
# copy the lowercase hex into context.reference_digest
```

## Command

```sh
qoredb-goals verify-replay \
  --reference REFERENCE.json \
  --answers ANSWERS.json \
  --context CONTEXT.json \
  --out EVIDENCE.json \
  --json
```

- `--out` writes the `Evidence` JSON that `seed` and `round` consume.
- `--json` prints `{ "report": ..., "evidence": ... }` on stdout.
- Without `--json`, `--out` prints a digests/count summary; without `--out`, the
  Evidence JSON goes to stdout and the summary to stderr.

Then feed the evidence to the existing research loop:

```sh
qoredb-goals assess --profile research --evidence EVIDENCE.json
qoredb-goals seed   --profile research --archive DIR --evidence EVIDENCE.json
qoredb-goals round  --profile research --archive DIR \
  --nomination NOMINATION.json --incumbent INC.json --challenger CHG.json
```

The verifier emits research-only evidence. The default `qoredb.multi-pb.v1` gate
refuses it because the source is `SyntheticScreen` and the logical byte count is
zero. It supplies no product verifier suites or capacity, performance or durability claim.

## What is computed

| Output | Rule |
|---|---|
| Case digest | SHA-256 of the exact `input` UTF-8 bytes only |
| Ordered cases digest | SHA-256 of the ordered list of input-based case digests |
| Oracle digest | SHA-256 of the exact reference file bytes, including expected answers |
| Answers digest | SHA-256 of the exact answers file bytes |
| Context digest | SHA-256 of the exact context file bytes |
| Candidate digest | SHA-256 of canonical candidate identity |
| Label | `accepted` iff the answer equals the expected answer exactly; otherwise `rejected` |
| `outcomes.attempted` | reference case count |
| `outcomes.accepted` / `independently_accepted` | exact-match count |
| `outcomes.refused` | reference case count minus exact-match count |
| `outcomes.cost_micro_usd` | context declaration |

Case identity deliberately does **not** include the case ID or the expected
answer. Renaming a case or correcting its expected answer leaves the input-based
case digest unchanged, so a re-keyed or re-answered version of the same input
cannot pretend to be a fresh holdout. Conversely, changing the input wording
produces a different digest; the verifier makes no semantic-equivalence claim
across rewordings and cannot tell that two wordings mean the same task.

The `Evidence` binds the oracle and results without exporting input or answer
text:

- `dataset.source_kind = SyntheticScreen`, `logical_retained_bytes = 0`,
  `read_only = true`, no representative-data claim;
- `modes = [ControlledReplay]`;
- `dataset.digest` = oracle digest;
- `holdout.snapshot_digest` = ordered cases digest;
- `holdout.case_digests` = ordered input-based case digests;
- `labels` = runner labels bound to run/case/label by the existing label digest;
- `integrity.artifact_digests` includes oracle, answers, context, candidate and
  ordered-cases digests;
- `safety` includes `oracle_integrity` only.

No `input` text, expected answer, candidate answer, case ID or raw input file is
copied into the Evidence or the report. The report contains counts and digests
only.

A replay with zero accepted answers is still a valid observation, but the
research profile's `OutcomeAccountingComplete` rule refutes it
(`independently_accepted == 0`). It cannot seed or promote a champion. This is
intentional: a candidate that answered nothing has no cost-per-outcome support.

## Privacy and freshness limits

- Case digests are hashes of exact input bytes. Hashing is not encryption; a
  low-entropy input can still be guessed, and no practical-privacy claim is made.
- The verifier does not establish semantic equivalence across rewordings. A
  corrected or reworded problem is a new input digest only if the input bytes
  change.
- Renaming a case or changing its expected answer does **not** create a fresh
  case. The archive's `holdout_cases_not_fresh` and `holdout_not_fresh` checks
  still refuse it.
- Exact duplicate inputs are refused at verification time under any case IDs.
- `reviewed`, `runner.audited`, run IDs, and the claim that the reference was
  fixed before the answers are **chronological/audit declarations** recorded in
  the operator artifacts. This verifier does not prove chronology, audit,
  isolation, or that the candidate never saw the reference.
- Do not share the reference file, the context, the report, or the `Evidence`
  with the candidate. The candidate-visible surface is only the task sheet built
  from `case_id` + `input`.

## Use it in another domain

Nothing in the verifier assumes a database or a particular model. Replace the
task, reference cases, inputs and answers. For example, an exact
intent-classification task:

```json
{
  "schema": "qoredb-goals/replay-reference/v2",
  "task": { "task": "research.ticket-intent", "failure_family": "exact-label" },
  "oracle": { "name": "reviewed-ticket-labels", "version": "1" },
  "cases": [
    {
      "case_id": "ticket/1",
      "input": "Customer cannot complete checkout after a card decline.",
      "expected_answer": "billing"
    },
    {
      "case_id": "ticket/2",
      "input": "Application crashes when opening the reports page.",
      "expected_answer": "technical"
    }
  ]
}
```

The candidate sees only the case IDs and inputs, and writes:

```json
{
  "schema": "qoredb-goals/replay-answers/v1",
  "run_id": "intent-run-1",
  "answers": [
    { "case_id": "ticket/1", "answer": "billing" },
    { "case_id": "ticket/2", "answer": "technical" }
  ]
}
```

The operator writes the matching context with `reference_digest` from
`sha256sum`, `task` = `research.ticket-intent`, `oracle` =
`reviewed-ticket-labels`, and the fixed environment/digest declarations. The
same commands then produce research evidence. Keep a distinct archive per
domain; never use a research archive for product qualification.

For attained recovery results, set each case `input` to the exact recovery
scenario text the candidate sees and `expected_answer` to the operator-owned
exact recovery outcome. The verifier compares strings only; it does not run a
recovery workload or certify durability.

## Limits

- 4 MiB per input file (the CLI also refuses larger files).
- 10,000 cases per reference and per answers file.
- 256 bytes per case ID.
- 1 MiB per case `input`.
- 1 MiB per expected or candidate answer.
- 120 bytes per identity/declaration field.
- One verifier process per replay; the operator must keep the reference and
  context private from the candidate and must archive the raw inputs separately.
- Hashes bind bytes. They are not signatures, attestations, proof of human
  review, proof of isolation, chronology, or proof that the candidate did not
  see the reference. Case digests are hashes of input text, not encryption: a
  low-entropy input can still be guessed by a dictionary attack, so treat digest
  lists as sensitive too.
- This verifier performs no model update, no weight update, no automatic
  promotion and no command execution. Promotion remains the existing archive's
  decision on fresh comparable evidence.

## Tests

```sh
direnv exec . cargo test -p qoredb-goals --test replay --test replay_cli \
  --locked --offline -- --test-threads=1
```

`tests/replay.rs` covers exact labels, missing/null answers, unknown/duplicate
case IDs, duplicate input digests, answer-field tampering, forged/stale context,
digest/order stability, input-hash identity across renamed/re-answered cases,
and zero-accepted gate refusal. `tests/replay_cli.rs` runs the CLI end to end:
exact verifier evidence, real archived promotion, a second round that reuses the
same holdout and is refused, and a re-keyed/re-answered holdout that cannot
bypass `holdout_not_fresh` / `holdout_cases_not_fresh`. The fixtures in
`crates/goals/tests/fixtures/replay/` contain references (with inputs) and
answers only; no score or label is hand-set.
