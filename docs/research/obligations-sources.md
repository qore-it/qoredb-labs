# D075 · Which dependency can move?

Primary-source review, 2026-12-21. No published timing, failure
threshold or correctness result transfers to the proposed protocols.

* Liskov and Cowling, [Viewstamped Replication Revisited](https://pmg.csail.mit.edu/papers/vr-revisited.pdf),
  §6.1. Witnesses can avoid executing the service but do not eliminate
  log contents. Keep the full input transfer; make the location of
  state and the price of restoring execution explicit. A log-only
  witness is not one of our two required applications.
* [AWE](https://arxiv.org/abs/1402.4958), §3.2, puts fragment
  acknowledgements before the metadata update. Charge the owner
  preparation barrier, reconstructible contents and the common close.
  A cheap directory alone is not a replicated transaction.
* [Racos](https://par.nsf.gov/servlets/purl/10508473), §3.
  Count recipients that do not reply and check the redundancy
  threshold before claiming coding savings. Its `n ≥ 2f + k` gives
  no `k > 1` at our fixed three members and one failure. This
  excludes that particular shortcut, not all coded protocols.
* Isard et al., [Dryad](https://www.microsoft.com/en-us/research/wp-content/uploads/2007/03/eurosys07.pdf),
  §§2 and 5. Encode actual dependencies in a graph, not the sum of
  complete alternatives. Challenge a parallel schedule by putting
  its operations back on one resource. Charge CPU on both branches;
  an asynchronous job scheduler does not confer durable agreement.

The [earlier controls](discovery-reset.md) keep deterministic input
ordering and speculative execution open. The [price audit](tournament-074.md)
is a negative control: an incumbent plus nonnegative work cannot
justify running another optimizer.
