# Reusing a rank must not reuse an attempt

After the [two-cell test](anchor-rank-protocol.md) with unique attempt
names, challenge the **source** of those names. Drop the constructor
after a durable private cell but before its descriptor or any vote.
Remove one site. Read the surviving sealed frontier; do not scan the
old draft space or recover a saved allocation counter.

Try first a deliberately unsafe allocator: one plus the last
**selected** attempt. Have the new proposal touch a different bucket
at the same height. Test whether an old cell can pass its descriptor
and expose a change that was never selected. Repeat with a disjoint,
externally fenced namespace for every new writer. Cross every
surviving pair and either holder of the unfinished reservation.
After the first new complete draft check the old cut, not permission
to serve the undecided tail. After both installations and an explicit
selection compare both buckets to the intended history.

Refuse stale reservations on the safe path. Stop on any false
exposure there. Count a fresh namespace, its exhaustion, and any
extra protection for allocation as obligations; a test-provided
epoch is not evidence of a durable allocator. Contrast a torn shadow
with silent rollback to an older, valid empty cell. Check the first
distinct-key overflow of a real bucket separately from repeated
updates to the same colliding key. Never trim a key to make room.
