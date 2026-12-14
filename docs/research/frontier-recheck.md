# Frontier 029 — when the representative leaves

Freeze after the first term test, before adding another path. The
first recorded result checked 467 term lookups. Restricting source
access to the authorized selected versions required 329 exact scans,
119 with a nonempty answer. Reusing an older version might be legal
under another policy; do not assume that privilege.

Test the strongest simple alternative: once the candidate posting
set has a complete, verified commitment for the right scope, take
the **union** of visible versions from the fingerprint bucket. On
an unverified word, retokenize those authorized documents, not the
withdrawn source. Count actual term frequencies once per version,
not once per colliding posting. A selected document can contain
more than one colliding word. A complete empty candidate set is
then meaningful. An unchecked, missing or stale set is not.

Re-derive coverage from the authorized scope at build time, bind
its result, then remove an entry and recompute an internally
consistent *new* digest. Reject that candidate against the prior
coverage and require an exact scan. Check the same queries,
conjunctions, grants and exact scores as the first test. Charge
the existing verification probes plus 12 B per examined posting
and one guarded 4 KiB record per distinct candidate. Compare the
original scan, candidate-only verification and a deterministic
cheaper-of-the-two rule after reading the postings. Include the
posting cost before choosing. Do not infer a cache or CPU win.

Check the separate resource crossover for the favorable 2 PB
Array8, 200 small, public mix, fully indexed Side/Borrow, ideal
resident map, 25% helper. The first price left 73,250,279 B/s.
Price extra random probes against **both** the busiest donor and
pool. With one additional page per run across 128 runs, can this
case still serve 100 scoped searches/s? Do not extrapolate the
small query distribution or eight-bit collision rate to a tenant.
