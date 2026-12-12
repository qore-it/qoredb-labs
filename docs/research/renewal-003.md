# Can we retire a physical copy without visiting every branch?

**Yes in this model, and the incremental control already does it.**
Readers pin logical history, not a particular device. Only a reader
actually using the old physical generation delays its retirement.
Replacing a copy requires a complete replacement, independent fallback,
a switch that closes old admission and evidence that the old generation
has drained. None of those facts depends on the number of unrelated
descendants in the tested layout.

**Keep the keyed live-borrow index as the control.** The alternative
release frontier made fewer record mutations in the small schedules,
but one stalled reader can leave a growing list of *finished* readers.
An old backup also cannot certify current erasure permissions by itself.

[Frozen plan](renewal-protocol.md) · [Model](../../crates/engine/tests/renewal.rs)
· [Verifier](../../tools/renewal-evidence.nu) · [Decision](renewal-003.json)

## Three different promises

| Question | Evidence needed | What is insufficient |
|---|---|---|
| Does this view still have the promised facts? | A pinned branch/cut, a stable logical extent identity and verified coverage of **every** transaction member | A new root or a matching row count |
| May we discard this physical generation? | No new handles can enter it, all outstanding handles have drained, and two usable destinations still cover the same records | The latest release number, a replayable unkeyed decrement, or a logical pin count |
| May this payload still be served? | Current independent policy evidence for this domain and version, including after restore | A readable copy, an old permission snapshot or possession of a pin |

The first distinction permits mobility. The second prevents freeing
storage in use. The third is a continuing responsibility beyond the
extent. Keeping a fact indefinitely does not imply permission to keep
or disclose its plaintext.

## Protocol and oracle

Both designs share a logical root graph with incremental incoming
references and a stable directory slot for the moved extent. Children
pin shared ancestry; creating or dropping a reference updates its
immediate parent. A root with incoming references cannot be removed.
The move code has no graph argument. This is a constructive separation
of dependencies, not a timing claim derived from three sizes.

1. Register three physical borrows on the original generation. Stage
   its three records in reverse physical order. Verify a manifest of
   logical IDs, ordinals, keys, effective times and opaque payload
   handles. Seal the new generation without changing admission.
2. Commit a late two-member correction while the old placement is
   active. Retain a pre-erasure backup. Reverify the replacement and
   a separate fallback before switching. Registration checks the
   generation atomically with admission; an acquisition racing the
   switch is either counted or refused, never lost.
3. Admit a replacement reader with the same ticket number as the
   first old reader but a different generation. Release the three
   old tickets in every order, delivering each release twice. Refuse
   retirement while any is live. Recheck both surviving copies before
   dropping the original. The replacement reader stays live.
4. Lose the replacement and read from the fallback alone. Resume the
   lagging feed after transaction 1, checking every member of 2 and 3
   before advancing its cursor. Replay the original request identities
   and reject changed intent. Release pins and branches and still read
   the retained facts. Lose the fallback too and require refusal.

The pinned view at 2 sees A at effective time 30; the fork sees its
own deletion with that version as predecessor. Main's latest recorded
version is the correction at 20. Effective queries at 25 and 35 select
the correction and the time-30 version respectively. The fork must
not see the main correction. The two extents must reconstruct whole
transactions in order even when one member is redacted.

The erasure targets B's transaction-2 version, either between seal
and switch or after retirement. The earlier B version is still
selectable explicitly. The selected erased version returns
`NotRetained(2,1)`, never that earlier value, `Deleted` or `Never`.
Reopening an old backup with its own permission state as **both** proof
and authority reproduces the forbidden answer. Under the checked path,
missing, foreign or stale policy evidence refuses access, and a fresh
decision produces the same redaction on the old pin, fork, direct
handle, new copy, fallback, restored backup and transaction feed.
There is no retroactive recall of earlier responses.

## Observed work

**576 schedules:** two indexes × three descendant counts × six old
release orders × two erasure timings × eight interruption points.
The slot and guard state were serialized and reopened before staging,
after a volatile copy, after sealing, after switch, after each release
or after retirement. The catalog, roots, policy authority and client
tickets survive separately. This tests a move-worker interruption, not
a device failure or a crash of every service at once.

| Extra pinned descendants | Logical record mutations through registration | Through final release | Slot updates | Copied / verified rows, normal | Copied / verified rows, lost staging |
|---:|---:|---:|---:|---:|---:|
| 0 | 9 | 19 | 3 | 3 / 18 | 6 / 21 |
| 16 | 73 | 147 | 3 | 3 / 18 | 6 / 21 |
| 256 | 1,033 | 2,067 | 3 | 3 / 18 | 6 / 21 |

