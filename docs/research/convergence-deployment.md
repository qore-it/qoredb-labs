# Convergence deployment and re-verification

Run the [D026 integrated reference](domain-026.md) against the serving
choices in a [convergence review](convergence-062.md). The three
implementations exercise comparable parts of the designs, not the
entire modeled architectures. **Verified** means that the observations
reconcile. Inspect each `mixed_ack_deadline.bill.screen` separately.

## Operator commands

Both commands first reproduce the exact review. Use the same input
files and decision memory that produced it:

* `--bin FILE --bin-sha256 HEX` — external trusted `qoredb-reference` binary and its exact SHA-256 pin. No binary path or bytes are read from evidence.
* `--work DIR` — for `trial-convergence`, a fresh directory created with `create_dir`; for `verify-convergence-trial`, an existing stored deployment/evidence directory.
* `--plan FILE --sources FILE [--archive DIR] --report FILE --sha256 HEX` — input files, optional archive, saved review and externally expected review digest.
* `verify-convergence-trial` additionally requires `--trial-sha256 HEX` (the exact deployment.json SHA-256 pin) and `--scratch DIR` (fresh, external to `--work`, never existing or a symlink).

Examples (identical in Nushell and Bash; replace uppercase placeholders with
real paths/digests):

```sh
cargo build --release --locked -p qoredb-reference -p qoredb-goals --bin qoredb-goals --bin qoredb-reference
target/release/qoredb-goals trial-convergence --bin target/release/qoredb-reference --bin-sha256 BIN_SHA256 --work NEW_DIRECTORY --plan PLAN_FILE --sources SOURCES_INPUT --report REVIEW_REPORT --sha256 REVIEW_SHA256 --json
target/release/qoredb-goals verify-convergence-trial --bin target/release/qoredb-reference --bin-sha256 BIN_SHA256 --work NEW_DIRECTORY --plan PLAN_FILE --sources SOURCES_INPUT --report REVIEW_REPORT --sha256 REVIEW_SHA256 --trial-sha256 DEPLOYMENT_SHA256 --scratch SEPARATE_DIRECTORY --json
```

The deployment runtime itself executes only fixed argv:

1. `qoredb-reference plan` (30 s bound) and checks its profile and exact
   built-in `docs/research/domain-plan.json` and `domain-protocol.md` digests.
2. `qoredb-reference run --generated WORK/domain` (3600 s bound).
3. `qoredb-reference verify WORK/domain EVIDENCE_SHA256 WORK/restore` (3600 s bound).

No shell is used, and the work paths are never overwritten. The verifier never
reruns the producer: it validates the stored domain tree (no symlinks or
traversal), recomputes all evidence/test observations from the stored files,
and performs one fresh `qoredb-reference verify WORK/domain EVIDENCE_SHA256
SCRATCH` into an external fresh directory. It then recomputes the exact
deployment bytes and rejects any byte difference.

## Review shape and mapping

Required review header: `schema: "qoredb-goals/convergence/v1"`,
`qualification_evidence: false`, and exactly ordered experiments
`Native`, `Renewable`, `Learned`, each with `modeled_controls` strings. Any
claim of qualification/acceptance (`qualified: true` or
`qualification_evidence: true`) is rejected. The review selects IDs
from the union of scenario Pareto sets. The adapter looks up the exact
design and records the scenario IDs. It maps `run`/`scan` to the primary
serving control (`Native`), `side`/`twin` to additional derived serving
with deterministic renewal (`Renewable`) and the matched automatic
compression policy (`Learned`). Unknown IDs, incompatible serving paths
or controls that never reached a frontier are refused. An arm with no
mapping still runs as a control. `candidate_implemented` is always false.
These runs do **not** execute modeled voting, coding or placement variants.

## `WORK/deployment.json`

Compact deterministic JSON for a given run (original measurements are
retained; the wrapper's wall-clock meter is excluded), created with `create_new`:

* `schema`, `qualification_evidence: false`
* `linkage` — review report SHA-256/schema/arms, built-in plan/protocol source
  paths and digests, evidence SHA-256, history
* `report` — the deterministic reference run envelope (`sha256`, `history`,
  `arms`, `qualification_evidence`)
* `runner` — binary SHA-256/byte length, trust note, fixed command argv,
  bounds and built-in docs paths
* `workload` — built-in D026 profile, profile/protocol digests, arms, history,
  domain, seed, head, inventory and gate check IDs
* `domain` — stored evidence header fields, recomputed file SHA-256 map,
  recomputed arm summaries, checks and boundaries (`measured: true`,
  `representative: false`, `qualification_evidence: false`)
* `restore` — exact fresh `qoredb-reference verify` result (`ok`, evidence
  digest, history, restored names/positions/exams/retry/seal/screen SHA/index
  repair)
* `experiments` — one per arm: `modeled_controls`, `mapping`, `before`,
  `after`, `against.before`/`against.after` signed metric deltas and equality
  flags versus `Native` and `Renewable`, observations and gaps
* `observations`, `gaps` — labeled local synthetic scope and unestablished
  items (`full_candidate_qualification_not_claimed`, `multi_pb_floor_not_established`,
  `energy_not_measured`, independent site/power loss, production SLOs/fleet
  economics, projection-only mapping, no attestation)

Per-arm `before` holds `history`, `head`, `checks`, `ids` (arm, domain,
placement, generation, seed, seal, head slot/policy/digest), `digests`
(evidence/history/outcomes/results/seal/subscriber/answers/positions/head),
and the observed categories: `mixed_ack_deadline` (D026 mixed ACK/deadline
bill and timings), `recovery`, `refusal`, `branches`, `range`, `search`,
`subscription`, `retry`, `automatic_actions`, `rollback`, `cost` and `energy`
(explicitly `measured: false`, `joules: null`, gap `energy_not_measured`).
`after` is the restored verification row plus `history` and digests. Every
actual stored evidence file is re-hashed and matched against the evidence map;
arm outputs/results, common history equivalence, heads, three exact names,
gate/arm checks and recomputed arm summaries (including the mixed ACK bill)
are checked before use.

## Return envelope

The CLI returns:

```json
{
  "schema": "qoredb-goals/convergence-deployment/v1",
  "qualification_evidence": false,
  "ok": true,
  "verified": true,
  "command": "trial-convergence|verify-convergence-trial",
  "sha256": "<deployment.json sha256>",
  "review_sha256": "<review sha256>",
  "evidence_sha256": "<domain evidence sha256>",
  "history": "...",
  "checks": ["..."],
  "arms": ["<deployment experiments>"],
  "restored": ["<restore.restored rows>"],
  "observations": ["..."],
  "gaps": ["..."],
  "execution": {"commands": 3, "total_ms": 0, "max_ms": 0}
}
```

`sha256` is the exact `WORK/deployment.json` digest; for
`verify-convergence-trial` it equals `--trial-sha256`. `execution` is the only
non-deterministic envelope field (process meter); deployment bytes exclude it.

## Trust and focused tests

Use an operator-controlled directory and trusted binary. The adapter
checks `--bin-sha256` before and after execution; no data input selects
a binary. It rejects `..` in work/scratch, symlinks in the evidence
tree, nonregular deployment files and nested or existing scratch. This
does not defend against concurrent modification by an unmanaged writer.

Focused unit tests in `crates/goals/src/converge_cli/deploy/tests.rs` cover:
pin mismatch/non-executable fake binary; reordered review arms and restores;
false qualification/acceptance claims; fake verify claims; empty modeled
mapping preservation; mutation of exact deployment bytes and create-new
non-overwrite; traversal rejection; scratch external/fresh rules; and symlink
rejection in evidence trees and reads.
