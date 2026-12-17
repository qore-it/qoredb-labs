# Physical failure domains: `bench-domains` and `verify-domains`

How much does a wider code save **after reading the same history**?
This experiment keeps one grouped QoreDB catalog, its original
transaction and frame boundaries, and the same two unavailable
groups. It builds real 4/2, 5/3 and 6/4 files, not just new prices
for the existing files. `n/k` means n groups, any k required.
The default operator and production formats do not change.

## Run it

Use only trusted binaries and closed, disposable **generated**
`bench-extent` work directories. This test writes private catalog
copies, damages files, removes entire groups and retains all results.
Never supply production data. Use a new work path with an existing
parent, separate from the input and its tier. These commands work in
Nushell and Bash from the project environment:

```sh
cargo build --release --locked -p qoredb-cli --bin qoredb -p qoredb-goals --bin qoredb-goals
cargo build --release --locked -p qoredb-cli --features domain-trial --bin qoredb-domains
target/release/qoredb-goals bench-extent --bin target/release/qoredb --work ./extent-input --profile periodic --rounds 64 --small-bytes 512 --extent-ranges 32 --batch 2 --lanes 2 --ranges 32
target/release/qoredb-goals bench-domains --bin target/release/qoredb-domains --trial ./extent-input --work ./physical
target/release/qoredb-goals verify-domains --bin target/release/qoredb-domains --trial ./extent-input --work ./physical
```

Reuse a completed input instead of regenerating it when comparing
builds. If the first benchmark used `--tier-work DIR`, supply
`--tier-input DIR` to both domain commands. The verifier never
obtains executable or tier paths from the report. `--order reverse`
on the benchmark reverses layout construction, loss order and which
mixed arm starts first. Use `--json` for machine-readable output.
Keep all three media directories, input files and original binary
for verification. File allocation is checked on the original
filesystem; copying a run can change it.

## What gets checked

1. Recreate the requests from the size sequence and revision profile.
   Match the request digest, the logical payload excluding six hot
   transactions and the independent individual-file and grouped
   inventories. Rebuild the placement horizon. Never query the
   operator to learn the expected slots.
