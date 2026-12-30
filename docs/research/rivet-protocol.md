# Rivet: is chronological rank needed in the answer?

Labs `08732f73`, 2026-12-30. [Tandem](tandem.md) granted the final
set before encoding an address. Instead issue it at arrival. Preserve
the ordinary authoritative decision; this is an archive experiment.
[Inlay](inlay.md) spent 18 B per entry, 28 per page. If an endpoint
is known exactly, its opposite half plus a six-byte ordinal costs
14 B. That permits **36** records, past [Crowding's](crowding.md)
fixed-input change at 30. Do not assume the same access or duty.

* In one domain split the full 128-bit name into two labeled halves.
  A forward lookup knows both endpoints. Place the member at one,
  storing the entire other half and the absolute nonzero ordinal.
  No fingerprint. Use 512 B sealed pages (8 B token, 36 slots);
  bind side, scope, occupancy and page identity externally.
* At issue write the chosen half and side into the ordered answer.
  Keep the 80 B fields of [Recompose](recompose.md), using a previously
  zero high bit of the tested conflict encoding for side. No future
  names, sorted set or hidden per-name map at issue or lookup.
  Replay via the chosen token and the **ordinal itself**. On the
  first move to the other endpoint, publish the missing half at
  a deterministic ordinal address. A 512 B correction page holds
  a presence mask and 63 halves. Once set, a correction never
  changes, even on a move back. No indirection chain. Check every
  old tape byte and both directions after moves.
* Use actual temporary files, two-slot publication and a trusted
  local gate. Keep the front and eight-position admission limit.
  Reuse the 107 ordinary branched decisions and a separate generated
  collision case with a small logical page limit. Implement a bounded
  alternating-path relocation or refuse before selection. Exercise
  repeated moves, a path beyond reserve and a nonorientable graph.
  Distinguish inability to place from permission to forget an ID.
* Reopen without the builder. Check old and new answers by ID and
  ordinal, changed intents, fresh negatives, suffixes reused in other
  scopes, read-only decision 52 at unchanged event heads, lost reply,
  revocation, stale installation, interruption before and after
  selection, missing or damaged selected data, re-sealed substitution,
  old pins and withdrawal. A trusted selector must bind all covered
  bytes; a rebuilt checksum is not coverage. Charge touched pages,
  tape, corrections, lookup reads, directory, validation, simultaneous
  copies and abandoned work separately from oracle checks. State
  every cap, full scan and condition for continued growth.

Prediction: a correction can keep replay bounded without rewriting
old answers. Stop on a bad release, unbounded proof, ninth position,
capacity failure or unpaid work. Compare [choice pressure](vise-protocol.md)
and [shared costs](ballast-protocol.md). Emit `QOREDB_RIVET`, `schema`,
`protocol_sha256`, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized` false. Match compact
JSON across debug/release. No ordinary format or production change.
