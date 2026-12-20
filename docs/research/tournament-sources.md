# D074 · Primary mechanisms used to design the search

Review on 2026-12-20. No throughput numbers, correctness or novelty
claims transfer from these sources.

* Romera-Paredes et al., [FunSearch](https://www.nature.com/articles/s41586-023-06924-6),
  *Nature*, 2024, sections Specification, Evaluation and Programs
  database. Let a proposal change executable behavior, not a score.
  Here an eight-token program changes the flow of evidence and the
  committed object. The evaluator remains outside the proposer.
* Polgreen et al., [CounterExample Guided Neural Synthesis](https://arxiv.org/abs/2001.09245),
  §6. Use bounded feedback from failed development proposals.
  Stop crediting feedback if unseen graphs still fail. Neither
  training cases nor earlier counterexamples are new holdouts.
* Egolf and Tripakis, [protocol synthesis](https://arxiv.org/abs/2501.14585),
  TACAS 2025, §§3–4. Separate the grammar from the verifier and
  eliminate equivalent candidates. Do not prune an entire family
  just because one failed: keep the witness and compare a repair.
  A finite crash schedule is not general liveness.
* Lao et al., [GenDB-V](https://arxiv.org/abs/2611.02779v1),
  §§3.2 and 4.2, preprint. Keep a deterministic semantic target
  outside generated code. A checked query plan is not a replicated
  transaction protocol; challenge interrupted publication separately.

The [architectural controls](discovery-reset.md) also retain Calvin's
ordering distinction, the costs of participant coordination, and
parallel execution with revalidation. No clock bound, knowing future
user choices, or early speculative visibility is granted.
