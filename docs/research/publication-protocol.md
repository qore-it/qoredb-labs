# Publication 002: frozen missing-owner test

**Decision.** Can an unrelated transaction join a durable, ordered,
resumable domain prefix while the former publisher is unreachable? Can
expiring publication rights remove an ordered durability dependency
compared with distributed batch construction and an active directory?
Use the [discovery 001 question](architecture-discovery-001.md#one-next-question)
and [product invariants](../contract.md). This is a finite information
and protocol test, not a deployment or timing run.

## Placement and failure boundary

One domain, owners A and B, one independent witness W. A is the epoch-1
publisher. Partition A, including its private decisions and any clients
that heard them. Keep B and W reachable. B may take over in epoch 2.
The directory is fixed and known, including the designated recovery
source for each epoch. A request carries the epoch it was issued under.
There is no message from A required for takeover. An old request already
in flight can race the seal. Reject stale generations at the recipient,
not merely at the old sender.

Assume each accessible journal supports durable conditional append and
an atomic switch of epoch with its first new frame. It returns the
complete trusted sequence or unavailable, never a locally guessed tail.
Do not assume a working journal when testing its unavailability. This
is the abstraction being charged: it does not implement consensus,
replication, fencing clocks or protection against a lying journal.
Grant the lease path even perfect expiry. Charge any required wait
separately from message depth. No promise of progress during arbitrary
partitions. No growth of the eight-decision recovery window.

## Contrasts

1. **Per decision:** A publishes each complete decision at W before ACK.
   W serializes the old append against B's first epoch-2 append.
2. **Closed batch (control):** same W, but independently prepared
   eligible decisions may be closed together, with one ordered membership
   and all exact outcomes recoverable. No reservation holes or vote from
   an inactive owner. Allow the seal and B's first batch to be fused.
3. **Expiring right plus participant mirror:** before ACK, replicate
   the complete ordered decision to B, not to a central per-decision W.
   B is a participant on joint work and an additional mirror on A-only
   work. After expiry, B reads the now-closed local journal and carries
   the prefix into W's first epoch-2 append. Give this arm the same
   batching. Deny any later append under the expired right.
4. **Private expiring right (negative control):** give B and W the
   prepared commands, directory and expiry but leave the actual choice
   private to A. Try every possible first winner or omission before
   publishing B. Count blocking separately. This control deliberately
   withholds recoverable decision evidence; do not deploy it.

## Histories and checks

- Start from an independently available base with an empty guarded
  range, a deletion fence and a pinned fork. Stage two different intents
  competing for the same absence. Both were validated against the empty
  base, so at most one can commit. Use both a left-only claim and a
  claim with an atomic B-side effect. A prepared effect is not visible.
- For each design and shape use five histories: neither decided, or
  either winner with ACK delivered or lost. The two unrelated B writes
  arrive together **after** the possible ACK. Their feed positions and
  retries must be stable, with any committed old decision before them.
  No fresh knowledge from the clients. Group histories by the bytes
  and facts actually reachable at takeover. Show whether any single
  emitted prefix can be legal in every world in a group. Test even
  against just the two incompatible ACKed histories, independently
  of how a prepared but undecided request might be resolved.
- Separately run both linearizations of delayed publication versus the
  switch/expiry. Restart B before the first frame and after each
  durable frame with every possible prefix of B's receipts delivered.
  Retry both requests. Reopen using only the durable evidence. Exercise
  exact and conflicting retries, a stale returning owner, a conditional
  write based on the old empty read, branch isolation and the deletion
  fence. Remove a required journal and test full-window admission,
  including a pair that would straddle the cap.
- Require exact transaction order, real-time precedence, unsplit
  effects, position and retry identity, no invented absence and no
  unaccounted ACK. Missing evidence must block, not silently skip.
  Only publishing the complete prefix with A still absent counts as
  progress. Waiting for A is not success.

## Work and stopping rule

Count logical durable appends, destinations, serialized exchanges,
takeover reads, records replayed, expiry waits and decision bytes.
Use a fixed model encoding: 8-byte epoch, 8-byte predecessor position,
one-byte count, then three bytes per toy decision (request ID, operation,
value). Charge copied old frames if carried into W. Include both new
requests and report the old publication separately. State what is
common or omitted. Do not translate these costs into throughput or
credit an unimplemented overlap.

Stop a design on the first unsafe ambiguity. If the safe alternatives
all require reachable outcome/order evidence before exposure and none
removes a necessary exchange versus the batched control, keep batching
as the reference and move the campaign to renewal. A different location
for the witness is not its elimination. Reopen only for a mechanism
that changes the information or failure boundary, not another encoding.
