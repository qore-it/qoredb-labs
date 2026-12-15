# Verified range recovery: `bench-repair`

Compare a separate verification pass with repair from the same
verified donor bytes. Then measure foreground commits and pinned
reads while the server checks and repairs external ranges. This
uses only new generated stores, not an existing database.

Build the release operator and goals tool. Use a fresh short path
under a private parent. For Nushell and Bash:

```sh
target/release/qoredb-goals bench-repair --bin target/release/qoredb --work ./repair-cost --json
```

| Flag | Default | Bounds |
|---|---:|---|
| `--operations` | 128 | 16–256 seed writes, then that many more in each live arm |
| `--payload-bytes` | 2,048 | 1–8,192 per transaction |
| `--partition-rows` | 16 | 1–operations, producing at least three external objects |
| `--ranges` | 16 | 1–256 ranges per offline repair page |
| `--mirror-ms` | 5 | 1–100 between live jobs in this benchmark |
| `--repetitions` | 3 | 1–5 per arm |
| `--tier-work` | `objects` under work | Optional fresh donor directory in an existing parent |

The [common placement setup](frame-benchmark.md#what-is-held-constant)
produces one immutable external inventory and a catalog with complete
frame proofs. Each trial starts from a hash-checked private copy of that
closed catalog. The independently inventoried original objects are the
donor. Targets are fresh under `--work`; **nothing is deleted from the
original**. The operator must revalidate both data and catalog bindings.
The benchmark checks identity, frame contents, order, object lengths
and accounting. Reallocated files need not occupy the same number of
filesystem blocks. Keep the work and donor directories together as
evidence. Neither is a procedure for making a live backup.

## Rebuilding an empty primary

One complete external prefix of length B is absent. In alternating
order per repetition:

- `separate`: the checker first reads and verifies all B donor bytes,
  discards the bodies, then runs the operator's paged recovery.
- `shared`: recovery itself verifies each donor and immediately uses
  the checked bytes to reconstruct the missing primary. No extra pass.

Both arms must use the same paged operation, read B donor bytes, write B
bytes to the new primary and read B bytes back before publication.
Including separate verification, expect reads of **3B versus 2B**.
This tests removal of a redundant verification pass, not an advantage
over another repair implementation already sharing that read. No
credit is justified across generations, deadlines or distinct copies.
The independent final inventory, a second two-copy pass with zero
writes and full feed replay and audit without the mirror are outside
the measured recovery interval. Reports retain per-page charges and
cursors. Wall times include process starts and syncs.

## Foreground work

Three fresh arms rotate order. Each uses one sequential foreground
client, individual durable commits, paused movement and unchanged
proof coverage. The workload's two namespaces describe the seed and
new writes, not simultaneous clients.

| Arm | Starting primary | Worker |
|---|---|---|
| `off` | All original ranges | Disabled |
| `verify` | All original ranges | Check both copies |
| `repair` | Only first and last ranges | Restore all interior ranges and continue checking |

After each new commit, read one old key at the original cut, alternating
the intact endpoints. This deliberately **does not** claim availability
of a missing key during repair. A request encountering damage before
renewal can fence the store. Check every receipt and answer, then
require all missing objects to have been restored. Check a retry of
the original first transaction, replay the entire ordered feed and
audit the complete final history. Confirm the reconstructed inventory,
the donor and the original catalog.

`checked_before` and `checked_after` bracket the foreground loop.
`checked_during` is the median difference. `repaired_during` counts
primary repairs completed between observations. `missing_bytes_after`
is the repair work in bytes still outstanding at the second observation.
Some work can finish before the first commit or during `drain_us`;
do not count it as concurrent.
`mirror` is the observation after drain, **not** a final total after
replay. The checker reconstructs read charges for every complete and
partial sweep from actual object sizes. Normal frame reads must charge
only the selected transactions. The live window includes request
generation and validation; individual latencies time the request itself.

`report.json` records binary and workload identities, setup, catalog
and object digests, individual samples and medians. Failure suppresses
medians. A repair page is bounded by the common deadline, with at most
120 seconds per operator command. Counts are application bytes, not
physical disk traffic, bandwidth guarantees or proof of independent
failure domains. These are local tests, not qualification.
