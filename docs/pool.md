# Rotated tier pools

Choose `--tier-pool POOL` **instead of** a single `--tier-dir` or a
background mirror. Each new external range gets three verified copies
before the server switches its route. The catalog records one logical
range. This does not replicate the catalog, active tail or branch-local
writes. Keep independent backups.

For four half-size pieces rather than three replicas, compare the
[coded alternative](coded-tier.md). Its directories must be separate.

## Provision and serve

Provision a dedicated real directory `POOL` outside `ROOT`, containing
eight existing real directories `slot-0` through `slot-7`. No symlinks.
Apply the [tier filesystem requirements](operator.md#external-history-tier)
to each location. Each range occupies one member in each of three
different pairs: `(0,1)`, `(2,3)`, `(4,5)`, `(6,7)`. Independently
verify actual device, power, network and administrative boundaries.
Distinct directories prove none of them. Confirm every intended mount
before starting or repairing. Never let a missing mount silently expose
a writable local directory. Use one trusted owner per pool and store.

After making a verified backup, choose the active or paused policy:

```text
qoredb serve ROOT --socket PATH --tier-pool POOL --partition-rows 16 --hot-rows 128 --tier-read frame
qoredb serve ROOT --socket PATH --tier-pool POOL --tier-paused --tier-read auto
```

The second example serves without transfers or durable proof builds.
`--tier-pool` replaces `--tier-dir` on ordinary store commands,
including `recover`, `import`, `audit` and `backup`. Use the same
binding on every invocation. Do not pass a single slot as the tier.
Pool mode is explicit: neither the path nor the policy is inferred
from the catalog. A pool cannot use `--mirror-dir` or `repair-tier`.

## Degraded operation

A bind tolerates absent directories affecting at most two pairs.
Start with `--tier-paused` in that case. At least one assigned copy
of each fully placed range survives those losses. The reader tries
only the assigned locations and verifies the expected object or
selected frame. A missing, wrong-length or checksum-invalid copy
can be bypassed. An unsafe entry, changed directory identity or
unexpected I/O error is not an ordinary miss. If no copy verifies,
reads fail closed. A disappearing directory is not served from its
retired descriptor. Reopen after replacing a directory. A failed
transfer can stop the server. Ordinary reads do not repair copies.
Success does not certify the other copies.

Use `{"op":"tier_pool"}` or offline `status ROOT --tier --tier-pool POOL`.
The report includes `store_id`, `head`, `external_through`,
`external_ranges`, `external_bytes` (one copy), `enabled`, `replicas`
and `available_mask` (bit `i` means a bound slot is present, not that
its contents are healthy). The following service counters start at
bind, excluding open-time checks. A fresh offline status has zero
counters:

* `verified_reads`, `read_attempts`, `missing`, `corrupt`, `failovers`
  describe completed lookups. A failover is one successful lookup
  after at least one rejection. `read_bytes` includes `rejected_bytes`
  from wrong digests. Missing and length-invalid files cost no body read.
* `created`, `reused`, `written_bytes`, `readback_bytes` count physical
  copies prepared for transfer. Staging may precede publication. `tier`
  and `tier_reads` still count logical movement and successful reads
  only. Snapshots of these counters are not jointly atomic.

## Seed, scrub or rebuild

Stop the server, verify an independent backup, and provision **all
eight** slots, including empty replacement directories. Choose one:

```text
qoredb repair-pool ROOT --tier-pool POOL --source-dir LEGACY --ranges 32
qoredb repair-pool ROOT --tier-pool POOL --ranges 32
qoredb repair-pool ROOT --tier-pool POOL --member 3 --ranges 32
```

1. To migrate an existing external history, supply the old verified
   single tier as `--source-dir` on every page. Keep it outside both
   other directories. This source is mandatory and read-only even on
   retry. The command never retires it. Do not switch the live binding
   until all pages finish, a full pool scrub succeeds without the
   source and a complete pool audit matches. After new transfers, the
   old directory alone may be incomplete.
2. Without a selector the command checks all three copies of every
   visited range. With a verified donor it recreates missing files or
   replaces damaged regular ones. This is the full redundancy check.
3. `--member 0..7` selects a single target. The command scans catalog
   entries but reads no object bodies for unrelated ranges. It checks
   the target first, fetching donors only if necessary. It never fixes
   the donor slots. Finish with a full scrub if other copies are suspect.

`--after` defaults to zero. Use `next` as the next `--after` until
null, preserving the store, binding and selector. `--ranges` limits
catalog ranges visited (1–256, default 32). A page selecting no files
can still advance. Retry an interrupted page; it is not a transaction
across files. `through` is progress, **not** a permanent health record.
The report includes `scanned_ranges`, `selected_ranges`, `selected_bytes`,
`source_read_bytes` and eight `members` rows. Each records `checked`,
`missing`, `damaged`, `created`, `repaired`, `read_bytes`,
`written_bytes` and separate `readback_bytes`. Include read-back in
the cost. No command reconstructs an object absent from all three
members without a verified source.

## Balancing donor reads

For a single member, the default `--donors first` uses placement order.
`--donors balanced` ranks the two assigned helpers by bytes already read.
The following example starts a repair, then shows the form of a
continuation. Substitute the returned `next` and all eight `donor_load`
values from the **same** page; stop at `next: null`.

```text
qoredb repair-pool ROOT --tier-pool POOL --member 3 --donors balanced --ranges 32
qoredb repair-pool ROOT --tier-pool POOL --member 3 --donors balanced --ranges 32 --after END --donor-load B0,B1,B2,B3,B4,B5,B6,B7
```

Use eight unsigned decimal 64-bit integers in slot order, without spaces.
Omission starts from zeros. The returned array adds all non-target reads
on this page, saturating at the maximum. This includes a rejected
same-length body. It excludes the target probe, writes and read-back.
Only balanced pages carry this field. Both donor flags require `--member`;
`--donor-load` additionally requires explicit `--donors balanced`.

The target is checked first. When it needs a new copy, compare prior
loads plus actual reads so far on this page. Ties follow placement order.
If the preferred copy fails verification, try the other assigned helper.
Lost load hints can change the choice, never the required digest or the
legal sources. This rule reduces some peaks but can increase others. It
does not change the placement or the verification cost of healthy copies.

See [placement and recovery costs](pool-benchmark.md) and the
[matched donor comparison](layout-benchmark.md).
