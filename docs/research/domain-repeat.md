# Domain 026 — repeat the complete service, not a selected component

Secondary check frozen after the [primary protocol](domain-protocol.md)
produced `b8fe57130762ac4802c8b5afdc672b293ee147ade18c2afc8638a082fec85560`
and before two more unselected release runs. The initial offline
restore verifier reproduced all three authorities. Strengthen
verification to also compare every event-time locator in a mirror
against its source, refuse an absent unit, rebuild in a fresh
generation, and repeat old and current reads. Keep the original
measurements. The additional validation can increase service cost.

Run all three configurations twice more, serially, in the original
order on separate new generated domains. Within a run the genesis,
position order and domain identity must agree. Across runs allow
fresh IDs, state commitments, physical hashes and counters. Require
identical scheduled intent, expected verdicts, selected identities,
predecessors, ranked results, cut sequence and replay excluding only
the domain-specific fields. Report all observations. There is no
ranking by the best time across repeats or substitution of a passing
repeat for a failing one. Shared host noise and fixed arm order
preclude a general speed claim.

Separate scheduled-to-ACK from start-to-ACK, time in verified reads
and projection refresh. Test a *conditional* capacity bound: on
the current serial request loop, even with free transaction work,
do the measured read and catch-up intervals fit in the 1.5 s offer
window? Also show each of these totals in isolation. This is an
accounting contrast, not a prediction that asynchronous workers
will realize it. Report repair lag, actual overlap and audit lag.
Count compression attempts, realized and missed savings and the
cost of measuring labels on the same material. No new threshold
or model training on observed traffic. The existing fixture policy
is recalibrated unchanged on each run.

Use `qoredb-goals assess --screen` on each reconciled local arm.
Require rejection as synthetic regardless of timing. Preserve missing
multi-PB source, holdout, independent topology, energy, operator
limits, erasure and fleet evidence. A reproduced backup on one host
is not an independently placed replica.
