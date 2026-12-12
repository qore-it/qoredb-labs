# Renewal 003: frozen local retirement test

**Decision.** Can one immutable extent be replaced and its former
physical generation retired safely without visiting every branch,
snapshot and subscriber? Does a compact record of outstanding obligations
remove work compared with an incremental reachability index, or just
move it into acquisition and release?

Hold [G01–G09](../contract.md#nine-goals), the [query rules](../query-semantics.md)
and [batched publication](publication-002.md) fixed. Use the smallest
logical model, not a latency, media-erasure or multi-host test. No
production reclamation is authorized.

## Give both sides the strong control's advantages

- Retain every promised logical version even with zero readers. Roots
  refer to immutable shared ancestry, never to a disk address. An
  independently persistent directory maps the moved logical extent to a
  verified current copy and a separate fallback. Both must be complete
  before retiring the original. Allow fine-grained copying. Never
  enumerate descendants to repair their locators.
- Register logical pins, subscribers and branches incrementally at their
  roots. Charge creation, parent/reference updates and releases. A logical
  pin can resolve a newer physical copy of **the same facts**; it does
  not require keeping the original device. A consumer holding an actual
  physical handle is different: register it atomically against the
  selected generation and close new admission to the old one at switch.
- **Reverse index:** track each outstanding physical borrow as a direct
  edge to the generation. Use an indexed membership test for release
  and a local emptiness check. No global hazard or epoch scan.
- **Release frontier:** issue consecutive tickets by generation. Keep
  the largest completely released prefix plus the set of completed
  tickets above the first gap. A duplicate must never release another
  reader. Test the tempting shortcut of using only the highest observed
  completion as a negative control.
- Both sides get unique generation-qualified tickets, the same trusted
  identity/coverage check, atomic metadata transitions, durable reader
  registrations and the same erasure authority. No silent expiry of
  abandoned guards. On an unavailable obligation witness refuse rather
  than assume no obligations.

## Fixed history

Use one main history, a fork pinned at transaction 2 and a subscriber
starting just after transaction 1. The moved extent contains three
version records; another extent holds the other members. Transaction 1
creates A at effective time 10 and B. Transaction 2 updates A at 30 and
B, with a companion change in the other extent. Pin the old cut. Delete
A only on the fork. Main transaction 3 arrives late for A (effective
time 20) and has another member. Check latest vs effective-time
selection, the old and fork views, exact deletion and predecessor
identity, whole ordered transaction replay and stable retry positions.

An authorized global erasure covers the transaction-2 B payload, not
the fact or receipt. An exact read must return a labelled not-retained
result, never the earlier B. Enforce this on new and already-open handles,
branches, replay, fallback and a pre-erasure backup. Assume an independent
monotonic policy authority; test missing and stale policy evidence. Do
not infer physical sanitization from a read fence or assume already
disclosed data can be recalled.

## Cases and work

1. Compare both indexes with **0, 16, 256** additional unrelated child
   roots sharing ancestry, each pinned through retirement. Keep the
   moved extent, its three open physical handles and the relevant writes
   fixed. Open another handle on the replacement after the switch. A
   generation change must not confuse tickets with the same number.
2. Enumerate all six orders for releasing the old handles and two erasure
   schedules: between seal and switch, or after retirement before restore.
   Replay releases. Interrupt once in each of eight states: before staging,
   staged, sealed, switched, after each of the three releases, and retired.
   Recover from persisted move state, not a caller's intended operation.
   Retry to completion, then release logical registrations, including
   the unrelated ones. Include a new acquisition racing the switch.
3. Refuse premature retirement, a stale mapping or registration, an
   unverified, incomplete or wrong replacement, and loss of redundancy.
   After retirement remove the newest copy: recover exactly from the
   fallback alone. Lose required coverage and refuse rather than return
   absence. Reject a stale backup that attempts to restore older permission.
4. Count logical root and pin record mutations, generation issuance,
   physical index mutations, outstanding auxiliary entries at peak,
   copy and verification work, and retirement checks. Charge reordering,
   replays and deferred cleanup. Separate test-oracle walks and harness
   serialization from algorithm work. No extrapolation to device bytes
   or constant-time tree updates.

Stop on a semantic error, unsafe retirement, growing unresolved debt or
a required scan of unrelated history. If both designs already avoid the
walk, compare the costs across release orders. A change in representation
alone is not a new architecture. Keep the simpler control if a supposed
gain disappears under a legal schedule or requires new uncharged work.
Record what would reopen the question.