2. Copy the closed catalog and verified source media. Build each
   layout into a fresh directory with the feature-gated operator.
   Independently regenerate every role, file, digest, link and
   [catalog-bound seal](architecture.md#d037--measure-wider-codes-without-changing-the-authority).
   The 4/2 files must also match the original `.qex` files byte for
   byte. Check padding and parity, reject missing, unexpected,
   linked or aliased files and use rotating decoding bases.
3. Pin every external transaction at its own position. Check the
   exact version digest, rounded shard spans and per-slot byte
   charges, including one-hop references. Check the entire ordered
   feed and logical audit through the hot tail. Repeat with every
   pair of group directories absent: 6, 10 and 15 combinations.
4. Corrupt the first systematic piece. With one group withheld,
   require a rejected basis and the original answers from another
   basis. With another group absent require a refusal, not a read
   from the original tier. Repair and recheck all files. Also reject
   altered seals, split repair boundaries and three missing groups.
5. For each of 12, 20 and 30 **ordered** target/withheld combinations,
   empty the target and take the other group offline. Require exactly
   k donors per range, one target write and complete read-back.
   Check the directed matrix and the actual inventory after rebuilding.
   Restore the withheld group and authenticate it with k−1 helpers.
6. For the same losses, run 16 durable appends and their exact retries
   on private catalogs, once with concurrent repair and once without.
   Interleave historical reads, verify the earlier cut, close the store,
   reopen, retry and check every point and the grown feed and audit.
   Count overlap from the recorded call intervals, not thread presence.
   This is a short local contention experiment, not sustained ingest.
7. End one command after a whole extent. Test both the next legal
   continuation (if any) and a new pass starting from zero. The
   latter must revalidate already installed files without rewriting
   them. The separate engine crash tests abort at repair staging,
   rename and directory sync under both recovery modes.

`report.json` (`qoredb-goals/bench-domains/v1`) retains per-arm
evidence, command timings, Linux process CPU ticks and peak RSS
in KiB. Point p95 covers the pin and point call, not result hashing.
The build reports the largest coded unit, not the entire process
memory requirement. `allocated_bytes` counts the slot files only;
the seal, catalog, map and coexisting input copy are separate.
Map bytes estimate the in-memory index and its backing allocations,
not allocator overhead. Every process boundary costs a real open.
Commands are bounded by 120 seconds each and 15 minutes per study.
A failed study withholds the comparison.

`verify-domains` is read-only and **does not launch the operator**.
It checks the supplied executable digest, trial and initial catalog
identities, final media, generated answers, pair coverage, charges,
intervals, admission controls and calculated prices. It also shows
an optimistic restart price. These checks do not attest to elapsed
times, authenticate a reporter, or reproduce past transient faults.

## Interpreting the prices

Let H be the sum of `ceil(range_bytes / k)` rounded separately for
each range. Replacement reads kH, writes H and reads back H: nH
in total. A healthy return costs kH. Preserve the measured point
spans, one 408-byte proof and one marker visit per query, and hold
the baseline growth, scan and independent audit replay prices.
Preserve the established per-sweep header and marker assumptions;
the proof pass is already in that sweep, not another charge.
Each prototype open adds a **separate full record walk**, the seal
and measured first/last fragment reads, plus the control's marker
and boundary-proof visits. Include a fresh bind for handback.

Use the larger of the replacement and return phase rates with their
respective deadlines, plus foreground and independent audit replay.
Normalize by actual external payload. Require 20% headroom on both
the shared and busiest direct link. The interrupted shared bill
adds the measured repeat work and another cold bind. The optimistic
case adds only a second bind, granting a perfect continuation for
free. Neither is permission to reuse verification after a crash.
Worker counts extrapolate the slowest measured single-pass repair
and open on this sample; they do not establish linear scaling.

The **same-cost control** spends the price of n groups on the
established 4/2 implementation instead. It uses the verified
`bench-extent` rescheduled price, **not** the experimental 4/2
replay price. Assume equal group prices and linear purchasable
capacity on both channels: multiply budgets by n/4. There is no
claim those prices are available. The quarter-link case limits the
busiest direct helper to 25% of provision before the same reserve.
Network rates, slow helpers and independent sites are **modeled**,
not measured on a network. Collapsing the wider layouts onto four
real sites can leave only two symbols after two site losses.

See [the physical results](verification.md#physical-failure-domains--2026-12-16)
and the [earlier fixed-cost model](extent-benchmark.md#compare-failure-domains).

## Bounded recovery

`bench-renew` starts with the **same** extent input and a completed
`bench-domains` directory. It independently verifies that result before
creating work. It copies the closed catalog and slot files into a new
private directory, never repairs the supplied files, and requires both
the ordinary operator and the separate trial operator. With the builds
and paths above, these commands work in Nushell and Bash:

```sh
target/release/qoredb-goals bench-renew --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --work ./renewal
target/release/qoredb-goals verify-renew --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --work ./renewal
```

If the base was produced by another build, add `--base-bin PATH` to
both commands. Supply the original trusted binary, not a path from
the report. For an external input tier use `--tier-input DIR` as
above. Keep the base, trial, renewal outputs and binaries. `--json`
returns the full study or a read-only verification receipt. A failed
study has no comparison. The same process and study deadlines apply.

### What an interruption means

The [indexed binding](architecture.md#d039--bind-recovery-routes-without-inheriting-verification)
certifies every assigned file before publishing a generation. The
verifier independently regenerates the original packed prefix, placement
loads, extent IDs, expected files, compact records, Merkle tree and
generation using the reported nonce. It checks the full cold answers,
sparse slot charges, boundary reads and directory traffic. Wider layouts
must pay for anchors as well as requested frames. The four-group read
path must do **zero** additional point-route lookups.

For each ordered loss, withhold one group and empty the other. Exercise
an uninterrupted repair, then repeat the loss and stop a new process
after the first complete extent. Start another process at that endpoint.
It must reconstruct the suffix, recheck the target prefix and restore
the original inventory. Verify the returned group separately. Also:

* Probe every unordered outage, including the empty target. Recompute
  donor matrices, writes, read-back and which slots the first and last
  cold objects can use before and after the first repair page.
* Run ordinary `repair-code` on the four-group files, first for one
  extent and then from zero. Reconstruct every member charge, including
  the single helper used for an intact target. The direct-link projection
  considers all target and withheld pairs, not only this measured pair.
* On each layout compare a from-zero restart with a verified continuation
  while appending and retrying 16 writes. Alternate which starts first
  by layout and the base order. Verify the grown feed after reopening.
* Require refusals for stale or duplicate enrollment, incorrect revocation,
  split boundaries, absent or changed earlier files and revoked roots.
  Check that refusal did not silently repair the changed file. Complete
  a fresh repair, recheck the final media and retire each private generation.

The experimental operator also accepts `enroll CATALOG MEDIA GROUPS`
and `indexed-{probe,repair,resume,return,mixed}` with the same three
arguments followed by the generation, then the action arguments shown
in `qoredb-domains --help`. `generation CATALOG` resolves an interrupted
enrollment. `revoke CATALOG GENERATION` needs exclusive catalog access.
A repair page alone is not a completion receipt. `indexed-resume`
requires a positive extent endpoint; zero means use `indexed-repair`
from the beginning instead. Use disposable generated copies only.

### Reading a renewal report

`qoredb-goals/bench-renew/v1` retains matched evidence for each layout.
`verify-renew` replays both reports and checks the final slot inventory,
including allocation. It does not launch either operator, take credit for
an absent group, inspect retired tables or attest elapsed time. The
nonce makes the generation reproducible, not the reporter trustworthy.

Let B be the prototype cold bill minus the full proof walk, plus the
173-byte root and the charged boundary routes. Let R and W be total
route and witness values, r and w their first-extent values, and h
the first extent's bytes for a single group. With E extents, each
route costs `132 + 5*range_count + 32*ceil(log2 E)` bytes. Each witness
costs `40 + 32*occupied_slots`. Keep the original per-sweep catalog
bill C. Price an additional turn as `T = 57 + 2*marker_bytes`.

| Schedule | Sample bytes in the replacement window |
|---|---|
| Indexed uninterrupted | `N = nH + C + B + R` |
| Indexed verified continuation | `N + B + h + r + w`, plus T if a suffix remains |
| Indexed from zero | `N + B + (k+1)h + first_proofs + r + T` |
| Terminal interruption | `N + B + H + R + W` |
| Ordinary from zero | original control repair plus a second ordinary open, `2h + first_proofs + T` using **four-group** h |

The terminal row is a sensitivity unless the first extent is also the
last. Indexed handback costs `kH + C + B + R`. For repeated donor reads
add the prefix traffic to the **same directed links** before taking the
maximum. A healthy target-only recheck adds no helper traffic. Sparse
indirection is charged at the specified point payload rate. Keep the
prior growth, scan and independent audit replay rates and use the larger
of the two recovery phase rates as above. `fits_slow_link` tests the link
alone; the shared budget must also hold.

Enrollment pays the old full open, all nH bytes, C, the root, R, W
and `8*(1+2E)` bytes of keys. Report measured catalog length and block
allocation changes separately. `retained.concurrent_shared_bps` charges
enrolling independent new samples at the growth rate during recovery;
it is not a claim that repeatedly enrolling an expanding prefix is
affordable. The 4 KiB sensitivity rounds each aggregate bind, not every
storage access. These are logical byte models, not measured page I/O,
network or device prices. See [the results](verification.md#bounded-recovery--2026-12-16).

## Target-local verification

`bench-flow` uses the **four-group** media, a completed renewal study
and its original inputs. Use only disposable generated histories and
trusted executables. With the directories above, in Nushell or Bash:

```sh
target/release/qoredb-goals bench-flow --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --work ./flow
target/release/qoredb-goals verify-flow --bin target/release/qoredb-domains --control target/release/qoredb --trial ./extent-input --base ./physical --renew ./renewal --work ./flow --json
```

Add `--base-bin FILE` and `--renew-bin FILE` if the original studies used
other builds. Each defaults to `--bin`. Use the original ordinary control
and `--tier-input DIR` where applicable. The checker first verifies the
domain and renewal reports and media. Keep the final slot directories in
place: replay checks their device and inode identities, not just contents.
`verify-flow` launches **no** operator. It cannot authenticate the reporter
or reproduce past timing, transient faults or actual physical reads.

### Matched calls

For every ordered target and withheld pair, start with a lost target.
End a repair process after the first extent or after the last one.
Run each interruption three ways, rotating order and reversing the
schedule on a reversed base. For one extent these are the same boundary,
so run only the terminal set.

* `indexed-resume` is the direct, no-worker control.
* `indexed-flow CATALOG MEDIA 4 GENERATION TARGET HELD AFTER raw` uses
  the [private reader](architecture.md#d040--verify-the-target-across-a-private-process-boundary)
  to ship all earlier bytes to the coordinator.
* Substitute `digest` to send a bound answer per file. Both variants
  read every earlier file. Neither substitutes a digest for the suffix
  repair, the read-back or the separate return of the withheld group.

For target 3 with group 0 offline, use `indexed-mixed` with
`resume|raw|digest AFTER` to run the same work while appending, reading
and retrying. Reopen the private catalog and verify the grown feed.
Reconstruct the native `repair-code` terminal control separately. Check
split, missing, altered and revoked cases as well as final inventories.
Each worker is a child of the trial operator; the operator CPU and peak
RSS fields do not include the child. Reader session time includes socket
and file handling, not just hashing.

### Wire accounting

The 80-byte `QTF1` header includes mode, target, held group, reserved zero,
store ID, generation, 16 fresh random bytes and the prefix endpoint.
Each request carries the file ordinal, slot, byte length and extent ID
(45 B). Integers are big-endian. For digest mode the answer is SHA-256
of `QoreDB/file/v1`, header, request and SHA-256 of the file. The final
32-byte SHA-256 covers `QoreDB/flow/v1`, header, both directory device
and inode pairs and the ordered requests and answers. The verifier
reconstructs this from the independently generated slot files and
refuses nonce reuse. No filenames or expected digests cross the socket.

For F files and h target bytes the raw exchange costs `112 + 45F + h`
and digest costs `112 + 77F`. These are application bytes, excluding
process launch, filesystem metadata calls and lower-layer framing.
The shared-path projection substitutes the exchange for h in D039's
sample. A collapsed path adds h back, **not** the already charged target
write and read-back. The concurrent screen includes enrollment.

On the target side, separately budget `2H + h` for writing, reading back
and rechecking. The conservative local sensitivity takes the larger of
this phase and the full handback phase, adds the worst one-group point
share with one group absent, one group's enrollment bytes at growth,
and assigns all movement, scan and independent audit traffic to the
target. Reserve 20%. The price ratio divides the shared provision saved
above 1× relative to the cheaper shared control by the full provision
needed on the local path. It ignores helper prices. A fit on the shared
and directed screens alone does not establish that the local path exists.

### Single-link sensitivity

`verify-flow --json` adds `relay_screen` computed from the original
per-range assignments, not reported successes. At 1.5× provision with
20% reserve, try each directed path at quarter rate in turn, including
the repeated helper traffic in the ordinary control. Leave all other
flows fixed. A diversion from `x → y` may go via the other slot in x's
group or the other slot in y's group. Each alternative can carry only
the unused capacity of its cross-group edge. Charge one extra hop per
diverted byte on the shared channel. Compare receiver only, the better
single alternative and the sum of both.

This is a byte-splitting **model**, not a routing implementation. It
assumes the impairment is known, the sibling hops have capacity and no
additional framing is needed. If all four paths out of a surviving
group share the impairment, at least one must carry `ceil(H/4)` bytes
even with perfect balance. The [decision](verification.md#target-reader--2026-12-17)
does not change the ordinary engine's recovery semantics.

See [bounded device recovery](cell-benchmark.md) for the experiment
that changes the amount lost per fault instead of assuming another
path exists.
