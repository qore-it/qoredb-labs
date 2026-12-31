# Towline: what must survive after a backup cut?

Labs `3e115644`. Use only tiny generated ordinary one-owner stores.
Share [Stillwater's](stillwater-protocol.md) two-worker budget and
scratch ceiling. This experiment starts from the established
**closed** backup, independent of how any live snapshot is produced.
Do not change a service, package, application API or production pin.

## Assumption

An older image with the correct identity and every later business
transaction might appear sufficient to replace the service. But
[guarded decisions](../architecture.md#d013--guarded-transactions-on-the-ordinary-store)
can durably bind a retry without emitting an event. [Delivery](delivery.md)
and [Crossbar](crossbar.md) already distinguish the two frontiers.
Test the consequence on an **ordinary restored store**, not another
placement model. Reuse [P02](../studies/pilot-002.md)'s independently
bound order and store, and [A03](../studies/audit-003.md)'s rule
against counting a partial prefix as complete. Neither an audit
worker nor an import cursor captures non-event decisions.

## Frozen comparison

* Restore a verified base to disposable destinations. Keep original
  base cuts, transaction requests and source outcomes from a serial
  main-only history as an **independent fixture**, not a purported
  production log. Include a multi-event commit, a read-only result,
  a conflict, a subsequent write that changes a retry's answer and
  a lost response. Include a final nonwrite at unchanged head.
* Give event-only recovery even the original successful intents.
  Compare identity, counters, entire feed, and retry registry. Predict
  matching events can still lose a decision and change a retry.
* Compare a complete ordered suffix of guarded requests and
  expected outcomes, bound to the correct base and an independently
  retained terminal count and digest. Check every outcome against
  the original, and restart replay after an interruption without
  duplicating any event. Refuse missing (including final), reordered,
  altered or foreign records and incorrect outcomes. Never activate
  a partially checked destination. Report record count and encoded
  bytes, including the extra nonwrites. No throughput claim.
* Stop if the richer inventory cannot restore exact results or the
  test relies on the restored store to discover omissions. A complete
  external inventory is a **hypothesis**, not evidence it is durably
  captured before ACK. Identify the loss window and untested consumer,
  branch, fencing, retention, independent custody and capacity costs.

Use one compact `QOREDB_TOWLINE` line per profile with protocol SHA-256
in `protocol_sha256`, `synthetic:true` and false `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized`.
Keep domain-dependent bytes and digests out of the structural pin.
