# Darn: a sparse write, a complete page

[Protocol](darn-protocol.md) · [Rust API](../keel-engine.md#bank-write-policy)
· [Map](../../crates/reference/src/next/banks/darn.rs)
· [Writer](../../crates/reference/src/next/banks/writer.rs)
· [Measured trade-offs](darn-cost.md) · [Replay](darn-replay.md)

The important difference between two adjacent versions is not
necessarily the difference between the new version and the bytes
about to be overwritten. [Weft](weft.md) alternates the physical
slot for a page. Once both slots have been used, in an uninterrupted
run **the target is two local versions behind**, not one. Its age in
global transactions can be much greater.

The [five-way comparison](darn-cost.md) cut index writes by 56.8%
against whole Weft pages. It also added 1,841 write spans, enough
to reverse the win when charged in 4 KiB units. Keep the writer
as an opt-in comparison, not a default for existing stores.

## A transfer from graphics, with a different safety rule

Khronos's [`EGL_EXT_buffer_age`](https://github.com/KhronosGroup/EGL-Registry/blob/main/extensions/EXT/EGL_EXT_buffer_age.txt)
(Overview and Surface Attributes) describes tracking damaged regions
across frames to restore a recycled drawing buffer. In intermittent
computing, [de Winkel et al.](https://doi.org/10.1145/3411839),
§§3.3 and 4.3, distinguish double-buffering from differential
checkpointing. Neither supplies Keel with a trusted age oracle after
a process dies. The transfer here is the choice of bytes to try,
**not** evidence that omitted bytes are correct.

Unlike [Shuttle](shuttle.md), Keel does not need a before-image to
restore what a reader sees. Unlike [private clone repair](../architecture.md#d036--patch-private-clones-never-published-pieces),
it does not need filesystem cloning. There is no
[catalog redo chain](../redo-compaction.md) to follow on a read.
Both banks remain independently addressable. Only the bank bound
by the selected path is an authority.

## What is written

For compact page bodies `X` and `Y`, set a bit in `D(X,Y)` for
each stripe in **Y** with any differing or newly exposed byte.
Equal prefixes on shrink need not mark their discarded tail.
Regrowth marks the exposed stripes even when the extended bytes
are zero. Stripes are 64 B starting at body offset zero. Bits
0–222 cover individual stripes; bit 223 covers the rest from
body byte 14,272. Out-of-range bits must be zero. The 28 B
little-bit-first map follows the 36 B domain, revision, address
and length binding. The new 64 B header is always included in a
predicted write. Parent pins cover the complete frame. The largest
Weft compact internal node, 66,640 B, still fits one 72 KiB slot.

Suppose `A` is retired, `B` selected, and `C` proposed.

1. Use the checked read of `B` that the path-copy builder already
   needs. It holds `D(A,B)`. Compute `D(B,C)` from those exact
   body bytes. This latter map, **not their union**, goes in `C`.
2. Write stripes in `D(A,B) ∪ D(B,C)`, clipped to `C`. A skipped
   byte of `C` exists and is equal in `B`, and therefore also
   exists and is equal in `A`. This argument does not require
   consecutive global revisions. The first image in a pair is
   written in full and treats every present stripe as new.
3. Merge adjacent ranges and gaps that would submit two changes
   to the same 512 B sector. Charge the intervening bytes. Do not
   infer physical sector atomicity from the span size.
4. Force the touched extent, then compare **all** bytes with `C`
   and verify the digest. A mismatch in a written span fails.
   A mismatched skipped region can be repaired once from `C`.
   Combine the corrections per extent, force it again and check
   every corrected frame in full. A second failure fences the
   handle. Nothing becomes visible before the normal root switch.

An unselected write can destroy the premise that the twin still
holds `A`. In particular, a process may write the entire candidate
and exit before selection. The new writer neither trusts that
attempt nor scans abandoned pages. Full readback detects any
unaccounted change on reuse. The two verified payload copies,
`PENDING`, the changed-page manifest, the `CURRENT` switch, retirement
and the eight-decision limit all remain. A reader follows a single
checked path without replaying a patch. A damaged **selected**
image is never repaired by guessing that a twin is valid.

The mapping is per page, not per transaction or extent. Only the
first replacement of an old page inherits its pair. A split writes
fresh siblings in full. The [builder](../../crates/reference/src/next/catalog.rs)
retains predecessor bytes only during tree updates and records
the source map for each reused pair until publication. It does
not cache every guarded lookup. Old framed input is separately
bounded at 96 MiB in addition to the existing 96 MiB staging
limit. The per-call map list is bounded by the 16,384-object
publication limit. These counts exclude decoded nodes, allocator
overhead, scratch ranges and temporary readback buffers.

## Trying to break it

The [small independent model](../../crates/reference/src/next/banks/darn/tests/histories.rs)
enumerated all 625 four-image histories over five page shapes.
It checked 2,500 differences and 1,875 clean switches, including
375 unchanged transitions. A byte oracle found no missing changed
bytes. In a separate abandoned-content challenge, 315 of 1,875
attempts needed corrective spans. All 1,250 injected corruptions
of a skipped byte were detected. Dropping the previous map loses
an old change; substituting a recent global map failed in two
of three explicit placements. These fractions are fixtures,
not estimates of incident frequency.

The [real interruption test](../../crates/reference/src/next/banks/tests/stale.rs)
changed the last address in a ten-pack leaf. Another process then
changed the first and died before selection. The next writer
changed the last again, at the **same revision number** as the
abandoned attempt. Its prediction omitted stale bytes near the
beginning. Readback forced a correction, exactly one additional
extent sync and two complete verifications of the page. The first
pack never moved in the visible store. A separate check corrupted
one skipped byte in each of two pages. The two one-byte repairs
shared one extra sync.

Child exits covered the repair plan, a torn correction, after
writing, syncing and verifying it, and after selection. Tests
also deliberately damaged a newly written span and a correction
before verification; the operation returned unknown outcome and
the handle refused further service. Restart retained the last
selected root. A separate cold-open test rejected damaged root
map bytes and damaged data after an interrupted switch.

**Opening is not a full audit.** Recovery checks the roots, tip
and any selected pending change set, not all retained descendants.
In a 32-decision test a damaged earlier request leaf did not prevent
opening or reading the tip. Both a hit and a would-be miss through
the damaged path returned corruption and fenced the handle. These
are real process exits and deterministic file perturbations, not
host power cuts or a proof against malicious storage.
