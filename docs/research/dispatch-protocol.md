# D065 · does a resident round leave room for serial service?

Keep the [D064](upstream-064.md) indexed path, one rotating combiner
at 50 Gbit/s and two fixed at 100 with a 200 Gbit/s switch. Preserve
direct and separate-ingress controls and the 100 Gbit/s common cut.
Check both term loads, all seven calendars, 20% reserve and the original
growth and repair deadlines. No local device remeasurement, authority
from a replay, or evidence for qualification.

## Admission before execution

The checked D047 InlineSeal traces have twenty later windows of
each shape. Even member zero's serialized read-side calls alone took
at least 227,843 ns for Guarded and 1,225,095 ns for Reply, including
instrumentation. No saving in thread launch can rescue that complete
implementation. Do not tune it. Ask instead whether a different,
pre-positioned voter service could use the same ordering protocol.

Charge caller time, actual frame bytes, validation, decision work,
application, and each local read separately from the protected step,
flight and round dispatch. At unchanged 2 µs one-way flight, no
additional round cost and 100 Gbit/s, the serial ceiling is 24,392 ns.
At 1 µs flight and 32 µs persistence, there is room for at most
1,456 ns of added work per round at 100 Gbit/s, 1,126 ns at 50.
Even granting free service, flight and persistence, the uniform
allowance is only 7,156 ns at 100 Gbit/s. This admits a dispatch
prerequisite test, not another flush trial.

## Protocol

Compare per-round scoped threads and three resident lanes with one
whole round admitted at a time. Preserve individual local calls, peer
identity, the unavailable third member and the same response checks.
Charge admission, handoff, joining and worker lifetime. No simultaneous
claim on a busy lane. Never reuse a dropped answer or accept an
uncertain vote as success. Challenge stalls, stale responses, term
and policy changes, partial learning, retry and recovery. The caller
waits for admitted work to finish; transport liveness is not assumed.

Run six pairs each of Guarded, scalar Reply and explicitly pending
Reply on copies of one generated genesis. Alternate which arm goes
first and rotate the three cases. Use D047 InlineSeal, term 2,
members 0 and 1, three successive eight-position windows. Preserve
the early Guarded requests and all late caller choices. Only the
seven starts after Observe in later pending Reply windows may share
Inspect. Never group a scalar caller. Independently replay every
exchange, activation, feed, prefix, exact retry and term-3 reopen.
Reconstruct D048 records at both voters and compare to the scalar
image. That image is a check, not a new online vote.

For each live run replay only the ordered **fan-outs** through the
same scheduler on predecoded typed packets and already available
responses. Bind input and output to the checked live exchange.
Measure a single round at a time through return of all jobs. Keep
setup and process CPU visible. This deliberately optimistic test has
no real service, storage, network latency or useful ACK. Never use
its responses for a live decision. Report both intact traces and
the dispatch slice; do not subtract independent medians.

Invert all fourteen inherited rows for both arrival contracts at
0/500/1,000/1,500/2,000 ns flight, 0/16,000/32,000/646,641 ns
protected time and 0/50/100 percent other local work. Check the
last funded integer and its failed neighbour. For measured windows
sum the individual replay rounds, not a uniform or pooled median.
Retain every modeled byte even for pending starts. Reserve a caller
and three workers, configured stack and packet storage; report CPU
requirements separately from D064's endpoint byte-operation budgets.

Stop on divergent history, invented scheduling credit or unpaid
work. Even a relative gain cannot justify refinement if the necessary
rounds fail with service removed. Require a changed execution or
coordination dependency, not another thread parameter, to reopen.
