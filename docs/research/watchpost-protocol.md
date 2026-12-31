# Watchpost: can an old, internally valid backup impersonate the latest?

Labs `1f406e56`. Small finite correctness study only, not a scale
screen. Share [Mooring's](mooring-protocol.md) budget: one test
thread and one Cargo job for this arm, under 128 MiB disposable
scratch. No private data, operator command or change to production.

## Distinguishing observation

[Lifeline](lifeline.md) cannot detect joint rollback of the local
tip and records. [Publication 002](publication-002.md) shows why
an unreachable publisher is not a source of evidence. The
[fused control](../fused-publication.md) pays for its witnesses.
Test an external latest selection over a verified base and ordered
effects. Include a pair with identical store identity, event head
and feed but a different retry or consumer checkpoint. A second
copy on the same disk does not provide independent custody.

* Compare local validation alone, an external event head alone,
  and an exact external selection binding store, base, generation,
  position and contents. Retain a monotonically advancing high-water
  mark away from the local pair. Reject stale, missing, inconsistent
  or future authority before serving; do not silently fall back.
* Use actual disposable files and syncs, at least three rotations
  and more than eight total outcomes. Keep at most eight decisions
  unresolved. Include conflicts, read-only outcomes, a delivery ACK,
  a changed base or generation, lost reply and retry. Enumerate
  combinations of old and current records, tips and witness states
  and independently check the allowed result. Interrupt publication
  before and after each relevant ordering boundary and reopen.
* Show the control's false success and the exact witness's limits.
  Include a case where every source of freshness rolls back. Stop
  on any silently accepted incomplete result with a trustworthy
  latest witness, fabricated outcome, unbounded selection walk or
  unexplained service dependency. Report refusals, bytes and
  barriers. No device-failure or distributed fencing claim.

Emit one compact `QOREDB_WATCHPOST` report identical across debug
and release with protocol SHA-256 in `protocol_sha256`,
`synthetic:true` and false `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized`. Keep variable
file contents and costs outside the pin.
