# Can owners send what the orderer needs before it selects an order?

**Yes for validation in this restricted language. No for independent
local verdicts in general. Neither is a new durable commit protocol.**
The interesting change is *who needs to know the order and when*, not
how many bytes a message saved.

[Prior decision and experiment](discovery-reset.md) ·
[Decision record](preorder.json) · [Campaign](../campaign.md)

## A failure the engine reproduced

Four overlapping requests read an empty view. A guards the empty
time-5 range covering keys 127 and 128 and inserts key 126. B reads
126 absent and inserts 129. C reads 129 absent and writes 127.
D reads 127 absent and writes 128. Before certification, another
transaction writes **one** key at time 5.

Give the owners the final order A, B, C, D. One owns 126 and 129,
the other owns 127 and 128. Each executes that order with only its
own predicates and writes. Can a coordinator recover the verdicts
from those two sequences, even with an arbitrarily clever merger?

| Prior write | First owner | Second owner | Actual decisions |
|---|---|---|---|
| 127 | ✓ × ✓ ✓ | × ✓ ✓ × | × ✓ × × |
| 128 | ✓ × ✓ ✓ | × ✓ ✓ × | × ✓ × ✓ |

Here ✓ means committed and × means conflict. A fails either way,
so B succeeds and C fails. C's tentative local write must not mask
whether D actually observed a changed key. **Identical messages
require different answers.** More compute or a neural model at the
merger cannot repair this missing distinction.

## What the generator produced

The [compiler](../../crates/goals/src/synthesis/exchange.rs) takes
individual operations over a finite product of two owners' states.
It starts with one symbol per owner. Split states that would give
different answers or different successor symbols for any peer state
and action. Repeat until stable. Each owner can then encode its own
state without the order or the peer state. The receiver executes
the resulting transition table in the selected order. It does not
call the original oracle or query the owners again.

An independent, more permissive bound considers all final permutations
at once. Two private states must be distinguishable if any fixed
peer state and permutation require different outputs. The compiled
machines matched that bound on every case. This is a minimum for
**two simultaneous deterministic messages of fixed width on this
product**, not for interactive protocols, general databases or bytes
on a wire.

The [experiment](../../crates/goals/tests/preorder.rs) exercised
three request shapes × three balanced key partitions × 81 possible
starting states × 24 orders = **17,496** model cases. All generated
answers matched an independent event-based interpreter.

| Cross-owner split (left keys) | Orders where local verdicts are ambiguous, of 24 | Symbols left × right | Transition entries | Bits before order | Bits if told order first |
|---|---:|---:|---:|---:|---|
| 126, 127 | 20 | 6 × 4 | 96 | 5 | 5 for all |
| 126, 128 | 12 | 4 × 6 | 96 | 5 | 4 for six, 5 for eighteen |
| 126, 129 | 16 | 4 × 4 | 64 | 4 | 4 for all |

Independent inserts and contention on one unique key had no such
ambiguities. A rule taking the stronger local veto was wrong on
1,742 of 5,832 cross-owner cases. These are constructed cases, not
workload frequencies.

For the last split the existing `synthesize` solver found a short
way to express the generated classes. The first owner reports whether
126 and 129 exist. The second reports whether 127 exists and whether
**either** 127 **or** 128 is visible at time 5. The simple rule
matches the generated optimum. Give it to all compatible designs.
The four bits exclude identity, policy, contents, cut and proof. They
must not be compared with the size of a durable transaction.

## Independent checks and limits

The [reference tests](../../crates/reference/tests/preorder.rs) ran
158 fresh local histories per profile. They read actual Latest and
Effective facts at a pinned view, split those observations three ways,
and compared generated verdicts with real ordered certification.
They checked receipt positions, complete feed values, reopening and
exact retries, including reversed retries. Five histories isolated
one responding voter. **The existing quorum made every decision.**

Losing one uncopied sender message can make the problem insoluble
in every tested shape and split. Reusing an old symbol after the
parent changes also has a counterexample. A voter loss tolerated by
the existing engine does not solve either problem for the proposal.
All initial observations were empty. No arbitrary interactive program,
branch churn, changing permissions or recovery price was established.
The full product grows exponentially with independent keys. Even a
small output table can be prohibitively expensive to generate.

The live test uses additional times and payloads, not an unseen
workload family. The shorter expression search was prompted by the
first result; it is explanatory, not a blind holdout. Neither a model
nor a candidate engine is promoted. The next architecture comparison
must charge common-parent closure, message recovery and exact fallback
before crediting a removed round.

From the project environment, identical in Nushell and Bash:

```nu
cargo test --locked --offline -p qoredb-goals --lib synthesis::
cargo test --locked --offline -p qoredb-goals --test preorder -- --nocapture
cargo test --locked --offline -p qoredb-reference --test preorder
```

The local evidence bundle is `/tmp/opencode/qdb-discovery.jgg1I64v/research.json`.
Its digest and the frozen question are bound in the decision record.
The cloned archive preserved the 45 earlier observations and added
`observation-dd98a51fa6c3111cc0481193e1e817ab2318bcc8fb43129d29599ebb379f9cb9`.
