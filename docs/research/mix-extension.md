# Mix 017 extension — is the scheduling gap predictive?

Freeze after the primary schedule search and **before** running this
follow-up or measuring the CPU gate. It does not change the primary
[protocol](mix-protocol.md), SHA-256
`164ab13ed24086b94d9727f3710041fd0a9b387a106245b8b0df90c38e78438e`.
The primary timing file SHA-256 is
`f8d623721de471eee5b471b0903e65186bb0af85250d6314d188261779938d71`.

At 32 µs the best constant timer (smallest tied: 32 µs) covers 81
of 87 feasible traces. Even free per-trace selection among the six
timers cannot cover the other six: IDs 50, 54, 58, 62, 106, 110.
All involve inline State and clustered arrivals. The urgent small
head can have room for a large body even when several such bodies
would block the rest of the queue.

Try one alternative, **one expensive body per wave**. A body is
expensive if its serialized service alone exceeds the fixed step.
Treat the second as another same-wave exclusion, not a refusal;
leave it in its FIFO. Hold the coalescing timer at 32 µs for both
controls. No future observations or prediction. Keep the original
trace, deadlines, protected bytes, quotas and missing-zone screen.
Reject as a universal replacement on any regression.

Test the original 192 traces and fresh mixes `(400,8)`, `(800,6)`,
`(1200,4)`, `(1600,2)` with the same axes. Also test the fresh
traces at 16 and 64 µs; no selection or tuning using those results.
Include a counterexample with eight simultaneously ready inline
100,000 B jobs, 160 B each for indexes and identity, 1.15 ms deadline,
1 MB pending limit and no opposing traffic. Determine whether the
cost of the extra waves can by itself lose a feasible deadline.
Count gains and regressions per trace, not just net wins. Keep the
offline solution separate. Synthetic knowledge of the trace label
is not a production feature. No training without both a meaningful
remaining gap and independently permitted causal evidence for it.

CPU comparison detail: charge common intent commitment, two independent
checks of the staged body and exact posting projection, plus either
another publisher scan or comparison of both sets of receipts with
the intended commitments. Use a fixed-width, position-bound receipt,
not an artificial cost to regenerate workloads or parse JSON in one
arm. Retain timing of each component. Fail on any changed generation,
position, outcome, body, posting or owner. Two matching but wrong
digests cannot substitute for the intended one. This isolates a
necessary content/identity check, not query validation or durability.
