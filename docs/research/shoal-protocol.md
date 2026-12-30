# Can unrelated insertions share one membership write?

Labs `bff20b5b`, 2026-12-30. [Slot](slot.md) failed at 2 PB on
ordered 512 B updates; even ideal aggregate coding left at most 53 B
per incoming name with the separate temporal read and audit.
[Line sharing](line-share.md) did not allow coalescing. Keep the
ordinary durable decision, branch identity and exact retry semantics.
Test **unordered** membership pages, keeping outcomes in append
order. Nothing from the archive may protect an earlier ACK.

[BOA/BOT](https://doi.org/10.4230/LIPIcs.ICALP.2018.39) motivates
separating buffered hash placement from lookup navigation.
[Ribbon](https://doi.org/10.1145/3785417) motivates charging the work
to finish the retrieval function, not treating an inserted equation
as a usable label. Use the existing [three-cell map](run-labels.md)
as a control, not a claim to new hash primitives. A [grouped
file](../architecture.md#d035--group-physical-files-without-merging-ranges)
is not a checked route.

## Local publication boundary

* Generate exact scoped outcomes including non-writes, shared IDs on
  two branches, a lost ACK and changed intents. Use Slot's 16 B names,
  8 B ordinals, 21-slot pages and immutable 104 B capsules or the
  same logical widths. Keep a bounded protected front. Coalesce
  unrelated arrivals within an identity shard, not sorted leaves.
  Build a paid resident page label per shard. A lookup must not
  scan runs, use a hidden all-ID table or use a label as an answer.
  Check the full name at its single candidate and the bound capsule
  on a hit. No capsule read on a miss. An incomplete, stale or
  unauthorized view refuses; prove that every member is routed.
* Actually serialize and reopen selected data after discarding the
  builder. Independently compare against ordered replay. Append
  multiple batches, including a dispersed stream and a hot shard.
  Grow or split a shard repeatedly and keep earlier unaffected
  pages; no whole-history rebuild per insert. Exercise a full front,
  unfinished staging, retry after failed publication, a stale owner,
  in-flight negative at a read-only handoff, removal or corruption,
  a validly resealed omission or wrong label, revocation/regrant,
  a held reader and prospective 8-versus-9 unresolved admission.
  Name the finite address/seed limits, growth of resident or persisted
  state, verification, discarded work, cleanup and cold-start work.
  Do not present a refusal as availability. The experiment models
  a trusted serial publisher, not new consensus or hardware.

## Single budget for coalescing and routing

* Fix `M` disjoint shard homes, no output sector mixing unrelated
  homes. Permit arbitrary internal packing, order, split and flush
  timing. Charge a front of at most `H` unplaced names at any time;
  no free stash. Give away every other buffer cost before claiming
  an exclusion. Send distinct arrivals cyclically through all
  homes. Count the name-time a batch of `k` distinct first writes
  must spend waiting, including the allowed leftovers. Derive a
  necessary output floor over one week and check it against exact
  offline optima on small schedules. Contrast clustered arrivals,
  strongest offline choice and a causal flush rule. Vary the buffer,
  check the failing neighbor and expose the lifetime growth rule.
* At 2 and 10 PB use the same [slot ledger](slot.md#charge-both-planes-once),
  180,100 new names/s, 21 slots, 104 B capsules, one hot day, seven-day
  repair, monthly audit, 3× ranges, 20% reserve and 2,048 GB total
  resident. Include the actual impact of a one-probe route, and
  compare with and without the additional direct temporal access
  and audit. Keep the strongest matched placement, adverse loss,
  readback and all earlier obligations. Compare one and four copies
  of the explicit label maps. Even grant one ideal fixed-width page
  number per member with free headers, local addresses and perfect
  packing. Allow unequal shard sizes. Compare against a second
  direct probe and [the unrestricted case](youngest-protocol.md).
  Distinguish this representation from succinct alternatives.

Prediction: a checked map permits exact coalescing, but small local
maps force too many shard destinations under dispersed traffic. Stop
on a stale result, false absence, unbounded backlog, ninth unresolved
position or missing joint margin. No training on this generated
example. Emit `QOREDB_SHOAL` and `QOREDB_SHOAL_PRICE` with schema,
`protocol_sha256`, `synthetic:true`, and `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized` false.
Require identical compact JSON in debug and release.
