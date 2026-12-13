# Prefix space: price the wait for an observable result

`qoredb-goals prefix-space --plan FILE --json` tests an ordered
two-stream workload against one preparation worker and one
publication resource. The caller specifies which inputs are
available to the server and which cannot exist until the client
observes its predecessor. The solver returns a maximum integer
publication price and a witness at a proposed price, or explicit
infeasibility. It does **not** decide whether a given application
can move an operation to the server.

## Why the earliest finish is not enough

Save the following as `plan.json`. Times are integer nanoseconds,
chosen to make the example small.

```json
{
  "schema":"qoredb-goals/prefix-space/v1",
  "mode":"Client", "reply_ns":8, "turn_ns":0, "mixed_stride":2,
  "calendar":{
    "schema":"qoredb-goals/envelope/v1",
    "task":{"task":"toy","failure_family":"client"},
    "frame_ns":20,"probe_ns":4,"hold_bytes":3,"width":2,"reserve_percent":0,
    "lanes":[
      [
        {"at_ns":0,"ready_ns":0,"by_ns":9,"serial_ns":1,"held_bytes":1,"after_other":0,"hot":true},
        {"at_ns":0,"ready_ns":0,"by_ns":18,"serial_ns":1,"held_bytes":1,"after_other":0,"hot":true}
      ],
      [
        {"at_ns":0,"ready_ns":0,"by_ns":9,"serial_ns":2,"held_bytes":1,"after_other":0,"hot":false}
      ]
    ]
  }
}
```

```sh
target/release/qoredb-goals prefix-space --plan plan.json
```

Call the two lane-zero jobs X and Y, and the other job B. At the
probe, X and B can finish together at seven. Y cannot start before
15 and finishes at 20, too late. Instead, close X at five, prepare
B during that publication, and close B at nine. Y can now start at
13 and finish at **18**. Both routes close the same two prefixes.
Keeping just the earlier finish would lose the only solution at
four. The first reply clock matters independently.

## Contract

* Use the [envelope](envelope.md) units, arrival, hold and plan limits.
  Each stream is FIFO. `at_ns` reserves demand, including its memory;
  the usable input can arrive later. Do not move a deadline when an
  input is missing. `by_ns` is the final **publication** deadline;
  subtract any required post-publication work when preparing the plan.
* Only lane zero may have `hot:true` or a cross-lane gate. Its
  `after_other` is zero or one: the first lane-one position must be
  **final** before the gated job starts. It cannot be in the same
  wave. A hot job's predecessor is the last hot job in lane zero,
  not the previous position of either kind. Only use this model
  when these edges and FIFO order capture all dependencies.
* Price every worker job separately as
  `ceil(serial_ns × 100 / (100−reserve_percent))`. Apply the same
  rule separately to the fixed step. The original envelope instead
  rounds the sum once; they agree for the Mix calendars. `reply_ns`
  and `turn_ns` are unscaled elapsed delays, each at most 10¹² ns;
  `mixed_stride` is a positive integer. An external dependency gates
  the **start of preparation**, not just the reply.
* In `Cut` and `Fold` wait for the entire wave to be ready and for
  the previous close. `Cut` permits only one hot job; `Fold` permits
  known updates in order. `Stream` prepares jobs as they become
  available after the previous close. `Free` is the same late-release
  bound with zero preparation cost and known inputs.
* `Pipeline` permits one unvoted private successor starting at the
  previous publication **start**. `Solo` has that opportunity but
  only one position per wave. In `Public`, a new hot job needs the
  previous hot close. `Client` additionally waits for `reply_ns`;
  `Turn` waits for that plus `turn_ns`. `Mixed` applies the latter
  gate only to positive hot ordinals divisible by `mixed_stride`
  (zero-based). Other hot operations are complete server programs.
* No member is final before its whole wave closes. At most eight
  positions per wave. No subsequent publication can overlap this
  one. Discardable work must never be an externally relied-on result
  or an additional uncertain vote. The model assumes private material
  fits the offered debit. Account for any extra copies separately.

`maximum` and `probe` carry schedules. `maximum:null` means not even
zero fixed delay fits. `probe:null` alone can mean simply too expensive.
`waves[].order` lists `s` for lane zero and `b` for lane one;
`prepared_ns`, `publish_ns` and `end_ns` are the worker finish,
publication start and final close. `private_positions` is the largest
number of jobs started before the prior close in any one wave.
`overlap_ns` counts busy worker time hidden by the preceding publication,
not idle time. `peak_bytes` uses credits before simultaneous offers.
Exit 0 means the probe fits, 3 means a completed miss, 1 an invalid
input or an explicit search limit. The digest covers the exact plan
bytes. Neither a witness nor an exit code is qualification evidence.

## Algorithm and limits

The [forward search](../../crates/goals/src/prefix_space/forward.rs)
keeps nondominated triples at every pair of closed counts: previous
close, readiness inherited from the last hot position, and first
bulk close. Earlier or equal on **all three** dominates because
one can always wait. Forget a clock only when no future job needs
it or the next buffer cannot start that early anyway. For each wave
a second small grid minimizes finish over legal FIFO interleavings
by trying either possible last job. Pending bytes impose the same
extra completion deadline as in `envelope`.

Reducing the fixed delay cannot hurt: for a fixed order both the
prior publication start and end are no later, so the same subsequent
preparation remains possible. Binary search the boundary and rebuild
the route. The algorithm stops with an error rather than approximating
if a frontier exceeds 2,048 labels or one pass visits over a million
labels. State cost is workload dependent. This is a planning tool,
not a suggested algorithm for a production transaction worker.

The [reverse checker](../../crates/goals/src/bin/prefix-audit/reverse.rs)
propagates latest tolerable predecessor clocks from the end under
the **frozen study** contract. [Small exhaustive tests](../../crates/goals/tests/prefix_space.rs)
enumerate wave partitions, legal orderings and idle time. See
[Prefix 020](prefix-020.md) for the actual results and the difference
between a feasible offline schedule and implementable release control.
