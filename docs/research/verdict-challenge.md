# Adversarial control: is the apparent dependency just a pattern?

Supplement to the [frozen comparison](verdict-protocol.md), recorded
after writing the graph generator and checking small graph correctness,
before reading the 48-case depth screen. Do not replace or rescore the
original output. This challenge has knowledge of the constructed shapes.
It is not a holdout.

If every earlier winner is supplied as a guess, each slot can
independently check its own bit against **the original conditions,
write guards and initial facts** using only guessed earlier bits.
The first differing slot in an incorrect vector must fail its check.
Do not trust a merely maximal conflict-free subset. Never accept
extra bits, authorize a write, or use this as an identity, freshness,
retry or recovery proof.

Try two deliberately cheap guesses: every initially eligible slot, and
only the initially eligible even slots. Check each in full on a hit.
Charge two vectors of checks, even on a miss; then use exact ordered
fallback. This is a falsifier for paying for the tree in the first
place, not a proposed production predictor. In particular the sliding
generator alternates offers. An apparent win explained by that pattern
is not evidence of a useful general execution architecture.

Exhaust **every possible guess**, not just these two, for every forward
graph and every initial veto set through five slots. Require exactly one
matching mask, with the independent interpreter's outcomes. Include an
omitted-observation counterexample: agreement given incomplete facts
must not be reported as safe. If a depth separation survives only on
cases handled by the cheap guesses, stop before engineering a runtime.
