# What makes a shared bank safe to reuse?

[Question and stop rule](tuck-protocol.md) · [Model](../../crates/reference/src/next/tree/tuck.rs)
· [Path replay](../../crates/reference/src/next/tree/tuck/replay.rs)

**If changing A always retires B, a new A can host a new B.**
The converse is unnecessary. Take a path-copied tree with leaves L
and R under P. Write L and P into L's inactive bank. Editing just R
replaces P. The old L still works, but its bank now contains a dead
P. A subsequent edit of L cannot find that P still selected. If P
had stayed selected until this edit, copying the path from L to the
root would retire it now.

This is a restriction on **which versions may share a write**, not
a prediction that their access times will coincide.
[LFS §§3.2–3.6](https://web.stanford.edu/~ouster/cgi-bin/papers/lfs.pdf)
uses live-data discovery, copying and reference changes to clean
segments. [WAFL §§3.4 and 4.1](https://web.cs.wpi.edu/~cs4513/c16/papers/netapp-snapshot-02.pdf)
illustrates why an old reference can prevent reuse. Here we pay
for a second slot per logical page even if it usually lives elsewhere.
There is no cleaner or long-lived physical snapshot in the model.

## Why the rule survives growth

* Keep [Weft's](weft.md#what-makes-destructive-reuse-safe-here)
  unique logical pair per current node. A new node gets a fresh
  pair. On split only the first successor inherits the previous
  pair. Alternate its logical bank bit even when the new node
  will be a guest. Only a node bearing that bank number may
  start a group there. A guest never takes over another node's pair.
* Stage bottom-up. A node can join only a host in its **newly
  staged subtree**. Among the hosts where the complete frame fits
  in the first 4 KiB, choose the smallest remaining space, then
  lowest bank number. Otherwise start its own bank. A larger page
  occupies consecutive blocks alone. Adjacent guests need not be
  adjacent levels; they must all be strict ancestors of the host.
* Induct on switches. If the host survives and a guest survives,
  the immutable path from guest to host is unchanged. Moving the
  path above the guest cannot break this. If the host is replaced,
  no old ancestor of that host can remain selected. Its group
  therefore retires as a whole. If the old logical page was itself
  a guest, neither of its own banks can have a live group: a group
  always includes its owner. Hence the next logical twin is safe in
  both cases. Abandoned output never changes the induction hypothesis.

This relies on a tree, not general shared descendants, and on the
absence of physical borrows after a call. It does not allow merging
pages, truncation, or reuse while an unfenced reader can still
dereference old addresses. [Path leases](path-lease.md) would be
a different cost. A logical consumer cursor is not a physical lease.

**Counterexample for unrelated paths.** Put L and R in L's first
bank. Change only L twice. Its second new version can now overwrite
R while the fresh parent still references R. Even detecting the
damage and refusing is a loss of service, not safe retirement.
This excludes blind reuse, **not** packing with a paid way to locate,
protect and free survivors.

## What is actually represented

Each root and child keeps its original logical pin shape plus ten
bytes: physical bank (`u64`) and offset (`u16`). Each Weft frame
also contains its own address, a one-byte child count and the child
addresses in link order. The ordinary compact body has the new
child lengths and digests. Parent checks cover the complete framed
child, including its address. A reader can validate one slice
without authenticating dead neighbours. Hearing that a bank was
written or seeing the right revision never establishes authority.

The bank image model uses byte vectors, not a new writer. It keeps
the old suffix of shorter writes. A write and subsequent full check
are priced separately. Recovery starts at the selected roots, stops
at older children and compares the changed paths with a fixed-size
seal over count, bytes and sorted descriptors. The model checks
changed fences and counts. Its input is the real, validated Keel
transition, not an alternative authority allowed to invent a root.
The [interruption tests](../../crates/reference/src/next/tree/tuck/survivors.rs)
change the selected references in memory; they do **not** test a
new filesystem journal, hardware atomicity or survival of power loss.
As in [Weft](weft.md#switch-and-recovery), a changed-set check is
not a scrub. An older descendant can be damaged without invalidating
that check. Access must still validate the exact selected slice; a
failed path cannot certify absence. The model does not replace Keel's
separate cold-open root and tip checks.

Only a checked parent or root supplies a member's location. Read
sharing lasts one publication. The host candidates and addresses
needed for changed paths die at the switch. The test separately
keeps a full oracle to compare every replaced node against its
original Keel contents, check for any overlap with selected banks,
charge space and walk the complete selected graph at the two phase
boundaries. Neither that walk nor the oracle supplies a missing link
to placement, lookup or recovery.

Per-owner state still grows: two 72 KiB slots per logical page,
128 pairs per extent, with actual use sensitive to sparse allocation.
Stranded space inside a selected shared block is bounded by 4 KiB
minus the live members. Retired tails are neither released storage
nor proof of erasure. A 64-bit bank number still allows at most
2^63 pairs. Before that or any [Keel limit](keel.md#growth-and-scope)
is reached, a successor would need versioned, wider locations,
checked subtree replacement and coexistence of old and new proofs
without changing the logical domain or resetting a cursor. Budget
the simultaneous copies and failed switches; refuse before overflow.
No such transition or deployment is established here.
