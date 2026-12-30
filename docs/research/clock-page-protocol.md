# Does one additional page resolve a deep temporal key?

R4 with R2/R3. [Common comparison](second-growth-protocol.md).
The [one-shot floor](page-colours.md) does not cover an adaptive
lookup. Change that condition. Put exact recorded/effective clocks
in a separately addressed 512 B navigation page in recording order.
Use the page to choose one six-entry selector page, and then the
body if allowed. Compare a scan, a paid resident clock vector and
[D054's](column-order.md) complete versus partial cuts. A supplied
history base is not permission to use a free per-version map.

* Implement actual bounded page access in a synthetic model. Include
  sparse global transaction positions, distinct signed effective
  times, ties, late correction, tombstone, restore, sibling divergence
  and an old fork. Check pins inside the history, event-time bounds,
  latest and absence against an independent scan. Reopen or move the
  pages; check missing, corrupted and stale navigation and selector
  pages, denied/revoked access and a later append. Page through a
  bounded recorded range at a pin, with a gap control.
* Count exact header, navigation, selector and resident bytes separately;
  never use the scan oracle at lookup. Include depth 24, the first
  overflow of one navigation page and a deep case of at least 384.
  Price any multi-page fallback or explicit refusal. Show what
  changes under dense versus sparse recorded IDs. Distinguish cheap
  ordinal addressing from knowing the winning rank in advance.
* At 2 and 10 PB compute at least the additional direct and degraded
  read demand for 200,000 successful lookups/s and retained auxiliary
  storage for `901 F` versions. Give the adaptive read the best
  compatible placement. Don't assume all probes reconstruct at once.
  Price installation, audit, repair or give a rigorous exclusion before
  omitted work. Keep the prior one-page floor as a control.

Prediction: a navigation page can buy back resident space on modest
keys, but even one more direct sector almost consumes the P-loss
margin. Stop on false absence, unbounded traversal, unpriced lookup
or no joint margin. Repeated clocks are not the general case.
