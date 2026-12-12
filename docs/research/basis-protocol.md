# Architecture 006: work backwards from the answers that must survive

**Question before refinement.** Can a recovery path reconstruct one
already published domain order from existing projections instead of
reading a second complete decision journal? Can we generate alternatives
we didn't nominate, and explain why a set of facts isn't enough?

## Competing systems

Keep the [contract](../contract.md) and [query rules](../query-semantics.md).
All designs need an externally fenced, recoverable decision, payload,
exact validation, stable identities and policy enforcement before ACK.
Keep the local eight-decision recovery bound. No change to a product
default, no deployment claim, no training.

| Family | What orders the history | Growth and failure cost to charge |
|---|---|---|
| Participant state | Serializable owners publish atomic versions and close a shared frontier. | Index fan-out, clock or quorum assumptions, conflict evidence and frontier recovery. |
| Ordered outcomes (control) | A replicated compact batch of committed IDs refers to immutable payloads. | Ordered closure, replica placement, lagging projections and independent repair. |
| Ordered attempts | Seal an execution schedule, validate deterministically, retain all non-derivable inputs. | Reproduce actual interactive choices, rejection, policy and software semantics, not just the program. |
| Reconstruct from lanes | Keep committed per-owner histories and enough information to reconstruct their exact interleaving. | Prove completeness, pay for surviving lanes and order information, reconstruction, movement and skew. |

[Publication 002](publication-002.md) ruled out an unknowable outcome.
We do **not** revisit that decision or claim a round saved. Vary which
recoverable facts encode an already decided order. Give the control
the same batching, payload addresses, compression and placement rights.

## Prediction and limits

Two complete ordered lists, one per route, may agree after `A C X`
and `C A X`, while a feed, pinned cut and retry receipt cannot. If one
route also knows **which global positions** it occupies, fill the other
slots in order from the other route, counting shared IDs just once.
For `l,r` independent single-route events in a gap between shared IDs,
there are `choose(l+r,l)` possible interleavings. No scheme preserves
all of them for free. A deterministic merge can restrict those choices
**before** exposure but cannot retroactively change an observed one.

Label correction before the primary comparison: the original example
used `A B X` and `B A X`. Both A and B touch L, so that pair is
distinguishable. Check it as a negative control too. No history,
channel, profile or decision rule changed.

With fixed scheduling, submission order plus the accepted set should
suffice. With freely reordered overlapping requests, it should not.
Losing the sole position map should break the proposed lane recipe.
Compare against two independent copies of the outcome tape under
one loss, not one unprotected copy. Look for other minimal combinations,
not just subsets of these controls.

## Frozen histories

One local store per distinct committed word. Seed `L,R` together at
effective time 0. Five distinct, known request bodies:

| Request | Mutation |
|---|---|
| A, B | Put the request letter on L at time 30, 10 respectively |
| C, D | Put the request letter on R at time 30, 10 respectively |
| X | Delete L and R together at time 20 |

Every permutation of `ABCDX` is a possible adjudication schedule.
Any subset of `ABCD` may publish; `X` always publishes. Others never
enter the committed prefix. The mask represents external choices
before publication, **not** a test of transaction validation or a
claim that a logged submission always commits. All five can overlap;
none of the possible orders has to reverse a real-time predecessor.
The seed and up to five decisions fit inside eight.

Derive the expected ordered word independently by filtering the schedule.
There are `120 × 16 = 1,920` worlds and `Σ choose(4,k)(k+1)! = 261`
different words. Normalize away the run-local store ID only **between**
fresh stores. Within each store require actual identity, complete
transactions, pinned and effective-time answers and exact retries
after close and reopen. A word determines every request position and
version because all bodies, ordinals, seed and interpretation are fixed.
Never identify an outcome solely by the final rows.

Assume trusted, complete, same-cut observations or **explicit loss**.
Immutable bodies, cut length, operation semantics, directory, applicable
permissions and latest fencing evidence are common. Do not give any
alternative a free readable ordering digest, placement hint or oracle
for an unknown choice. Keep comparisons within the same public length.
No approval to derive facts from a real user's history.

## Search

Generate the following channels; retain equality within a channel,
not numeric distances. Each access path has its own storage obligation.

1. `outcomes` and `mirror`: two copies of the ordered committed IDs.
2. `offers`: submission order; `schedule`: sealed adjudication order,
   including the non-publishing requests.
3. `members`: the unordered set of committed IDs.
4. `left`, `right`: ID subsequences touching L, R, including X on both.
5. `left_slots`, `right_slots`: the corresponding position bitmaps.
6. `heads`: last writer ID per key including a tombstone, no positions.

Derive committed observations from the **reopened** engine feed and
compare to the independent generator. For each of these three profiles,
enumerate every subset of channels:

- Fixed: offers equal schedule. All selected observations survive.
- Flexible: offers are `ABCDX` in every world. All schedules possible.
- Flexible plus loss: as above, require the **same installed set**
  to work intact and when any one channel is unavailable. Loss is
  a thought experiment about placement, not a simulated server crash.

Reject a set if even one pair of comparable worlds requiring different
answers has no channel in that set with **two readable, different**
values. Missing is not a distinguishing value. Keep all inclusion-minimal
sets, not just the smallest; a field is not a byte or a network round.
Report counterexamples for rejected controls. Cross-check by independent
grouping of the observable tuples, and reconstruct the lane order directly.

Stop on any wrong answer, unaccounted position, false retry, inconsistent
control or disagreement between searches. Even complete separation
is only an information test. Without an advantage over equally placed
and encoded controls, do not tune a new log format. Instead identify
the first shared assumption that requires a real implementation test.
