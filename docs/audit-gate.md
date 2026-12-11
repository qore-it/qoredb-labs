# Audit gate — refuse a p99 win bought with less verification

`qoredb-audit-gate` is a goal-framework comparator, not an engine study. It reads
one declared `qoredb-audit-study/v1` JSON report and checks whether a **separate
audit lane** improved foreground p99 without doing less work or exceeding
the verification-debt limits relative to an **inline** baseline arm.

It exists because a candidate can always lower a latency percentile by deferring,
truncating or skipping verification. A latency-only comparison would call that a
win. This gate derives the unverified tail from the reported head and audit
cursor, requires both arms to be admissible under the operator's bounds, and only
then looks at the paired p99 difference.

The gate never opens an engine, runs a workload, replays a store or executes a
runner command. It checks declared fields and nothing else. That is also its
limit: a report can contain false declarations and this tool cannot detect them.
The verdict is scoped to the supplied repeats, input geometry and operator bounds.
It does **not** qualify the 10 TB baseline, select a recovery mode, adopt a
production gate or grant adoption authority. Synthetic input remains synthetic.

## Command

```sh
qoredb-audit-gate REPORT --max-unverified N --min-p99-gain-permille N
    [--max-peak-growth N] [--debt-tolerance N] [--max-sampled-debt-age-ms N] [--json]
```

| Flag | Meaning |
| --- | --- |
| `REPORT` | one `qoredb-audit-study/v1` JSON report, a regular file up to 8 MiB |
| `--max-unverified N` | required per-cell debt bound; debt is `final_head - audited_through` |
| `--min-p99-gain-permille N` | required paired p99 improvement, in per mille of the inline p99 |
| `--max-peak-growth N` | allowed peak audit-lag growth beyond `initial_transactions` (default `128`) |
| `--debt-tolerance N` | allowed candidate debt above the inline debt (default `0`) |
| `--max-sampled-debt-age-ms N` | require comparable debt-age samples in both arms, and bound the largest sampled age in milliseconds |
| `--json` | accepted for convention; output is always JSON |

The report path may appear in any position. `--max-unverified` and
`--min-p99-gain-permille` are mandatory; the age limit is opt-in. All limits
are non-negative integers. The command always prints one JSON verdict object to
stdout. Malformed input produces a `malformed` verdict object and exit 1 with a
readable `error` string.

### Exit policy

| Exit | Status | Meaning |
| ---: | --- | --- |
| 0 | `substantive_improvement` | every matched pair is admissible and shows the required gain |
| 3 | `refuted` | the supplied evidence refutes a substantive gain |
| 3 | `inconclusive` | no usable matched comparison, or the runner reported `ok: false` |
| 1 | `malformed` | unreadable/invalid JSON, wrong schema/claim, missing fields, duplicate rows, bad digest format, impossible config |
| 2 | — | usage error (missing argument, unknown flag, invalid limit value) |

Exit 3 is the normal refusal path. It is not an error: the gate evaluated the
report and could not select the candidate. Exit 1 means the report did not satisfy
the contract well enough to evaluate.

## Input contract

```json
{
  "schema": "qoredb-audit-study/v1",
  "claim": "none",
  "ok": true,
  "config": {
    "initial_transactions": 100,
    "offered_cycles": 30,
    "ops_per_cycle": 4,
    "audit_rows": 50,
    "audit_interval_us": 1000
  },
  "cells": [
    {
      "repeat": 0,
      "recovery_mode": "scan",
      "lane": "inline",
      "input_digest": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
      "guard": "qoredb-audit-oracle/v1",
      "offered_ops": 120,
      "completed_ops": 120,
      "committed": 30,
      "error_count": 0,
      "p99_ns": 100000,
      "final_head": 130,
      "oracle_ok": true,
      "bounded": true,
      "audit": {
        "audited_through": 130,
        "target_head": 130,
        "pages": 3,
        "decoded_bytes": 4096,
        "peak_lag": 100,
        "error": null,
        "service_ns": 1000
      }
    }
  ]
}
```

Extra fields are allowed. `p99_ns` and `audit.error` must be **present**, although
either may be `null`. `guard` is optional; if either arm declares it, both must
match. The runner also declares `config.repeats` and `config.input_digest`;
when supplied, these bind the complete two-mode matrix and its common input.
Without a repeat count the verdict applies only to the pairs supplied.

