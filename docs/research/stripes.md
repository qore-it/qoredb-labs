# Stripes — can a whole ordered vote finish across parallel lanes?

**Decision: stop at equivalence or extra evidence.** Splitting the fresh
vote into independently durable stripes lowers bytes per lane, but
stripe majorities alone can reconstruct contents while leaving no two
complete voting sites. Enforcing the required two complete durable
votes and two matching applications still requires assembly, selection
evidence and the whole-window dependency. At equal hardware, a striped
joined log receives the same lane reduction; adding selection evidence
only increases fresh bytes and starts. This is a finite feasibility test,
not an election implementation or a scale admission.

[Protocol](stripes-protocol.md) · [Common comparison](second-growth-protocol.md)
· [Origin 015](origin-015.md) · [D076](choice-076.md) ·
[D077](protection-077.md) · [Resident history](resident-history.md)

## Partial arrivals and complete voters

All partial arrival masks of at least three nonempty stripes at three
sites were enumerated for widths 3, 4 and 5, including every one-site
loss. The model and the independent mask oracle agreed on **37,376**
full-mask checks and **109,074** surviving-pair checks.

| Stripes | Considered masks | All stripe quorums | Quorum, <2 complete voters | Quorum, 0 complete | Pair union, no full site |
|---:|---:|---:|---:|---:|---:|
| 3 | 343 | 64 | 42 | 6 | 288 |
| 4 | 3,773 | 256 | 210 | 60 | 2,400 |
| 5 | 32,242 | 1,024 | 930 | 390 | 17,280 |

Mask **371** (three cyclic two-copy stripes) has a quorum on every
stripe and reconstructs the contents, but **zero complete voters**.
A surviving pair may union its fragments into the full record, yet
has no whole voting site and cannot supply the two complete votes or
two applications required for ACK. One intact site is not proof of
prior ACK; it needs recovery/adoption.

## Real ordered outcomes and negative checks

An eight-position window (positions 2–9) produced five commits, one
range-phantom conflict, one uniqueness refusal, one read-only result,
and committed branch-scoped sibling and tombstone writes. A separate
independent event-log oracle agreed on every verdict, receipt and
event count. Packet coverage also checks:

- Exact retries return the original receipt without advancing the head;
  changed intent is rejected as `Mismatch`.
- A lost ACK is recovered through the exact retry; a pinned reader at
  cut 1 sees absence, cut 4 sees `new`, and cut 9 sees the deletion.
- Omitting the shipping-range dependency changes checkout from
  `Conflict` to `Committed` in the isolated control; the changed retry
  is rejected.
- Missing, bad-digest or tampered payload pieces, mixed totals, attempt
  switches, reordered, parent-changed and term-changed pieces fail assembly
  rather than yielding partial effects; invalid attempt IDs or stripe
  counts fail splitting.
- A stale-policy base records a `Policy` decision and matches the
  independent oracle.

## Recovery, application and evidence

Recovery receives the trusted attempt binding, not the proposer's
original record. Only the comparison oracle retains that packet.
Poisoning the lost site's fragments, selection and applied record
does not change the answer. Two complete, matching applied sites
serve after loss of the absent site; one applied site before the second
application requires re-adoption. A changed applied record with the
correct existence flag, wrong parent/term, bad selection voter/applied
masks or false application bit refuse rather than serve. Fragment quorum
with no full site recovers candidate contents only, refuses application
and never reports false absence. A single complete site, a rival complete
site, stale or future term, incomplete pieces and a missing parent refuse
or require adoption. Unresolved positions are capped at eight: `0+8` and
`1+7` fit, while `1+8` is refused as nine.

Selection evidence is distinct from committed fragment union. It must
bind attempt ID, total, term, parent, policy, stripe count and order
digest; its voter/applied masks and term must match, and applied contents
must match the bound decision. ACK still requires two complete durable
votes plus two matching applications. Adoption in a later term assumes
authentic complete inventories, legal fenced ballots, a known base and
a fresh term; a fragment union is only candidate content.

## Hidden evidence and equal hardware

D077's direct row is split by vote class, both at **29,314** starts:
Guarded (24,576 B) has **703,260,672** primary bytes and startup limits
2,671/3,870/5,670/7,169/7,919/**8,669** ns at 4/5/8/16/32/free GB/s;
Reply (28,672 B) has **754,718,720** primary bytes and limits
2,232/3,519/5,450/7,059/7,864/**8,669** ns. Rates are **per participating
endpoint** (the busiest voting site), not summed over three sites;
equal-lane rows give each participating endpoint k lanes at that
per-lane rate. Transfer and startup are charged separately.

The audited bill adds 64 B stripe headers, 256 B split identity, 32 B
receipts written and read, 2,048 B matching application records and 256 B
extra selection evidence. At k=4 for the 24,576 B vote:

| Arm | Fresh bytes | Fresh starts | Max lane bytes | Serial starts at zero bytes |
|---|---:|---:|---:|---:|
| Serialized joined | 728,989,696 | 41,877 | 24,576 | 2 |
| Striped joined (equal lanes) | 1,053,818,624 | 92,129 | 6,272 | 3 |
| Split + selection | 1,057,034,752 | 104,692 | 6,272 | 4 |

The striped joined control receives the same four lanes and the same
stripe transfer; split adds selection evidence and cannot beat it.
At zero byte cost the counted serial steps are vote completion, assembly
(chosen split representation), matching application, and selection
publication only in `split_with_selection`. They exclude the common
predecessor and terminal duties, transfer bytes, non-device clocks and
cross-site flight. Assembly and separate selection publication are costs
of this chosen representation, not claimed unavoidable durable forces
for every striped design; two complete durable votes and two matching
applications remain required.

## Limits and reproduction

This is a finite local model with generated data, not an election,
hardware timing, qualification or deployment. The model keeps three
fixed sites, one unavailable, a window of at most eight positions and
trusted in-process checks; byte constants are explicit audited
assumptions.

The commands are identical in Nushell and Bash:

```sh
direnv exec . cargo test --locked --offline -p qoredb-goals --test stripes -- --nocapture
direnv exec . cargo clippy --locked --offline -p qoredb-goals --test stripes -- -D warnings
```

The deterministic compact line is printed with the `QOREDB_STRIPES`
marker; debug and release are expected to emit matching bytes.
