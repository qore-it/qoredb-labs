# When can a cold read also pay for verification?

**When the caller needs enough of an already selected generation.**
An exact value read need not decode its transaction's other values.
Conversely, a full verification that has already reconstructed those
values can return them directly. These paths serve different access
patterns. See the [measurements](../verification.md#compact-value-generations--2026-12-18)
and [D050](../architecture.md#d050--separate-value-access-from-the-verification-unit).

## Reproduce

Use a verified [mount trial](mount-order.md#reproduce), its two
source trials and the exact executable for each. Use two new
directories. The recorded generation run used about 702 MiB on XFS.
The negative controls need a separate temporary copy. Do not use a
live authority. The following commands work in Nushell and Bash.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example value-faults
target/release/qoredb-reference value-order MOUNT_DIR MOUNT_SHA256 ./values
target/release/qoredb-reference scan-values ./values VALUE_SHA256 ./scans
```

Preserve `VALUE_SHA256` and `SCAN_SHA256` from the corresponding
outputs. Use the same `target/release/qoredb-reference` for
`VALUE_REFERENCE` and `SCAN_REFERENCE` when built together. If
testing a new reader on earlier files, supply the **original**
producer for `VALUE_REFERENCE`. A new scan does not repeat the
benchmark. Verification reads all five binary identities but does
not execute them.

```sh
target/release/qoredb-goals verify-value --bin VALUE_REFERENCE --work ./values --sha256 VALUE_SHA256 --scan ./scans --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features quorum,domain-trial --lib quorum::indexed::generation
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/value-faults.rs),
prefix the complete `verify-value` command, including the checker
path, with `target/release/examples/value-faults`. It runs the
checker on private copies, recomputes pins, checks the reasons for
refusal and requires the original receipt again after restoration.

## Why keep both access paths?

* [WiscKey §§3.2–3.3](https://www.usenix.org/system/files/conference/fast16/fast16-papers-lu.pdf)
  separates the key index from values, shifting work to range
  retrieval and garbage collection. Give the ordered log the same
  value offsets. Do not treat a whole-command read as the only
  competing design.
* [REMIX §§3–4](https://www.usenix.org/conference/fast21/presentation/zhong)
  uses anchors, run selectors and in-block coordinates. Compact
  routing need not mean one resident full address for every key.
  It also does not make rebuilding a changed index free.
* [f4 §§5.2–5.6](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-muralidhar.pdf)
  distinguishes small online reconstruction from rebuilding a
  large immutable block. Measure the cost to verify a repaired
  holder even when only one page was patched. No key-destruction
  assumption or physical deletion claim is imported.
* [Pelican §2.2](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-balakrishnan.pdf)
  reads redundant fragments to check integrity and schedules
  foreground and repair work together. Count parity verification
  only on passes that actually read and check those pages.

These are design controls, not reproduced results or claims about
other systems' durability.

## One continuing history per shape

Use the four [D047 input shapes](wave-order.md#fixed-inputs-and-schedule)
on **new** domains. Run 64 consecutive cohorts each, not replicas of
a short history. The two active members use witnessed inline quorum
publication. Each new cohort begins at the previous acknowledged
head. Open and Guarded complete all three windows at that pin;
Reply opens each later window only after the previous reply, copying
its actual read into a new write. Abandon uses the released
one-window shape; this is not another unused-work experiment.

Repeated keys have distinct versions. Cohort `c` uses event time
`10 + (7c mod 11)`, including ties and late corrections. In Guarded
the first window invalidates the observed range in each later
window. Preserve conflicts, uniqueness refusals and read-only
positions without publishing their writes. Include every rejected
input in storage. Check the feed after each window and select six
keys at the end of each cohort with Latest and effective times 1
and 14. Retry every request after reopening in term 3.

The [scalar replay](../../crates/goals/src/order_check/history/waves/series.rs)
reconstructs observations, previous version links, verdicts, quorum
and application commitments, receipts, feeds and temporal answers.
It checks canonical source rows against both the producer's digest
and `source.json`. Each stored generation is also independently
[encoded](../../crates/goals/src/order_check/value/encoding.rs)
including the two parity roles. The checker compares expected bytes
with every retained pack and root. It does not rely on an index
reporting its own coverage.

## Physical comparisons

Cross one, eight and 64 cohorts per generation with 2+2 and 3+2
systematic codes. Each generation stores one copy of the unencoded
stream before coding, including all 472 B texts. The metadata
contains the base commitment and position, request ID, observations,
spans, uniqueness conditions, verdict, keys, times and predecessor
IDs. The profile fixes the remaining fields. Preserve individual
ordinals and reconstruct the entire original transcript and receipt.

| Layout | Text layout | Reversible metadata |
|---|---|---|
| Dense | Tight in order, including straddles | Starts on next page |
| Aligned | Eight values per 4 KiB page | Starts on next page |
| Slack | Same eight slots | Fill the 320 B tails in order, spill to fresh pages |

The root is replicated three times. It binds the actual encoded
files and their page digests, not merely the logical head. The
reader currently materializes the full verified generation during
acquisition. Record that cost separately; do not project the
resident version table as a free cold index.

For the same committed versions, charge all pages containing their
transaction's values (`whole`), just the selected value (`direct`),
and the distinct pages used by each eight consecutive requests
already present (`ordered8`). The metadata is already decoded in
all three. The concentrated control requests the same first value
repeatedly within each generation. Repeat direct with roles 0 and 1
absent. A shared check is specific to a physical role and page; a
decoded missing page does not count as a checked copy. Finish by
checking every unvisited available page. Each sweep starts empty.

In a separate private fault exercise change the first page of the
first role of one generation per arm. Recover the page using only
the surviving roles. Clone the damaged file if supported, patch
the private copy, sync and check the **whole** resulting file.
Charge a complete copy on unsupported cloning. Preserve the damaged
source. No live replacement, physical erasure or new authority is
inferred. The verification scope grows even if the patch stays small.

## Service screens

The [cost calculation](../../crates/goals/src/order_check/mount/price/generation.rs)
reuses the pinned [D049 service ledger](mount-order.md#price-a-complete-placement).
Do not change its hot stream, Borrow index, 30-day audit, omissions,
slow helper, seven-day rebuild, mandatory 450 GB in 900 seconds,
verification of replacements or 20% reserve. Use the actual pack
lengths per useful byte and three page-rounded roots plus 66 B per
root for outer routing. Keep the complete source reservation even
when physical verification reduces pool traffic.

Use 423,729 hits/s for 200 MB/s of 472 B answers. Charge 4,160 B
per page, including the same uniform loss factor on data. A resolved
read gives away routing; a routed read pays four guarded pages per
request or already formed group. Neither demonstrates a real
multi-PB address service. Count only full traversals of disjoint
old histories during the audit period. Credit the measured unique
healthy systematic pages, discounted by `(n−2)/n` for surviving
roles, **not** every page visit. Repeated concentration reaches
only one set. The perfect-spread ceiling rearranges touches over
all earlier generations, limited by the data work and eligible
pages. This is not earned verification.

`minimum_grouped_ppm` interpolates between direct and groups of
eight for pool traffic only. `joint_probe` for routed reads uses
the hypothetical 32 µs step and the 88 B per live pack stamp
sensitivity. `resident_reader_fit` also prices a resident root
and at least 45 B of fields per committed version. The running
reader does not have a paid sparse remote route implementation.
For isolated erasure, price reading, writing and checking an entire
generation and count how many such renewals fit the existing
two-direction erasure allowance. This is not a count of safe
deletions or evidence that unused output is reclaimable.

## Cold scan control

`scan-values` consumes the exact original files with fresh handles,
both healthy and without roles 0 and 1. Require the selected epoch,
domain, interval and root digest. Check every surviving pack, decode
and verify the original history, and return just its committed
documents without another data read. Compare their digest with the
direct path. Include the number of absent physical pages even when
all answers were recovered.

For `h` wanted versions per generation, reserve
`ceil(423729 / h)` complete acquisitions/s, each charged **all**
pack pages, one rounded root and three ancestor pages. This is a
throughput sensitivity for already requested batches. The shared
price can offset one physical pass over fresh, disjoint generations,
including checked parity, capped at the eligible inventory and
discounted for unavailable sites. It never removes the separate
logical verification requirement. Refetch adds the observed grouped
body reads, reusing the just-resolved routes. The [threshold
search](../../crates/goals/src/order_check/mount/price/generation/scan.rs)
checks the adjacent lower count. A fully requested export was
measured. Smaller `h` values are modeled, not timed client requests.
