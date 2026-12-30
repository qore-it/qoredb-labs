# Can the application keep its original event source?

R6 with R1 and R3. The [scale model](../scale-model.md#keep-the-event-source)
asks for continued growth, not another fit to a generated size ladder.
[Packed units](../packed-unit.md) preserve logical history on a move.
[Indexed checkpoints](../indexed-checkpoints.md) reuse unchanged pages
but have fixed depth. [Renewal](renewal-003.md) separates a logical
pin, an outstanding physical reader and current permission. Change
the **address and format boundary**: force repeated exhaustion of
small local counters, append on new physical units and read both
earliest and latest through different encodings. Do not change the
ordinary format, verifier, store or client.

Use a deterministic file-backed Labs model. One permanent domain,
ordered transaction records with complete members and request IDs.
Maintain a stable position (extensible ordinal or segment plus slot)
and a resume token that never depends on a filename, device, owner
generation or codec. Compare a fixed-width capped map and a directory
that grows by adding levels or units. Check variable-width carries,
canonical decoding, ordering and at least one artificial boundary
beyond u64. Do not claim existing clients can cross that boundary.

* Add capacity repeatedly without changing the event source. Reopen
  using only selected metadata and addressed files, not a directory
  scan or retained builder. Charge the selector and lookup work.
  Account for what grows on cold start and for any hidden metadata.
* Keep an early pin and a lagging cursor. Read corrections and resume
  across new units. Replace an old unit on a different local path in
  a second format and verify it against the original logical records.
  Interrupt before and after selection. Unselected bytes must not be
  adopted. Retire the predecessor, reopen, and check that old and new
  consumers see whole transactions in order. Verify request identities
  and changed-intent refusal. Challenge stale/foreign tokens, gaps,
  corrupted or swapped content and missing selected files.
* Name remaining finite limits. Quantify the extra bytes, reads and
  rewrites as the number of units grows. Contrast with a full rewrite
  or fixed-root exhaustion. No free directory, private oracle, alias
  or offloaded global restart. No service timing or real fault-domain
  claim. Stop at wrap, alias, old token invalidation, stale selection,
  torn transaction, false absence or a required domain-wide rewrite.

For the [parallel routing screen](run-labels-protocol.md), additionally
derive the long-run scaling of address state as the number of capped
runs grows. Separate the economics of adding resources from a
fundamental requirement to replace the event source.
