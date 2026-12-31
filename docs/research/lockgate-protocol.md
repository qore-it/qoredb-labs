# Lockgate: interrupt selection between two complete packages

Labs `098a0757`, small synthetic failure controls only, one trusted
Linux account, one Cargo job, one test thread and at most 256 MiB
of private scratch. Share [Fairway's](fairway-protocol.md) host; do
not run during timing. No service, customer input, deployment or network.

[Quay](quay.md) kept the same base and slots. [Watchpost](watchpost.md)
used controlled stops. Here isolate generation selection from transfer
speed with two **actual verified complete packages** made from the same
generated ordinary store. Fixture preparation may close the store;
it is not a way to make a live backup. Keep identical event history
but change the retry registry and consumer state, including a pending
delivery and a real acknowledgement. At most eight intervening decisions.

* Hold a reader pin on the old immutable package. Interrupt a real
  child changing a local pointer and a separately retained authoritative
  selector before and after the switch, including local-new/retained-old,
  synced selection before reply and after reply. Use explicit phases,
  not sleep timing. Sync file and parent and check bytes before reply.
  Bind identity, generation, package digest and cut. Count all publication
  and verification work. Treat the separately stored latest value as
  trusted for this loss model, not a second device.
* Lose the generated primary and local selection state. Reopen only
  the independently selected generation into a fresh private destination.
  Verify exact decision presence/absence **before** retries, no duplicated
  writes, identical feed and exact consumer status and token behavior.
  Predict equal heads cannot pick correctly and a newer local pointer
  can precede selection. No fallback if selected bytes are lost.
* Refuse mixed, stale-local, damaged or missing required state. Pin
  must block retirement until release, then retire the old package
  only after replacement selection, and check fresh recovery without it.
  Check single-writer exclusion. Stop on exposed unselected replies,
  lost effects, premature retirement or accepted ambiguity. Report
  correlated rollback, power-loss and independent fencing limits.

Emit one identical `QOREDB_LOCKGATE` compact JSON in each profile
with `protocol_sha256`, `synthetic:true` and false `hardware_timing`,
`promotion`, `qualification_evidence`, `deployment_authorized`.
Keep variable digests and costs outside the structural pin.
