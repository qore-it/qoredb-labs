# Which earlier volume can change a temporal answer?

[D053](directory-order.md) needed a supplied volume. D054 keeps the
same committed history and the same individual segment bytes but
splits each history between two physical owners. A query names a
key, a cut and optionally an effective time. It does **not** name
the winning generation or volume. The caller must still supply a
trusted selection of the complete ordered history.

[Decision](../architecture.md#d054--index-complete-volumes-and-resolve-the-partial-cut) ·
[Measurements](../verification.md#cross-volume-temporal-columns--2026-12-18)

## Reproduce

Start with the [D053 trial](directory-order.md#reproduce) and all
earlier reports, pins and executables. Reuse the files. Do not rerun
the quorum workload or substitute a new producer for an older one.
This generated trial needs a new directory and the original Linux
direct-read and block-accounting prerequisites. Allow space for the
split copies and a separate fault exercise. The reference reads
the original and writes only in a fresh output directory.

The following commands work in Nushell and Bash. Replace placeholders
with the retained paths and pins. `COLUMN_SHA256` is the printed pin
from `column-order`.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example column-faults
target/release/qoredb-reference column-order DIRECTORY_DIR DIRECTORY_SHA256 ./columns
target/release/qoredb-goals verify-columns --bin target/release/qoredb-reference --work ./columns --sha256 COLUMN_SHA256 --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference sector_order
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/column-faults.rs),
prefix the complete last verification command, including the checker
path, with `target/release/examples/column-faults`. It must reproduce
the clean receipt after the altered-evidence cases.

## Why test a dictionary?

* [Liang and Zhou, *Optimal Static Fully Indexable Dictionaries*,
  §1](https://arxiv.org/abs/2504.19350) distinguish the information
  needed to identify a subset from the overhead of fast predecessor
  queries. A static bound does not buy updates, trust or recovery.
* [Claude, Navarro and Ordóñez, §§4–5](https://arxiv.org/abs/1405.1220)
  motivate comparing a packed alphabet with a representation that
  also supports selection. Account for the search structures, not
  only the size of the encoded symbols.
* [Gómez-Brandón et al., §§3 and 4.5–4.6](https://doi.org/10.1016/j.compind.2021.103503)
  motivate charging direct-access metadata and testing loss of
  repetition. In QoreDB the timing information cannot be omitted.

For 36,864 committed versions, losslessly storing arbitrary independent
choices from 19 times requires `ceil(36864 log2(19)/8)` = 19,575 B
in the worst case. Two complete four-generation maps have about
17,894 B under the 2 PB screen. This is **not** a lower bound for
every query representation or for a reader allowed to fetch more
bytes. Inspecting the actual scattered history instead revealed only
four distinct time patterns per segment after normalisation. The
question is whether that regularity can remove a paid read without
using the generator as a predictor.

## Physical split and trust

The [splitter](../../crates/reference/src/sector_order/volume/columns/split.rs)
checks the pinned roots and boundaries. It copies the first and last
four segments to separate files for each role, synchronises the packs
and key tables before the roots, checks for aliases and reads the
results back. No byte savings from shared extents are assumed. Separate
files on one device are not independent failure domains.

The [chain](../../crates/engine/src/quorum/indexed/generation/sector/volume/chain.rs)
checks the digest of the ordered concatenation of the selected roots.
Check the expected domain, epoch, role masks, sizes, per-segment hashes
and complete reconstructed transcripts. Carry forward absolute positions,
request IDs and each key's last committed version **across** the owner
boundary. Re-encode before admitting a segment. Missing coverage,
reordering or an invalid predecessor is not an empty result.

Rebuild the resident structures on each open. The two opens per
policy use all roles or omit roles 0 and 1 in the first volume and
2 and 3 in the second. Select a surviving key/root copy in each.
The [test keys](sector-order.md#one-indexed-history-two-transfer-sizes)
remain public. Neither a directory dump nor a summary is a restart
token, vote, erasure proof or authorisation.

## Complete prefix and partial volume

For a time span of at most 32 consecutive integer ticks, store the
global signed minimum and one [exact leaf](../../crates/engine/src/quorum/indexed/generation/sector/volume/prefix.rs)
per volume. A 32 B key bitmap addresses a four-byte time mask per
present key. A bit means **this** volume contains a committed version
at that time. Combine groups of 64 by bitwise union, retaining child
boundaries. Never infer coverage for a leaf from its parent's union.

1. Search the volume containing the cut, filtering its partial last
   segment by position. A visible Latest hit or exact requested time
   here wins without searching any older volume.
2. Decompose the complete earlier prefix into fully covered nodes.
   Choose the highest eligible time and, on ties, the rightmost
   matching node. For Latest choose the rightmost occurrence. Descend
   to the last matching leaf. Ignore an older tie with the current
   volume; its position cannot win.
3. Probe that one earlier volume only if it improves the answer.
   Require the actual match to agree with the selected rank before
   fetching its body. For wider spans the engine instead walks all
   necessary earlier volumes exactly. The recorded profiles exercise
   the compact path; unit tests cover the wider fallback.

Both controls receive the same prefix. The paid control reads the
original authenticated key sectors for relevant segments. The
adaptive path first tries [D053's exact exceptions](directory-order.md#one-owner-eight-protected-segments).
If they exceed their cap, it may use the following representation.

## Exact columns and transfer control

Verify repetition of write widths and publishing bits over 64
cohorts of 24 positions. Transpose the visible writes into columns
by ordinal in a cohort. The [encoder](../../crates/engine/src/quorum/indexed/generation/sector/volume/columns.rs)
requires **at most two keys per column**. Store the two keys, an
index into shared 64-bit key masks, the first time relative to the
segment minimum and an index into shared 64-byte residual patterns.
For a time `t`, first time `f` and inclusive segment span `s`, the
residual is `(t−f) mod s`. Decode relative to the minimum. Both
times lie in the same checked interval, so this is exact.

With 72 columns, nine key masks and four patterns the entry uses
`129 + 7 + 72×5 + 9×8 + 4×64 = 824 B`. The base includes offsets,
membership, header and widths. Fall back to paid lookup if widths
vary, the span exceeds 32, a column needs a third key or the full
entry exceeds 1,024 B. Charge rejected inputs in physical offsets.
The query never reads the workload generator or uses a learned rule.

The [independent oracle](../../crates/goals/src/order_check/sector/volume/columns/encoding.rs)
also rotates each column's time sequence by its zero-based column
number and checks every histogram. Recompute the sizes and mode
choices without changing any authoritative file. This control tests
only representation transfer, **not** timed queries on changed rows.

## Evidence and limits

Repeat all [D053 probes](directory-order.md#point-probes), including
misses, on both read sizes, policies and loss patterns. Check
answers independently from complete scalar history. Verify masks,
directories, per-volume winner and link counts, lookup and donor
charges, and the task and block-counter bounds. An absent bit cannot
excuse a missing file. No fresh point work offsets the full audit.

The [price check](../../crates/goals/src/order_check/mount/price/volume/columns.rs)
keeps the [same six screens](directory-order.md#resource-and-ownership-screens)
and prices smaller volumes, including separately rounded roots,
reacquisition, renewal and urgent repair. Per volume reserve the
larger measured directory and leaf, eight bytes of leaf offset,
66 B of selection and eight 88 B stamps. At each upper level charge
1,064 B per node even when the masks are sparse. Add the four-byte
time base. Also test eight extra bytes per volume and ten per distinct
key for wider incoming predecessor links. This is a memory sensitivity,
not a new wire format. Report the maximum fraction of the paid route
cost that fits the pool, plus a separate one-key-read-per-hit control.

These capacity calculations repeat measured densities. They do not
implement a multi-PB ID space, sustained distributed service, a
production key/time distribution or bounded ownership invalidation.
The reader currently checks every live holder before and after a
query. Extrapolate that walk explicitly, even when a compact prefix
could select a volume without extra storage reads. It is not
legitimate to count a traffic and map fit as an end-to-end pass.