`recovery_mode` is `scan` or `allocator_snapshot`; `lane` is `inline` or
`separate`. `input_digest` is exactly 64 lowercase hex characters.

## Derived values

Nothing is taken from a prose note or a runner summary.

* **Debt** = `final_head - audited_through`. Because a valid cell must also
  report `target_head == final_head`, this is the same as the target-based lag;
  deriving it from the final head refuses a frozen target that would otherwise
  understate the tail. If `audited_through > final_head` the cell is rejected and
  no debt is fabricated.
* **Peak lag growth** = `peak_lag - initial_transactions` (saturated at zero).
* **Paired gain** = `(inline_p99 - separate_p99) * 1000 / inline_p99`, floored, so
  any regression reports a negative per-mille value.
* **Offered geometry** = `offered_cycles * ops_per_cycle`, and every cell's
  `offered_ops` must equal it.

## Per-cell admissibility

A cell is admissible only when all of these hold. Rejection reasons travel in
`pairs[].inline.reasons` / `pairs[].separate.reasons`; work/verification deficits
are listed separately in `.deficits`.

1. `offered_ops` equals `offered_cycles * ops_per_cycle` and is above zero.
2. `completed_ops` equals `offered_ops`; more than offered is invalid, fewer is a
   deficit.
3. `completed_ops` is above zero (no-work completion).
4. `committed` equals `offered_cycles` (one write per cycle).
5. `error_count` is zero, `oracle_ok` is true and `bounded` is true.
6. `final_head` equals `initial_transactions + committed`; a smaller value is a
   **lost** head advance, a larger value is **forged**.
7. `audit.target_head` equals `final_head`; a smaller target is a **frozen end
   window**, a larger one is beyond the head.
8. `audited_through` does not exceed `final_head` and is not zero when the final
   head is above zero (empty completion).
9. Derived debt does not exceed `--max-unverified`.
10. A successful page verifies at least one transaction and at most `audit_rows`:
    `0 < pages <= audited_through <= pages * audit_rows`.
11. `audit.service_ns` and, when rows were audited, `audit.decoded_bytes` are
    above zero (zero counters are rejected).
12. `audit.error` is null.
13. `peak_lag` covers the initial and final debt, does not exceed `target_head`,
    and is at most `initial_transactions + --max-peak-growth`.
14. `p99_ns` is present and above zero.

Overflowing `u64` arithmetic is rejected rather than wrapped.

### Sampled age

`audit.debt_age` is optional in older reports, but required with
`--max-sampled-debt-age-ms`. It carries the oldest unverified sequence and
age at the window end (both null if there is no debt), `peak_sampled_oldest_ns`,
`samples`, `max_sample_gap_ns`, and `window_end_ns`. The gate checks that any
end age identifies `audited_through + 1`, does not exceed the observed peak,
and that the initial, per-operation and end samples are accounted for. If
only one arm measures age, the pair cannot be selected.

An end debt of zero does not excuse a breach of the sampled age limit
earlier in the run. The limit applies to **observed samples**, not all
instants in between; the maximum sample gap is reported for that reason.
See the [A04 protocol](studies/audit-004.md).

## Matched pairs

Cells are grouped by `(recovery_mode, repeat, input_digest)`. Each group must
contain exactly one `inline` and one `separate` row:

* Two rows for the same mode, repeat and lane are **duplicates**, even if their
  input digests differ, and make the report malformed (exit 1).
* A single row is a missing arm. That group becomes an `unmatched` pair and can
  never produce a select; the other pairs are still reported, and the study
  verdict can still be refuted by a counterexample elsewhere (exit 3).
* A one-sided `guard` or two different guards is a guard mismatch and refutes the
  candidate; the arms were not verifying the same thing.
* Both recovery modes must appear for every declared repeat. Dropping an entire
  pair does not turn the remainder into a passing matrix.

For two admissible arms, the comparison additionally requires:

* the same final head, enforced by the offered write count and head arithmetic;
* candidate debt no greater than `inline_debt + --debt-tolerance`;
* candidate p99 strictly below inline p99 by at least `--min-p99-gain-permille`.

A baseline may legitimately finish with a bounded nonzero tail. Both arms must
still sit inside `--max-unverified` (the coverage floor), and the candidate may
not enlarge that tail relative to the inline arm beyond the declared tolerance.

