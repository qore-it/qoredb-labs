# R08 — coupled scheduling calibration and conditional sealed comparison

**Status:** predeclared before any R08 case is shown to a responder. R07's
original cases, reports, metrics and sealed holdout remain unchanged. No prior
holdout is reused.

This is a materially different follow-on from R07: the scheduling resources are
now coupled by a shared crew budget and cross-resource jobs, with prerequisites
and mutually exclusive groups. It is not a rerun of R07's independent-resource
solver.

## Frozen model

Each job has:

- `resources`: one or more resources it occupies for its half-open window;
- `start`, `end`, `weight`, `crew`;
- optional `requires` (prerequisite job IDs);
- optional `exclusive_group` (at most one selected per group).

Feasibility for a selected subset:

1. Every selected job's prerequisites are selected.
2. At most one job per exclusive group.
3. Selected jobs sharing a resource must not overlap.
4. At every minute, the sum of crew of active selected jobs must be at most
   `crew_capacity`. A multi-resource job counts its crew once.
5. Every `required_resources` entry is covered by at least one selected job.

The objective is maximum total weight. The exact verifier enumerates all
`2^n` subsets (`n <= 18`) and accepts **any** subset with the optimal weight.
Ties are semantically equivalent. Arithmetic uses checked integer sums; invalid
windows, duplicate resources, unknown/cyclic prerequisites, empty groups and
non-positive crew/capacity are rejected.

## Material

| Item | Value |
|---|---|
| Cases | `crates/goals/tests/fixtures/coupled/f1/cases.json` |
| Domain | scheduling only |
| Split | 4 training + 4 sealed holdout, fresh cores |
| Task | `research.coupled-scheduling` |
| Directory | `/tmp/opencode/r08/` |

The training fixtures include explicit cases where the independent per-resource
selection from R07 is no longer feasible: shared crew is exceeded, a
cross-resource job blocks two resources, or a prerequisite/group invalidates
the independent choice. Tests assert that formerly optimal independent
selection fails under the coupled constraints.

## Typed answer

```json
{"schema":"qoredb-coupled/answers/v1","run_id":"<frozen>","answers":[
  {"case_id":"...","answer":{"kind":"subset","ids":["J1","J4"]}}
]}
```

Subset/ID order and JSON whitespace are ignored. Unknown/duplicate IDs are
invalid/duplicate; a feasible but suboptimal subset is semantic. Tool refusal,
over-cap and malformed output are separate admission categories.

## Model and budget

Same configured model and transport as R07:
`openrouter-white-bullet/deepseek/deepseek-v4.1-flash-1017#low`, `tools: false`,
deny-all permissions, explicit no-tools system instruction, proven
`limit.output` cap 16,384, fresh session, config SHA-256 recorded. Single call
per arm; cumulative reported experimental spend remains under $1.

## Predeclared threshold

Before any R08 holdout exposure:

- Calibration must produce at least **2 genuine semantic errors** on the 4
  training cases.
- Invalid format, refusal, over-cap and missing coverage do not count.
- If fewer than 2, stop; leave all holdouts sealed; report the measured null;
  do not escalate repeats or fabricate errors.

## Conditional rollout

If the threshold clears:

1. Freeze a **guidance checklist derived only from the calibration mistakes**
   (constraint categories and check order), not from holdout answers.
2. Freeze the sealed holdout tasksheet, solver expectations, config hashes and
   cap before exposure.
3. Run exactly once, one pinned tool-free model, equal enforced cap:
   - **baseline:** unchanged tasksheet;
   - **guidance:** same tasksheet plus the frozen calibration-derived checklist.
4. Verify raw stream, answer/receipt digests, config hash, cap and semantic
   outcomes; compare paired results and input/cost. No extra reasoning passes,
   no weight training, no retuning.
5. Do not retry the exposed holdout; a fresh sealed set is required later.

If calibration does not clear, no holdout is run.

## Non-claims

Synthetic bounded scheduling, one responder, descriptive only; not a product or
significance claim. The exact solver is the independent authority for this
model, not a model label.

## Observed results — 2026-12-11

The tool-free responder answered all **4 training cases** correctly:
**4/4 accepted, 0 semantic, 0 invalid, 0 missing, 0 duplicate, 0 unsupported**.
Cost $0.001994, generation 144 + 5,393 = 5,537, input 6,667, cap 16,384,
wall 27,499 ms.

The predeclared threshold required at least **2 genuine semantic errors**. The
observed count was **0**.

**Decision: stop before exposing the R08 holdout.** No guidance checklist was
derived, no holdout arm was run, and no comparison verdict is claimed. The
measured null is preserved; no repeat or manufactured error was added.

The exact solver and its coupling tests passed: the formerly optimal
independent per-resource selection for `cp-t1` (`J1,J2,J3,J4,J6`) is rejected
by the coupled verifier because it exceeds shared crew capacity and violates
the B group, while the coupled optimum (weight 43) is accepted. Prerequisite,
cross-resource, exclusive-group, duplicate-resource and cycle cases are
covered by tests.

### Artifacts and hashes

Evidence archive: `/tmp/opencode/r08/` with the frozen fixtures, config,
calibration raw stream/answers/usage/score, and the sealed holdout tasksheet
(never shown to a responder). R07's original cases, reports, metrics and sealed
holdout remain unchanged; R07 case/expected/score hashes were rechecked.

| Artifact | SHA-256 |
|---|---|
| R08 cases | `22310602c6433fa650177c0e9548ded0d533870ee7975fb7ac1324aec0718c7b` |
| Calibration usage | `2c68c2ad805f28ce54c542008e51a2f1b2a8259c059c44b68857651d1652d5c6` |
| Calibration score | `b619e73b56f48538d0657a86ff9e4851fd4a15598c0c46a35bbb64e3063d8d84` |
| Sealed holdout tasksheet | `aac45cbabdaf11d4ef3e9074af4fffb103c39d01c524b84ad066d336088f543a` |

Re-run checks:

```sh
direnv exec . cargo test -p qoredb-goals --lib coupled --locked --offline
direnv exec . cargo clippy -p qoredb-goals --all-targets --locked --offline -- -D warnings
```

No owner data, no global/user credential edits, no VCS writes, no publication.
