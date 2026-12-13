# Prefix 020 — flush or fill at a tied release?

Freeze after the [striped study](prefix-stripes.md). The stripe
result SHA-256 is `66072ed13e2e9e602a35b0bb04756fac452d2731ea8032f70234b6674ed916c2`,
its reverse check is `50b90dcaf5c3907d6f44a6dbf37396705c1d4edf03d01565798ed102fa77a359`.
This is a diagnostic of a particular loss, not an independent
workload qualification. Keep all earlier failures.

At eight data paths, offline Pipeline covered all 48 original State
calendars. Greedy missed two. Lead missed **four**, including two
regressions. In calendar 190 the bulk worker price can be no more
than 13,896 ns, much tighter than the one-burst bound. Why?

Let `B` include reserve. By the **second** small deadline (1,892 µs)
there are 360 small decisions plus one bulk predecessor. If `B>12 µs`
there is only time for 46 publication steps of 40 µs. A wave before
the bulk would leave at least 356 small requests after the bulk and
require 47 steps including that first one. So the bulk must go first.
Through the second wave at least eight small requests must have
closed: no more than 44 waves of eight remain. The fifth through
eighth require 14,630 ns after bulk close. If fewer than four small
requests accompany the bulk, at least 23 more waves are required by
the first deadline. Thus `B+24×40000+14630 ≤ 992000`. If four do
accompany it, covering the first deadline with only 22 more waves
requires the next eight to start after bulk close. Now
`B+14630+29260+46×40000 ≤ 1892000` from the second deadline.
Taking a 23rd wave after the bulk by the first deadline cannot help.
The larger upper bound is **17,370 ns** after reserve. A schedule
attains it. The in-memory CPU comparison still reports the original
25,600 ns screen, **and** the binding 13,896 ns one.

Run one ablation **Fill**. Start with a solitary first bulk if ready
at zero as in Lead, but retain the original greedy treatment of a
tie: consider newly released heads before flushing. No other change,
no waiting on unseen requests. Test all four widths on the same two
sets, releasing the same certificates. Reject universal replacement
on any loss. Do not fit a timer. There is no earlier external client
input. Compare **only** server-owned Pipeline.

As a sensitivity check at width eight, postpone the availability of
each bulk body by an extra 1,000 ns without changing reservations,
worker prices, deadlines or any small job. Test offline feasibility
and Fill. A fitted primary schedule has only 905 ns of slack on the
critical first deadline. Also check a single bulk-only case:
nine bulk jobs ready at zero, 160 ns of serial work each, width eight,
deadline 82,000 ns including reserve but net of reply; no small jobs.
Keep the same 32 µs step and sufficient pending bytes. The outcome
must follow the actual service calculation, not a preferred rule.
This ablation cannot cure the client or storage lower bounds.
