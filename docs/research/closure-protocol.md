# Closure 014 — which durability wait establishes the decision?

Freeze before implementation. Generated histories on one filesystem,
trusted actors and peers, unique increasing terms, durable synced
votes, three voters and one nonvoter. No rollback of votes or silent
volume substitution. One unresolved proposal, possibly a run of four
individually positioned decisions. No weakening of the quorum, read
barrier, retry, policy, voting-generation or recovery contracts.

## Admission

In [Serving 013](serving-013.md) even free projection installation at
unchanged vote and learn costs would leave 44.56 ms per group in
one failed suffix cell. Its average voter spent 31.12 ms per group
persisting learning, versus 12.57 ms in acceptance. This is plausible
headroom for the 40 ms screen, not proof of critical-path savings.
Even the lowest observed voter occupation for acceptance alone was
over 2,500 µs per position, not the illustrative 8 µs. A local win
cannot qualify the product.

[Model](../../tools/closure-model.nu) one undecided start position,
three terms, all nonempty first acceptance sets, later promise
majorities, every second acceptance subset of those promises and
each final promise majority. Treat different-width groups as whole
values. All six observations of one visible vote among two survivors
admit both a lone acceptance and a possible majority. Test the
rule that adopts the highest eligible ballot, never discarding a vote
merely because no learned marker survived. A missing record is also
not a license to serve one unchosen acceptance.

## Paths

All arms use Complete, Ordered validation and the checked serving
suffix. Match epoch, commands, permitted servicing lag, placement and
learner work. Compare four alternatives under the same logical ACK:

- **Recorded**: the existing persisted vote and then persisted
  certificates, followed by construction of the serving suffix.
- **Overlap**: the same durable writes. Build the *unexposed* suffix
  concurrently with the second write. Join and check both before
  answering. This is the strong two-write control.
- **Frontier**: durably protect the immutable complete batch in an
  independent local store at each voter **before** accepting its
  commitment. Carry a closed prefix into the next ledger update.
  Count both stores; the extra local store is not a new fault domain.
- **Carry**: durable acceptance contains the complete batch. After
  majority acceptance, communicate the decision, check the full run
  and apply it on a majority before replying. Hold at most one
  uncheckpointed learned run. Persist its certificates atomically
  with the next vote, or force a seal before physical installation,
  membership change or idle drain. No second blocking ledger commit
  on that normal close. This is **not** removal of the learning RPC.

No more than eight uninstalled logical positions on any voter. On
restart, a tail with no surviving closure must go through election;
no raw vote or projection is client authority. Charge local replay,
remote catch-up and any adopted proposal together. A volatile closure
can support exact reads and learner transfer only at the verified
learned head. Require refusal rather than a ninth position.

## Failure and comparison schedule

First distinguish loss of proof from loss of command. Exercise
lone and chosen acceptances indistinguishable on the surviving pair,
competing ballots of different widths, old terms, dirty reads, an
uncertain reply and restart after a successful ACK with no idle drain.
Include policy, cross-route writes, a predicate abort, a read-only
result and a fork from an intermediate cut. Check recovery at and
beyond the eight-position budget. Reopen the surviving stores
without relying on destructor publication. Require exact retries and
current authorization after election and after donor-free replacement.

One measured release run. Cross the four paths with steady and paired
burst offers, and repeated or distinct target keys within a group.
Rotate Recorded, Overlap, Frontier, Carry left after each block.
Use eight cold decisions and the Serving 013 workload. Per cell,
schedule 16 four-attempt groups over two seconds, one every 125 ms
or two together every 250 ms. Do not pace offers by completions.
Use the same independent maintenance worker, one grant per pair:
install the serving state and copy the two four-position runs to a
nonvoter. Include queueing, backpressure, terminal seal and drain.
Switch generations, remove the original donor, verify all intermediate
cuts and retry identities, then extend the sibling.

Keep the 40 ms maximum successful group close, 250 ms maximum
scheduled-to-reply, 20 ms maximum offer lateness, 20% spare time
on both workers, all 64 attempts completed and at most one
maintenance grant outstanding at two seconds. Require takeover and
drain plus switch each within two seconds. Price voter occupation,
extra durable writes, held evidence, read checks, replay and
maintenance, not only successful latency. Reject any inconsistent
history; report genuine budget misses without rerolls. No general
throughput, power-loss, device-independence or PB claim.
