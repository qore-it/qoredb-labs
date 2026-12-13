# Ingress 021 follow-up — how much early knowledge would help?

Freeze after the [main test](ingress-protocol.md), before testing
which **individual** bulk objects to place early. Original probe
SHA-256 `7d50cce424ca18c79eb5b35e55e9df79be9f8925c72f5f26516840521c8655bd`,
calendar prices `7783e9067a1e779a412d8436281cbce780b95d75c6384a17eb959734ea9aac7c`
and model `fd5f08d1d6afaa2ba2a8757b3e884706ce99978c43f18c9f1a7e363efca12257`.

None of the 124 fresh local verification intervals met 13,896 ns;
the isolated resident check met it in 123. At zero propagation,
substituting each observed local price across all bulk jobs in a
calendar gives 32–44 feasible server calendars of 48. This doesn't
mean the whole domain needs to be precomputed. The explicit gate
on the **first** bulk job suggests a simpler policy to test before
hypothesizing a learned selector.

For each measured generation, width and piece count:

* Replay Pipeline on all 48 original and 64 transfer State calendars
  with the same pressure and fixed 32 µs step. Substitute the same
  `local_ns + 160` service price for each fresh bulk preparation.
  Preserve actual arrival reservations, joint observations and
  deadlines. This probes a common price, **not** an observed arrival
  distribution. Keep the slowest samples. No further measurement.
* Compare no material already available, at most one preverified
  immutable object (always the first if needed), and a free oracle
  allowed to select **any one**. Check each alternative that might
  improve the first-object rule. For reference also allow every
  object to be resident. `resident_ns + 192 + 160` includes a
  three-summary read and the binding debit. Charge the measured
  preparation to a separate prior frame, including reserve, and
  200,000 B of additional temporary body storage per early object.
  Preserve owner and issuer charges. Never use an early object for
  something chosen by an as-yet-unobserved client.
* Verify the changed schedules forward and against a separate
  backwards recurrence. Count only **incremental** gains over the
  deterministic rule, including the existing 2 and 10 PB placement
  restrictions. Carry the earlier Turn and Mixed bounds unchanged:
  no placement can remove a necessary client response. A result
  requiring early material is conditional on its actual existence,
  scope, authorization and retention, not permission to move the
  workload's time origin.

This deliberately favors foreknowledge. No predictive model is
warranted by a zero or physically ineligible margin. Do not use
the generated labels as representative training or holdout data.
