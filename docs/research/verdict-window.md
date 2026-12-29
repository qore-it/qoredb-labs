# One business decision, many application views

**Decision: keep the checker, stop the proposed execution tree.**
The tree had a shorter ideal decision path in **one of 48** constructed
cases. A two-line guess explained that case. It had no such advantage
in an eight-request window. Do not build a runtime or train a model
on these results. The more consequential finding is **which business
dependencies the database itself must be able to see**.

[Architecture comparison and sources](verdict-protocol.md) ·
[Adversarial control](verdict-challenge.md) ·
[Model](../../crates/goals/src/synthesis/verdict.rs) ·
[Engine comparison](../../crates/reference/tests/verdict.rs)

## What would replace separate OLTP authorities?

Let teams own their schemas, policies and read models without each
owning a different account of whether checkout succeeded. The order,
reservation and payment intent are **one transaction** with one
request identity. Inventory can expose the remaining stock, finance a
ledger, and fulfilment a queue. Each view must name the same underlying
decisions and the cut it can actually answer. An old projection is
not permission to sell again. An external payment processor is not
inside this atomic boundary: its reply is another fact, not a choice
the database can invent.

The alternative to one giant serial application is not necessarily
many unrelated logs. Consider three distinct duties:

1. **Observe.** Authenticate an application and pin the branch and
   policy. Record what the user actually saw, including empty ranges,
   before the user chooses a write. Do not replay interactive choices
   against a new world.
2. **Resolve.** Once requests are closed, privately propose the entire
   vector of winners at one legal order. Independently check each bit.
   If an assumption changes, discard the proposal. This experiment
   changes only this step.
3. **Publish and serve.** Keep the recoverable order, contents, actual
   outcomes, policy and retry evidence. Publish all effects of a winner
   or none. Derived views can use different physical representations;
   they cannot redefine a past result. Fresh reads still require a fence
   and complete coverage, including for nonexistence. Forks, erasure,
   movement, reconstruction and the cost of lag still matter.

This is not a proposed database per department, a global transaction
across unrelated organisations, or an assertion that independently
committed service databases can simply be connected. The existing
store is the only writer in the tests. No consensus, failure-domain,
power-loss or multi-PB gate was relaxed.

## Privately solve for outcomes, not every possible database state

The [earlier owner-message experiment](preorder.md) asked which
information survives **before** order is known. Here the order and
complete observations are given. A slot is an offered transaction,
not necessarily a feed position. An edge `j → i` means that if the
earlier writer `j` succeeds, one of `i`'s guards fails. All effects
of a losing transaction disappear together.

For the ordinary guards at a fixed base, an observation already
invalidated cannot become valid again in this window. For example, a
later delete does not undo a change detected by an unchanged-range
guard. After checking the initial head, one bit per possible earlier
writer suffices for each guard. It is **not** a sufficient description
of arbitrary procedures, changing permissions, unobserved input or
predicates that can become true again.

```
accept[i] = initially_valid[i] AND
            NOT any(accept[j] for j in earlier_writers_invalidating[i])
```

**Why a proposal can be checked independently.** Assume a wrong vector
passes every equation. At its first wrong bit, all earlier bits have
their correct values, so the right side forces the correct answer:
a contradiction. This works for an untrusted proposal, not untrusted
observations. It provides no way to generate a good guess cheaply.
Two different earlier winners may block the same request for different
reasons. Always recover the first failing guard in original order, then
the first failing write. Count only successful writers when assigning
positions. Read-only and conflict outcomes still require receipts.

**How the tree proposes.** A contiguous interval need not distinguish
all incoming winner vectors. It needs only their distinct effects on
the slots inside it. Start with the empty blocked set; for each earlier
writer, add the union of its effects with each set already present.
This includes impossible combinations, deliberately. Each row maps
one such set to winners and their outgoing effects. Lookup the left
child, add only its winners' effects to the right child's input, and
combine. Induction on adjacent intervals gives the ordered result.
At the 65th distinct set stop; keep the wasted work and use the exact
ordered control. Nothing is truncated into an ACK.

## What survived the tests

The [independent interpreter](../../crates/goals/tests/verdict.rs)
agreed on all **33,866** forward graphs and initial veto sets of
length one through five. In a second pass with a final read-only
request, exactly one of the guesses worked in each case: **1,065,508**
vectors checked. This is exhaustive over those inputs, not over
arbitrary transactions or interleavings.

The [durable comparison](../../crates/reference/tests/verdict/support.rs)
ran 312 guarded requests on 31 fresh local histories, including all
24 orders of four requests, all six ordinary guard types, a stale
base, conflicting implicit writes, two 64-slot sliding cases and a
width fallback. The model predicted each outcome, first conflict
and position **before** calling the engine. Flipping any one proposed
bit failed the check. Tests checked complete transaction groups,
version links, historical points, live ranges, audit and identical
retries on both sides of reopen. Changed intent under a bound ID was
refused. These are generated ordinary-store cases, not independent
production applications, faults or a new publication protocol.

