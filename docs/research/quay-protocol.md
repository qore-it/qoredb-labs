# Quay: interrupt the publisher, not the restore

Labs `6af248a6`, a small failure-boundary test, not a scale assay.
Share [Sluice's](sluice-protocol.md) budget: one Cargo job and one
test thread, private disposable files under 256 MiB. No real inputs,
live installation, deployment or new service interface.

[Capstan](capstan.md) paid for a complete body and separate tip, but
the latest external selection was a test assumption. [Watchpost](watchpost.md)
showed what fails if all freshness evidence can roll back together.
[Jetty](jetty.md) interrupted the receiver only. Keep the earlier
protected base. Which replies can be reconstructed when the process
doing publication exits in the middle of a slot reuse?

* After at least two slot wraps, interrupt a real child publisher
  before local commit, after local commit, with only the body or only
  the witness durable, with both checked but the expected selection
  not yet retained, after retaining selection but before reply, and
  after reply. Use actual syncs and process exits, not wall-time
  guesses. Serializing the half-pair cases is a fault injection,
  not a change to the normal gate. Never issue on a half-pair.
* Include a two-member write and a nonwrite or consumer checkpoint
  at unchanged event head. Compare the externally selected prefix
  to taking the largest readable pair. Predict a complete pair can
  be visible **before** it is selected. Losing a reply after selection
  must not duplicate a write. Missing a reply does not mean abort.
* Parent retains the expected reply inventory independently, checks
  exit status and exact bytes selected, removes only the generated
  primary, and restores without using it. Require identity, outcomes,
  exact retries, original feed and checkpoint or delivery proof.
  Reject a damaged selected slot, stale or missing latest authority
  or a wrong base. No more than eight unmerged records. Refuse an
  unverified destination and do not use a second active Store.
* Count positions, real exits, readbacks, transfer and selection
  work. Stop on silent shortening, invented outcomes, lost effects,
  accepted ambiguity or a ninth required record. Identify which
  durability and freshness assumptions are still external, including
  the cost of retaining the selection before exposing success.

Emit one compact `QOREDB_QUAY` report per profile, identical in debug
and release with protocol SHA-256 in `protocol_sha256`, `synthetic:true`,
false `hardware_timing`, `promotion`, `qualification_evidence`,
`deployment_authorized`. Separate variable costs and digests. This
is neither power-loss evidence nor an independent custody proof.
