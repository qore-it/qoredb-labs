# Splice 022 — lifetime price contract

Freeze the following accounting correction before rerunning the
[study](splice-protocol.md). Reject the pilot: it compared reads and
writes **separately**, priced one edit regardless of the calendar,
applied a saving to small bodies, and modeled denial instead of
detaching live children. None of its pass counts are evidence.

Use [Topology 019](topology-protocol.md)'s unchanged bill. Recompute
and match the original raw and Blend Array8 uniform samples before
changing anything. Price the exact **48 State IDs**, both helper
speeds and both PB sizes. No audit credit. The shared ceiling applies
to **reads + writes**. Preserve source, target, link and ingress
limits, the 20% reserve and all time horizons.

## One immutable star

Let `N=100000`, `T=64(2·ceil(N/page)−1)`, `H=96+12·edits`,
`C=H+literals`, `A=64·new_nodes`, `s` the number of direct children.
Index and command bytes are not compressed. A complete version's
payload price `V` is 100,000 raw or the 62,500 Blend sensitivity,
except that **Fresh always costs raw**. Denominator: `s+1` versions,
including the original pin; Fresh is an independent version with
denominator one and no prior pin.

| Authority | Base | Child | Full child reconstruction before verification |
|---|---:|---:|---:|
| Log | V + T | C | original body and command |
| Tree | V + T | C + A | referenced base bytes and new records |
| Image | V + T | V + H + T | standalone body |

The Tree pays for intent as well as direct descriptors. Give Log the
same derived hot index. All Fresh bodies cost `N+T+H`. Protect Image
with the command while installing. Never claim the image is already
present. For a parent-only retirement with independent child grants,
require a complete independent image for **every** still dependent
child before releasing the parent, at both owners. Charge the old
base **and** all replacements at the switch; take no erasure credit.
Count the full logical reconstruction read for each and its output
write. No rewrite on an already independent child. A domain-wide
withdrawal instead denies all affected roots and cannot authorize
detachment. Neither accounting entry certifies deletion.

## Frame, lookup and replacement

The frame has `m = 1, 5 or 9` bulk jobs, so the sustained sensitivity
is `100m` edits/s. Keep reservation, small payload, metadata, useful
rate denominator and the prior day of raw hot bodies. Report:

1. **Primary:** no savings. Price at least the prior physical payload
   for every version **plus** all new persistent metadata. For Fresh,
   retain the raw floor even under Blend.
2. **Substitution:** replace only the `m` cold bulk bodies in a
   frame with `ceil(m·star/versions)` bytes. A larger representation
   can cost more. Recompute all archive, balance, audit, repair and
   replacement terms at the new size in both arms. The star steady
   ratio is hypothetical, not a claim that all offers are eligible.
3. **Oracle vs dependent read:** keep the original one-packet query
   term as the favorable oracle. For independent reads of the edited
   window `[4096,8192)` in distinct versions, authenticate every
   intersecting leaf. Under Shift use `[4095,8191)` for the shared
   base; for aligned Block the entire window is literal. Image and
   Fresh read an independent page tree. Round data to actual 4 KiB
   packet boundaries. Charge a separate packed metadata stream for
   the command/descriptors and window siblings (48 B per summary,
   4 B per opened leaf); in the independent representation charge
   the header and siblings. No cross-query metadata reuse. Each
   packet beyond the first adds the original uniform read rate
   (457,812,500 B/s), with one sixth on a helper. This is a specified
   lookup stress, not a minimum or an average across all offsets.

For each edit add three proof reads plus the old tree construction
read and directory write at all three sites amortized over `s`
children (none for Fresh). Add two writes of the command and new
hot nodes. For Image and for detachment, add at each owner a full
body read and a full output with index. Fresh instead builds a
complete new directory. Price the extra per-owner index and command
metadata for one day, four hot copies, 30-day audit and one hot
replacement in seven days, with continued conversion, transfer,
repair, and target writes. Include the busiest owner's reads/writes.
Do not overwrite the actual historical price with a favorable model.
Report retained bytes, transient installation, full reconstruction
and cold repair service, not a currency or energy estimate.

The [producer](../../crates/goals/src/bin/splice-cost.rs) binds
`mix.json`, `ledger.ndjson` and this note. Each group reports four
48-bit masks in order Primary, Substitution, Primary oracle,
Substitution oracle. Bit `i` is original calendar `4i+2`. Never
join two different cases or add alternative representations together.