The common lifecycle is `19 + 8N`: one retained anchor; registration
and release of the fork, two logical pins and a subscriber; two cursor
advances; and four creation and four release mutations per extra
branch/pin pair. The three slot updates are seal, switch and retire.
There were six retirement checks: before switch, before each old
release, success, and an idempotent retry. Move verification counts
three source and three seal records, then six at switch and six at
retirement. Losing the unsealed copy adds one source check and copy.
Both designs paid those costs. There was no deferred descendant walk;
the harness independently checked every child after the move.

### What the smaller index moved elsewhere

Each design issues four generation-qualified tickets and receives
eight release calls. **Reverse** stores a direct edge per live ticket.
**Frontier** stores the greatest fully released prefix plus one entry
per completion beyond the first gap. For example, releasing 3, 3, 2
while 1 remains live fools both a maximum-only rule and an unkeyed
decrement. Neither checked design retired the copy.

| Scheme / old release order | Index probes | Index mutations | Prefix mutations | Total incl. 4 issuances | Peak auxiliary entries |
|---|---:|---:|---:|---:|---:|
| Reverse, any | 12 | 8 | 0 | 12 | 4 |
| Frontier, 123 | 2 | 0 | 4 | 8 | 0 |
| Frontier, 132 / 213 / 312 | 4 | 2 | 3 | 9 | 1 |
| Frontier, 231 / 321 | 6 | 4 | 2 | 10 | 2 |

These are logical maintenance operations, not I/O or storage bytes.
Peak entries exclude fixed counters. An out-of-order completion costs
an insertion and a later removal instead of advancing the prefix itself.
The verifier computes those cases from the release permutation, not
the frontier implementation. Counts exclude ordinary query and oracle
reads, test serialization, base creation, policy distribution and the
independent backup. Real tree descent, durability, contention, metadata
placement and the cost of verifying actual payloads remain unmeasured.

**Falsifier:** keep ticket 1 open, then acquire and release 2 and 3
one at a time while admission is still open. Only one borrower is left.
Reverse stores one edge; Frontier stores two completed tickets. The
last release makes one mutation versus three. In this explicit gap-set
design, repeating the same legal transition `k` times leaves `k`
entries behind one reader and `k + 1` cleanup mutations on its release.
This is a property of the representation, not a lower bound for every
interval scheme. Neither algorithm may reclaim underneath a reader
that never drains. A timeout alone is not a safe release.

## What transfers, and what does not

Root sharing and incremental references have substantial precedent:
[WAFL](https://rcs.uwaterloo.ca/papers/wafl.pdf) and
[Rodeh's clone and reference accounting](https://doi.org/10.1145/1326542.1326544).
The control gets incremental references, not a scan of all snapshots.
[Hazard pointers](https://doi.org/10.1109/TPDS.2004.8) distinguish
reader protection from logical removal; the model uses durable
generation tickets, not that in-memory algorithm. [Revocable backup](https://www.usenix.org/legacy/publications/library/proceedings/sec96/full_papers/boneh/boneh.txt)
motivates separating old media from current authority. No security
property transfers from those systems.

The result applies to **equivalent coverage**, not shortening history,
changing schemas, merging arbitrary extents or collecting unique
subtrees. The manifest and slot are trusted, metadata transitions are
atomic, and there is no silent rollback. Opaque handles and a policy
fence model visibility only. This is **not** physical erasure, key
destruction, invalidation of external copies or a release algorithm
for the existing [packed store](../packed-unit.md). Its readers can
still depend on old physical references. No engine default changed.

**Decision:** retain stable logical indirection and keyed live guards
as the reference. Neither design needed a descendant walk. Do not tune
the gap set. Reopen for a mechanism bounding both retained state and
release work by live demand under arbitrary stalls, or an obligation
that cannot be satisfied by verified substitution.

## Reproduce

From the repository root in the project environment, in Nushell:

```nu
let work = (^mktemp -d /tmp/opencode/qoredb-renewal.XXXXXX | str trim)
cargo test --locked --offline -p qoredb --test renewal -- --test-threads=1 --nocapture o> ($work | path join model.log)
nu tools/renewal-evidence.nu ($work | path join model.log) ($work | path join cases.ndjson)
cargo build --locked --offline -p qoredb-goals --bin qoredb-goals
target/debug/qoredb-goals record-design --archive ($work | path join designs) --plan docs/research/renewal-protocol.md --decision docs/research/renewal-003.json --evidence ($work | path join cases.ndjson)
```

The independent verifier checks schedule coverage, emitted answers,
work arithmetic, control results and pinned digests. The decision is
a non-promoting observation, not multi-PB qualification.
