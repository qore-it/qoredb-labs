# Can another balanced cold code pay for both losses?

Supplement after the [triangle design](triad-protocol.md) and the
earlier [repair cut](repair-018.md#what-even-an-ideal-designer-cannot-do).
Before tuning packet sizes, relax the choice of code. Keep the same
live work, four complete metadata homes and joint loss of one serving
home and a separate cold zone. Retain any-two cold reconstruction.
Use even the cheapest mixed frame, no locator charge, no padding,
no hot query surcharge, ideal routing and free computation.

For a fixed balanced cold design let `a` be independent information at
each zone per original payload byte. Rebuild that entire amount from
other helpers. With `k` usable helpers, price at least
`max(a, k(1−a)/(k−1))` source bytes per original cold byte.
Alongside target writes, charge full readback of both replacements
and separately give it away. No overlap credit with the scheduled
audit. Compare `k = 2, 3`, first allowing `1/2 ≤ a ≤ 1`, then
requiring direct one-site availability after one loss (`a ≥ 7/12`).
Minimize joint shared traffic exactly at all corners; check the
adjacent capacity boundary. A floor under budget is not a schedule.

Show how much target readback could fit even at the best corner.
Do not remove it from the actual file protocol or describe a new
write as verified merely because the writer supplied the right bytes.
Exclude spare storage, data-dependent compression and other failure
topologies from this bound.

In the local probe, distinguish rechecking every retained byte when
the serving process moves from continuing to use the **same still
open and verified** storage roles. Require the exact original file
identities, mount permissions and selection, or requalify. Do not
renew lost handles by digest. Count full verification of the replaced
role. Test a missing winning record in the presence of an older value,
bad placement, changed bytes, and loss of the storage mount itself.
Stop if apparent savings require free verification or a shared point
of failure. This is not a new physical run.
