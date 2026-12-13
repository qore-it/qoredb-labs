# Read space — how many packets does a missing symbol require?

[`repair-space`](repair-space.md) enumerates raw-packet subsets on
four small stores. That search cannot handle 96 surviving packets.
`qoredb-goals read-space --plan FILE --json` uses a different test:
verify that **any k nodes form a basis**, then use uniqueness of
expansion in each basis to bound point reads. It can prove an access
minimum, give a gap, or show that surviving information is insufficient.
It is not a validator of a real database's contents.

```json
{
  "schema":"qoredb-goals/read-space/v1",
  "task":{"task":"toy","failure_family":"access"},
  "nodes":4,
  "packets":1,
  "checks":[[1,1,1,0],[1,2,0,1]],
  "outages":[0,3,7]
}
```

Each row of `checks` is an equation equal to zero. The columns are
node-major: column `i × packets + r` names row `r` on node `i`. Bytes
are elements of GF(256) with polynomial `0x11d`. All arithmetic is
per offset in equal-size packets. The example stores `x`, `y`, `x+y`,
`x+2y`. With nodes 0 and 1 absent (`3`), `x` and `y` each need two
packets. When nodes 0, 1 and 2 are absent (`7`), the last packet
alone does not determine either input.

**Inputs.** Two to eight nodes, one to sixteen packets per node,
one to 64 distinct outage masks (a set bit means unavailable).
The number of check rows must be `(nodes − k) × packets` with
`1 ≤ k < nodes`. The first `k` nodes hold the systematic data.
The CLI accepts up to 4 MiB. The solver rejects invalid shapes,
unknown fields and non-bases; it does not assume a claimed distance.

**Outputs.** `bases` counts checked node sets. Each `losses[].reads`
vector is in systematic column order. A `terms` entry `[column,c]`
means to fetch that packet and multiply by coefficient `c`. XOR
the products. The number of terms is an upper bound, and `lower` a
necessary minimum in the raw-packet model. **Only equality proves
optimality.** An unavailable packet has a null recipe. `ambiguity`
then contains a nonzero codeword that is zero at every survivor:
the observations would be identical for this file and the zero file.
It doesn't mean every surviving systematic packet is unreadable.
The report binds the input bytes and sets `qualification_evidence`
to false. Exit 0 means every requested outage allows full recovery;
3 means some do not, 1 means invalid input or execution error.

## Why the bounds hold

1. For every `k`-node subset, eliminate the columns of all **other**
   nodes in the parity checks. Invertibility means every assignment
   to the chosen subset has a unique completion. Keep these equations
   for all the outages in the plan.
2. Any unavailable systematic symbol is independent of the packets
   of any `k−1` other nodes: otherwise the `k` nodes including its
   owner would not be a basis. With fewer than `k` survivors report
   the missing symbol as unavailable. With exactly `k` the unique
   expansion gives the minimum.
3. With more survivors, examine every available basis. Any solution
   using at most `k` raw packets uses at most `k` nodes and therefore
   appears in this search. If none costs `k`, raise the lower bound
   to `k+1`. Also eliminate everything except one row position across
   surviving nodes to find cheap alternatives. This last step may
   leave a gap; it is **not** a search of all larger supports.

The [solver](../../crates/goals/src/read_space.rs) works on the small
coefficient matrices, not the stored objects. The [study checker](../../crates/goals/src/bin/topology-access.rs)
independently reduces each claimed equation against a basis of the
checks, and evaluates every ambiguous word. The [tests](../../crates/goals/tests/read_space.rs)
include an unresolved support and exhaustive outage masks for the
example. Neither a low access count nor a valid equation establishes
authorization, exact search coverage, durability, seek time or the
benefit of caching an earlier read.
