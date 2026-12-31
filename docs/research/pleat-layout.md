# A replacement differential, not a replay chain

[Frozen comparison](pleat-protocol.md) · [Record code](../../crates/reference/src/next/tree/pleat.rs)
· [Recipe](../../crates/reference/src/next/tree/pleat/recipe.rs)
· [Replay](../../crates/reference/src/next/tree/pleat/replay.rs)

Suppose a page has twelve rows. Change the seventh row, change it
again, then insert a new third row. A cold reader needs the original
base and the **last** differential. That recipe must describe both
the inserted row and the latest seventh-row value, at its new ordinal.
It never needs the first two edits. When a full replacement wins or
the next change would be the fourth against that base, write a new
full page instead.

## Which prior assumption changes?

* Kim, Whang and Song's [page-differential logging](https://dblab.kaist.ac.kr/Prof/pdf/Kim2010.pdf),
  §§4.1–4.5, compares against a full base, combines differentials
  and pays for mapping and tracking live entries. Use the single
  dependency, not the assumption that shared storage, liveness or a
  recovery scan is free. A direct address here deliberately gives up
  combining unrelated writes.
* Levandoski, Lomet and Sengupta's [Bw-tree](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/bw-tree-icde2013-final.pdf),
  §§II–III, separates logical pages from physical addresses, prepends
  deltas and consolidates. Here the parent itself carries the current
  address. Replacing a differential may repeat earlier changes. There
  is no concurrent mapping-table switch or epoch scheme in this test.
* [D028](../architecture.md#d028--one-verified-predecessor-never-a-dependency-chain)
  bound a dictionary to an earlier sealed payload. [Splice](splice-protocol.md)
  priced edits of a protected body. Here even an unchanged fence can
  accompany a **changed child digest**. The parent must distinguish
  that child. [Darn](darn.md) alternated slots and left the selected
  frame independently readable. A differential alone is not a copy.

## What the writer and reader know

The [Keel](keel.md) Paired store supplies real verified inputs and
intended new nodes. Replay starts from three fixed-size roots. The
trace says which logical page to examine, **not** where its new
representation lives. Only the selected root or a previously checked
parent supplies that address. The experiment checks representation
and price, not whether a separate query planner picked the right
leaf. The offline oracle cannot fill in a missing link.

Map Weft pair `p` to physical slots `3p`, `3p+1`, `3p+2`. Use the
same 72 KiB slot and 256-slot extent sizes. Child pins still have
64-bit revision and address, 32-bit length and a 32-byte digest.
Encode children first, substituting the actual new physical pins.
The complete record is:

| Bytes | Full | Differential |
|---|---|---|
| 36 | domain, revision, physical slot, body length | same |
| 1 | zero | age 1–3 |
| 52 | absent | checked full base pin |
| variable | compact node | target compact header, one tag per target item and literal items |

Tags 0–15 copy a whole canonical row or child link from the base
ordinal. Tag 16 supplies the literal item, including its lengths.
The 16-byte node header includes level and count. A replacement
at the same level pays for all target tags, including on copies.
Even with a useful base, choose a full image on ties. An alleged
base with a nonzero age is refused, not followed. A parent binds
the exact record including its recipe and base pin. Each successful
update in the model re-encodes to the original Weft bytes after
the independent comparison restores its original child pins.

**Lifecycle.** A logical home has either one selected full image
or one selected differential and its full base. Stage into the
lowest of the three slots occupied by neither. Different homes cannot
overlap. On full renewal both old records can retire after selection.
On a fresh split allocate another triple just for the new home;
the old home's first successor can inherit its base. No merge or
shrink is assumed. Copying an old parent requires the old parent's
bytes, **not** custody of every child it ever mentioned: only links
in the reconstructed current parent may be followed.

The model checks the full submitted record after staging and
reconstructs the intended node using the exact verified base already
fetched during that publication. It assumes immutable selected bytes
under the same exclusive owner. Cold reads and simulated restart
load that base afresh. Any missing or stale dependency is a refusal.
The [changed-path walk](../../crates/reference/src/next/tree.rs)
checks levels, counts and fences against the selected roots. A count,
byte total and digest of the sorted changed pins close the set.
Older subtrees stop the walk; it is not a full audit. The oracle
separately checks disjoint writes, each original node and end-of-phase
reachability. Its full map is not a production input.

## Failure and growth limits

[Tests](../../crates/reference/src/next/tree/pleat/faults.rs) overwrite
a staging slot partly, then completely with a different attempt at the
same revision. Neither selects that attempt. Over 33 versions of one
leaf the model drops the retired records at eight renewals and cold
reads still work. A substituted intact base, missing base, damaged
patch and a validly framed patch pointing to another patch all refuse.
A separate 64-commit real Keel fixture changes a hot key and a spread
of other keys, splits all three trees and checks the original pin
and the current value after reopen.

The model does not claim durability of the new layout. A physical
implementation would need protected intent, force, readback, atomic
selection, fencing, preservation of the old selection on failure
and tested retirement. An abandoned attempt still spends output and
possibly a check; the fault schedule is not folded into healthy
traffic as an invented failure rate. Old bytes in unused tails are
not erased. No borrowed physical readers survive a call. A concurrent
reader would need [separate lifetime protection](path-lease.md).

The space limit is three slots per live logical page plus extent
rounding, not three copies of the history. Global state in the model
is the chosen roots, revision and allocation watermark; transient
address and decoding work grows with the paths examined. A changed
path can require two records per node, not two reads for the entire
path. Age bounds successive **local replacements**, not elapsed time
or the lifetime of an idle base. The final complete triple ends at
`2^64−2`; the test rejects the next home. No wrapping, physical
erasure or tested format migration follows. Before any address or
[Keel limit](keel.md#growth-and-scope), a successor needs a paid
period of overlapping encodings and verified subtree replacement
without moving logical cuts, retry identities or consumer positions.
Refuse further admission rather than alias a live address.
