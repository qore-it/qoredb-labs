# Selvedge: what does a shared exact diversion really cost?

Labs `78fcea9f`. [Apron](apron.md)'s 512 B private writes miss
the 2 PB gate by 72.93 MB/s; its resident fully pooled grant leaves
70.17 MB/s. [Needle](needle-protocol.md) changes the unit of work,
not the strong-mode decision or the immutable 96 B ordered answer.
Test whether putting unrelated misses together can actually cross
the gate after pricing [Twine](twine-protocol.md) and [Loom](loom-protocol.md).

* Preserve [Apron's tariffs](apron-tiers.md) for 2 and 10 PB,
  100 MB/s useful growth, 180,100 fresh checks/s, 200,000 historical
  points/s, clock, 3× ranges, one missing home and two missing
  storage sites, immutable outcomes, checks, readback, movement,
  repair, audit and reserve. Reproduce existing controls. Use a
  fixed placement through the five loss classes before minimizing.
  Include both a direct and an exposed one-sector lookup, and
  the cost of reading an additional sector. Preserve alternative
  position/equality and duplicate-boundary prices as controls.
* Test Loom's common histories at both ordinal widths (6/8 B),
  comparing full sequential packing, per-arena rounding and whole
  local folds. Compare exempt, predicate-only and explicit route
  costs, recovery after cache loss, repeated growth, extra checks
  for fresh inputs, proof, peak workspace, paid hit and reverse
  probes. State which obligations are waived. Verify a neighbouring
  threshold. Do not add unrelated stress maxima.
* Split a named placement into the two online profiles and reconcile
  with the original ledger. Count stock, parallel requests, read
  and write bytes, remote payload and replacement. Include 512 B
  and 4 KiB transfer assumptions, with NVMe disposable, protected
  hot decisions and membership on EBS or local SSD and sealed
  history on S3 or RustFS. No provider operation or implied SLA.

Prediction: removing scattered changes is valuable only if local
authority, reload and renewal can be paid too. Stop tuning if the
optimistic service fails. Expose the first next constraint and the
assumption needed to move it. No training without oracle headroom.
Emit `QOREDB_SELVEDGE` with schema, protocol SHA-256, synthetic true,
hardware_timing, promotion, qualification_evidence and
deployment_authorized false; require debug/release identity.
