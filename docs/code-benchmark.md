# Comparing four-group storage: `bench-code`

Can the same history survive loss of any two groups with fewer retained
bytes? Does a less expensive replacement write pay for the extra donor
reads? Compare the [triple pool](pool.md) and [coded tier](coded-tier.md)
on **the same compact objects**, not differently hashed payloads.
This is the digest placement control. To compare different slot
assignments with the same code, use [bench-placement](placement-benchmark.md).

Nushell and Bash, with trusted local release binaries:

```sh
target/release/qoredb-goals bench-code --bin target/release/qoredb --work ./code-cost --operations 96 --partition-rows 4 --payload-bytes 4096 --ranges 9 --json
```

Use fresh paths. `--operations` is per namespace (16–256, default 128),
`--payload-bytes` is 1–8192 (default 2048), `--partition-rows` is
1–operations (default 16), and `--ranges` is the number of catalog
entries per repair command (1–256, default 32). Optional `--tier-work`
supplies a separate new parent for both placements. The test renames
slot directories and **removes generated files** before each rebuild.
Neither an existing store nor a production pool is a valid argument.

## Controls

* Restore the same byte-checked seed twice. Use the
  [layout workload](layout-benchmark.md) with compact sealing and frame
  proofs in both arms. Interleave the same live writes and pinned seed
  reads. Compare cuts, receipts, decoded bytes, stored frames, range
  boundaries, proof charges, replay and audit. Charge preparation,
  foreground service, drain and close separately. The triple pass is
  first; these are not randomized latency gates.
* Independently check the full objects, their directories and envelopes,
  regenerate each compact frame and compute its canonical length.
  Generate all four pieces from the actual full bytes. Compare each
  file and its assigned slot, rejecting extra entries. Record filesystem
  allocation separately from body length. The unsealed tail is in the
  replay but not in external expansion ratios.
* Serve healthy, then with each of six pairs of groups absent. Check
  every external position in reverse order, every charged logical span
  and the physical coded reads through each slot. Verify an exact
  retry, feed and audit at each reopen. Repeat healthy after repair.
* Rebuild every group with every **other** group withheld: 12 ordered
  cases per layout. Empty the target. For triples the withheld slots
  are empty directories, since recovery requires all eight; use the
  balanced selector with carried loads on two member walks. For coding
  remove the withheld directories and make one group walk. Predict all
  helper choices and compare all member charges on every page. Verify
  complete inventories after each case. Recovery time includes command
  startup, walking, writes and syncs, not the independent verification.
  `source_to_target` is the route-derived matrix checked against the
  page totals, not observed network traffic.

Under `--work`, `report.json` carries the input fingerprint, binary
digest, both live runs, read passes, recovery pages and the comparison.
Failure withholds the comparison. A passing result means checked
correctness, not that the code was preferable.

## Planning model

Let L be external application payload bytes; B the single-copy object
length including directories; F the original hot envelope bytes; H
the sum of `ceil(object length / 2)`; M the sum of `116 + 36 × width`
for each locator and proof. Retention R is 3B or 4H. Price the same
offered rates in both arms, with no audit sharing:

* 100 MB/s growth times `(2F + 2B + 2R + M) / L` for hot write and
  read, range write and transfer read, publication, read-back and one
  proof/catalog write. Charge 64 MB/s scan times `(B + M) / L` for
  triples or `(2H + M) / L` for coding.
* 200 MB/s point demand times `(measured physical span reads + sum of
  width × record length) / L`. Assume one complete proof-record touch
  per point, not a free resident directory.
* Scale by logical payload to 2, 10 and 50 decimal PB. Audit R + M
  every 30 days. Replace the worst group within seven days. Charge
  survivor reads, M per metadata walk, writes and read-back. Charge
  the maximum individual donor→target flow and report the busiest
  source separately. These are necessary rate screens, not a schedule.

Compare **4 GB/s per PB** shared with the same budget plus **2 GB/s
per PB** dedicated exclusively to replacement writes and read-back.
The split buys additional capacity. Also price the same 6 GB/s per
PB as one fungible budget. Test full and reduced link limits of 800
and 200 MB/s per PB on every donor→target edge. Four surviving slots
can reach two replacement slots over at most eight such edges. Even
perfect balance needs at least the aggregate donor rate divided by
eight. This is not a test of just one throttled link.

Offered foreground rates stay fixed. No credit for invisible slack,
same-host bandwidth independence, code CPU, machine failure isolation
or catalog replication. Real devices, indexes, hot repair, retries,
further losses and cross-site decisions need separate evidence. See
[the observations](verification.md#coded-tier-and-replacement-channels--2026-12-15).