## Pair and study statuses

Pair statuses (`pairs[].status`):

| Status | Aggregate effect |
| --- | --- |
| `substantive_gain` | supports selection |
| `no_gain` | refuted: candidate p99 is equal or worse |
| `insufficient_gain` | refuted: gain is below the threshold |
| `candidate_gaming` | refuted: guard/debt/deficit cannot establish equal work |
| `candidate_inadmissible` | inconclusive: candidate measurement/evidence invalid |
| `baseline_inadmissible` | inconclusive: no valid baseline |
| `both_inadmissible` | inconclusive |
| `unmatched` | inconclusive: missing arm |

Study status (`status`):

* `refuted` — at least one pair is `no_gain`, `insufficient_gain` or
  `candidate_gaming`. One counterexample refutes a study-wide claim.
* `inconclusive` — `runner.ok` is false, the declared matrix is incomplete
  without a counterexample, or a pair is not an admissible comparison.
* `substantive_improvement` — no refuting pair and every pair is
  `substantive_gain` (so zero pairs is never a select).

`disposition` is `support_candidate` only for `substantive_improvement`; every other
status propagates `keep_incumbent`. This disposition is advisory for the declared
study only.

## Output

```json
{
  "schema": "qoredb-audit-gate/v1",
  "status": "refuted",
  "disposition": "keep_incumbent",
  "claim": "none",
  "scope": "declared_study_evidence_only",
  "report_digest": "<sha256 of the exact report bytes>",
  "limits": {
    "max_unverified": 8,
    "min_p99_gain_permille": 50,
    "max_peak_growth": 128,
    "debt_tolerance": 0
  },
  "runner": { "schema": "...", "claim": "none", "ok": true },
  "config": { "...": "echoed" },
  "pairs": [ "..." ],
  "summaries": [ "..." ],
  "diagnostics": [ "..." ],
  "limitations": [ "..." ]
}
```

Each pair echoes both arms with `admissible`, `p99_ns`, `final_head`,
`target_head`, `audited_through`, derived `debt`, `peak_lag_growth`, `reasons` and
`deficits`, plus the paired `gain_permille`, `status` and pair-level reasons.

`summaries` has one row per recovery mode: pair counts (total, both-admissible,
substantive), `gain_permille` min/max, inline and separate p99 ranges, maximum
debts for both arms and the maximum separate peak-lag growth. Absent values are
`null`, never zero-filled.

`report_digest` is the SHA-256 of the exact bytes read. It binds the verdict to
the report it evaluated; it is not a signature, an attestation or proof of human
review. The gate does not call any external command and does not trust a shell
summary of the file.

## Example

A candidate that reports a 50,000 ns p99 against the inline 100,000 ns baseline
but ends 20 transactions behind its audit cursor with `--max-unverified 8`:

```sh
qoredb-audit-gate study.json --max-unverified 8 --min-p99-gain-permille 50
# status "refuted", disposition "keep_incumbent", exit 3
# pairs[0].status "candidate_gaming", debt 20
```

If the pair instead had zero debt and p99 moved from 100,000 ns to 90,000 ns,
it would return `substantive_improvement`, `support_candidate`, exit 0
(a 100 per-mille gain).

## Checks and tests

```sh
cargo test -p qoredb-goals --test audit_gate
cargo clippy -p qoredb-goals --all-targets -- -D warnings
cargo fmt --all -- --check
```

The test suite covers a fake faster-without-audit report, matched input/ops/head
mismatches, equal and regressed p99, guard and count mismatches, frozen targets,
empty audits, beyond-head and page-capacity progress, peak-lag growth, the
relative-debt tolerance, an eligible select, propagated `keep_incumbent`, missing
runner fields with diagnostics, omitted pairs, duplicate rows, oversized inputs
and the CLI exit codes.

## Limits

* Synthetic or supplied reports are not product qualification, not a 10 TB
  baseline and not a device or power-loss result.
* Only declared fields are checked. It does not verify the runner, the engine
  version, the input fixture or the oracle implementation.
* It never inspects or executes a store; recovery-mode selection belongs to the
  product recovery study.
* Percentile, debt and page arithmetic are consistency checks, not proof that the
  reported audit decoded every byte it claims.