The depth screen crossed six shapes, four lengths and two initial
conditions. The following are the 64-slot cases without an initial
veto. Depth is ideal dependent steps **after** graph and directory
construction. Rows are cumulative logical entries built by the tree.
These are not milliseconds, speedups or measurements of parallel CPUs.

| Shape | Edges | Commits | Largest signature set observed | Rows built | Tree depth | Best baseline depth |
|---|---:|---:|---:|---:|---:|---:|
| Independent | 0 | 64 | 1 | 127 | 13 | 1 |
| One hot key | 2,016 | 1 | 2 | 247 | 13 | 1 |
| Predecessor path | 63 | 32 | 2 | 247 | 13 | 7 |
| Sliding ranges | 288 | 32 | 9 | 270 | 13 | 15 |
| Nested ranges | 528 | 32 | 33 | 319 | 13 | 1 |
| Paired crossings | 32 | 32 | 65, stopped | 63 discarded | fallback | 1 |

**Edge count is a poor admission rule.** One hot key has thousands
of edges but only two possible effects on a later interval. Just
seven independent crossing effects can require 128 combinations.
Six crossing cases fell back, including the cost of constructing
15, 31 or 63 rows before the ordered pass. This is a limitation of
this decomposition, not an inherent cost of those transactions.

The only strict separation was the predicted sliding case. It paid
270 row evaluations, 6,480 logical table bytes, 287 lookups, 3,840
source visits and 1,492 union attempts. Eight-slot chunks needed only
176 decision evaluations. The two steps of ideal depth saved do not
pay for construction by themselves. At eight slots, tree depth **7**
lost to **4**. The current recovery bound is unchanged.

The [challenge](verdict-challenge.md) exposed a shortcut: every even
slot wins in the unperturbed sliding case. Slot zero wins, each odd
slot is blocked by its even predecessor, and each subsequent even
slot observes only losing odd writers. Checking that guess requires
no winner from a preceding check. With the prescribed initial vetoes
the pattern breaks, only 28 of 64 win, and parallel peeling takes
three rounds against the tree's 13 steps. Across all 48 cases the
two guesses hit in 16 cases and missed in 32. Charge 2,880 slot
checks plus 960 ordered decisions on misses. This is an explanatory
control, not evidence that guessing is a good production strategy.

## The more important failure: an invisible dependency

Payment updates its ledger and inserts a shipping label. Checkout
writes different keys, but previously observed **no labels** in the
shipping range. In that order:

| Evidence supplied | Payment | Checkout |
|---|---|---|
| Complete range dependency | Commit at 2 | Conflict on condition 1 (zero-based) |
| Delete just that dependency from the model | Commit at 2 | A proposed commit at 3 passes the local equations |

The ordinary engine still rejected checkout. There was **no** position
3 or order record. This negative control corrupts only the model input;
it is not an engine bug. Comparing write keys alone, checking an
internally consistent proposal, or hashing incomplete evidence cannot
recover that missing fact. The [Roots experiment](roots-016.md) found
a related failure for incomplete indexes.

## Replay and limits

From Labs, identical in Nushell and Bash:

```sh
cargo test --locked --offline -p qoredb-goals --test verdict -- --nocapture --test-threads 1
cargo test --locked --offline -p qoredb-reference --test verdict
```

Run both again with `--release` before `-p` for the optimised check.
Keep the compact JSON after `QOREDB_VERDICT ` and `QOREDB_GUESS `
respectively, excluding prefix and line ending. The
[controls](../../crates/goals/src/synthesis/verdict/controls.rs)
are deterministic. The interpreter checks outcomes and first reasons;
the reference fixtures compare against independent store decisions.
The [lowering](../../crates/reference/tests/verdict/model.rs) uses a
known complete generated key inventory and scans earlier candidate
writes. That is **not** a scalable or authenticated way to discover
cross-application dependencies.

| Object | SHA-256 |
|---|---|
| Original protocol | `ffd472d618b0911c084c0a959c0433b77349c7987e1f6d8450e9d899d8f96e75` |
| Challenge | `4166ddc1cf0756f0ba93497220435781a1441873fd915f78fdc00f70be2259c3` |
| Structural report | `72097d5445f17105f28352dfa05fea23843e8f867bba2b51b91a0a68df2fbe93` |
| Proposal report | `428f09f8ddd45eddb3bf3a2f909f4d892d59da9e584adaaaeb36549ffd3a90be` |
