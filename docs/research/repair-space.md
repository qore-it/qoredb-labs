# Repair space: price a missing zone, not a spare fragment

`qoredb-goals repair-space --plan FILE --json` takes a **linear**
storage design and returns all the nondominated raw-packet costs of
replacing each zone. It separately checks whether every pair of zones
can recover the file. These are different questions. A perfectly
replicated incomplete index is easy to repair.

## A small example

```json
{
  "schema":"qoredb-goals/repair-space/v1",
  "task":{"task":"toy","failure_family":"repair"},
  "rows":[
    [[1,0]],
    [[0,1]],
    [[1,1]],
    [[1,2]]
  ]
}
```

For each byte offset the stored symbols are `x`, `y`, `x+y`, `x+2y`.
Addition is XOR. Multiplication and inverses use GF(256) modulo
`x⁸+x⁴+x³+x²+1` (`0x11d`). Each row is the coefficient vector of
one stored packet; a zone can own several rows, not several votes.
The two input packets are independent and all packets have the same
length.

```sh
target/release/qoredb-goals repair-space --plan plan.json
```

Any two zones suffice. For a loss of zone zero the minimal per-zone
packet counts are `[0,0,1,1]`, `[0,1,0,1]` and `[0,1,1,0]`. A slow
zone can be ignored. With only the two parity zones available,
reading a single data packet requires reading two. Change `[1,2]`
to `[1,0]` and every single loss still has a repair, but the pair of
zones zero and three cannot retrieve `y`. That distinction matters
for a replacement interrupted by a second loss.

## How to read the report

* `losses[i].frontier` retains one witness `masks` for each
  nondominated `counts` vector. Bit `j` of `masks[k]` selects packet
  `j` of zone `k` (all zero based). The lost zone contributes nothing.
  To ignore another zone, require its count to be zero. Empty means
  impossible. If a discarded vector used no packets from a given
  helper, a dominating one cannot need that helper either.
* `access` uses a different mask: bit `i` of `available` means zone
  `i` survives. For each **proper subset** it gives the dimension of
  the available information and the fewest packets needed to retrieve
  each input packet, independently. A null entry is unavailable,
  never a negative answer to a database query.
* `any_two` requires rank equal to `data_packets` for every two-zone
  survivor set. Exit 0 means that test passed, 3 means it failed, 1
  means invalid input or execution error. The report binds the exact
  plan bytes. `qualification_evidence` is always false.

The [solver](../../crates/goals/src/repair_space.rs) enumerates each
subset of the surviving rows. Reduction by a basis of that subset
tests membership: if every lost row reduces to zero, all lost bytes
can be reconstructed. Otherwise two source words agree on the
downloaded rows but disagree on some lost byte. The same test on a
coordinate vector answers the single-packet question. Independent
[tiny tests](../../crates/goals/tests/repair_space.rs) enumerate XOR
combinations without using elimination. Repair 018 also decodes
actual bytes from the frontier witnesses with a separate codec.

Exactly four zones, one to four nonzero rows per zone, one to eight
input packets, common row width, at most 4 MiB of JSON. At most
`4 × 2¹²` attempted subsets. Redundant rows are allowed. The result
does not include helpers that compute projections before transfer,
arbitrary new layouts, weighted seek costs, network contention or
time-sharing across packets. Check link and device limits, identity,
authority, integrity, current policy and index completeness separately.
