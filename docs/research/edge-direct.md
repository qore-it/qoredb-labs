# Edge 023 follow-up — does the locator have to exist?

Freeze after the original comparison. Covers `2e4a7765c6538cc3f774518806b3e5dff878e6d93ce341393dd586ee666db3d6`,
physical `803adf7aa922f7196176dcedb9790774da397b9dc6dd705ea584f5ff3ab29b20`,
prices `66bbf9dec93c2e3ba3242194ef9966682bcca077115ed41e29d06417114a34b5`,
repair `0321e7bbfbfda0df260766605f930f74650b4636da3e22a86aeb1961b87267d9`.

With pooled stars, 512 B allocation, throttled repair, raw Log
replacement and one sealing pass, One-4608 covers all 48 when
the locator is resident but not at 25% misses. The observed per-view
locator was 64 bytes and the **already required** authorized temporal
entry was also 64 bytes. The address is arithmetic. The root is
derivable from the page's own path. Test shifting the commitment
boundary rather than predicting which locators to cache.

Keep every coded data byte fixed. Give every Bundle and singleton
ImageBundle a 64 B direct temporal entry: store routing fields,
including group, slot width and mask, plus a digest of these fields,
the grant context and group root. On a read use the fields only
to fetch a candidate. Recompute the root from the actual record;
check the entire binding against the independently selected entry
**before** returning anything. Reject a changed scope at release,
a wrong window, mixed-generation address or catalog, reordered
recipe, changed posting or altered proof. Do not infer the current
grant from the old record. A route containing arbitrary bridge bytes
does not acquire a free constant-sized description.

For all six families and all successful bundle widths, reopen and
compare every version and page with the independent byte output.
For One, also serve directly from degraded records during the 56
loss pairs. Exercise both a previously selected temporal entry
and a cold catalog page. The latter still needs a trusted anchor
and a paid fetch. It is **not** a one-read end-to-end claim.

Reprice the original One grid with the same Log, Tree, Image,
detachment, stripe fill, allocations and rewrite assumptions. In
the [price contract](edge-cost.md), remove the separate directory
record and 64 B lookup, not the 64 B temporal entry. For a conservative
alternative charge a complete guarded catalog packet per star,
even though the 576 catalog bytes are already paid, and round it
to a separate whole stripe when isolated. Keep the full commitment
check, temporary writes and creation reads. The cache sweep now
applies to the temporal entry itself. Derive its maximum miss rate
and the minimum resident footprint even for free optimal caching on
uniformly sampled, independently placed versions. No bulk writes
are reclassified and no authority or useful data credit changes.

Stop if the second fetch is still necessary with the authorized
entry in hand, the result is wrong, or paying the cost of that
entry breaks the budget. Distinguish the price of the warm path
from the full cold-miss obligation.
