# Weave space — which old time becomes important again?

`qoredb-goals weave-space --plan FILE [--json]` returns a minimum
subset of event coordinates that identifies the winning **physical
band** at every recorded cut and inclusive event bound. It also
reports when each coordinate first becomes necessary. Use one plan
per key and visible path. The [two-band solver](select-space.md)
minimizes segments of a threshold function instead, and permits
local absence probes. Neither solver grants access or verifies a
history.

## Example: a correction costs more than its own key

```json
{
  "schema":"qoredb-goals/weave-space/v1",
  "task":{"task":"example","failure_family":"late-restore"},
  "clocks":[10,20,15,20],
  "band":2,
  "budget":4
}
```

One-based positions 1 and 2 live in band A; 3 and 4 in B.

| Cut | Newly required positions | Effective routing after this append |
|---:|---|---|
| 1 | 1 | A from 10 |
| 2 | none | Still A from 10. The local descriptor at 20 picks slot 2. |
| 3 | 3 and **2** | A from 10, B from 15, A again from 20 |
| 4 | 4 | A from 10, B from 15, including at 20 where 4 wins the tie |

Keeping just the points that were needed when first appended would
send `(cut=3, bound=20)` to B. The correct answer is position 2 in A.
The new index needs an **old** timestamp, not another version,
payload or commit. Copying the old point with recorded position 3
would change its eligibility and identity.

`clocks` contains 1…65,535 signed 64-bit event times in recorded order.
`band` is the uniform group size from 1…65,535; the last group may be
short. `budget` counts retained coordinates, not bytes. Use ordinary
task and failure-family tokens. Exit 0 means the bound fits, 3 means
it does not, 1 means invalid input. Both valid outcomes include all
`marks` in discovery order with `introduced_at`, original `position`
and `time`, sorted `positions`, `restored` count and the digest of
the exact plan bytes. The result is planning evidence only.

## Why at most two insertions suffice

For a cut c and bound x, take the maximum `(time,position)` with
time ≤ x and position ≤ c. Include deletion facts. The subset must
return the same band or the same explicit absence, **not** merely a
possible location for a negative. Use that band's complete visible
positions for the exact answer. A query that needs the exact slot
in advance cannot discard any position in this representation:
position p wins at its own time and cut p.

Maintain the latest position at each time in the complete prefix
and in the routing subset. Insert position p with time t. Let s
be the least strictly greater event time already present, if any.
The new full winner can change only on `[t,s)` (unbounded if
there is no s). Throughout this interval the old band is constant.

1. If it already matches, change nothing in the subset. Otherwise
   mark p. A mark at an existing t wins the tie by recorded order.
2. At s, if the subset now chooses the wrong band, mark the old
   winning position at s. This restores the old function until
   the next retained event, after which the new marks have no effect.

Adding the old point back cannot damage a previous cut. Before its
recorded position it is invisible. At each previous cut where it is
visible it is the actual winner at s: it was the last occurrence at
s before this append. The prior subset already gave that band at s.
Adding that same band at s leaves the answer there and up to the
next visible retained point unchanged. This includes ties and signed
extremes; the [implementation](../../crates/goals/src/weave_space.rs)
does not add one to a timestamp.

## Why no smaller subset works

If an append changes the band at its own time, that new point is
mandatory: it is the only position newly visible between the two
cuts. When step 2 is needed, the full function at cut p changes
band exactly at s. Any subset must have a coordinate at s of that
restored band. No such mark exists yet or the append at t could not
have displaced it. Obligations charge distinct `(band,time)` pairs:
an append changes the band at t only on its first occurrence there
in that band, and a restoration never repeats an existing pair.
This lower bound matches the construction. Different representatives
of an equivalent pair need not be unique.

Two ordered maps give O(n log n) construction and O(n) space. The
bound on **logical insertions** does not bound physical writes:
finding s requires information about clocks that the subset omitted.
An ordered builder, a replay scan or another paid source is necessary.
For example, `[10,20]` and `[10,30]` in a single band give exactly the
same one-mark routing table. Appending 15 in the next band requires
different restorations. At bound 25 the first history returns A and
the second B. This is indistinguishability of the **routing table**,
not of the full committed histories or their cryptographic roots.
The [growth experiment](weave-025.md) counts this dependency.

With increasing times the subset is one point per band. With two
or more equal full bands, interleave their times in slot-major order.
At the final cut every timestamp starts a different band, so **all**
positions are necessary. For m such coordinates drawn in increasing
order from U integer times, even an unrestricted resident router
that must decide the band or absence before accessing data needs
at least `log₂ binomial(U,m)` bits to distinguish these routings.
This is an information bound on that family and all time-dependent
side information combined. It does not imply linear probe traffic,
an incompressible payload or a lower bound on an alternative grouping.
