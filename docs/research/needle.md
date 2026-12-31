# Needle: one proven miss creates a forward diversion

Question: can a scoped high-24-bit arena use the actual negative page
as the forbidden set for a [Twine](twine.md) predicate, append
only forward edges, and put unrelated new names into one immutable pack
without rewriting any old page or reading the whole arena? **Yes in the
bounded file trial.** The trial is synthetic and does not establish
physical durability, independent custody, a deployment or an engine
format.

[Protocol](needle-protocol.md) ·
[File trial](../../crates/reference/tests/needle.rs) · [Replay](needle-replay.md)
· Labs `78fcea9f`.

## What a lookup and append do

The 16 B name splits into a 3 B prefix and an exact 13 B suffix.
The arena key is a separate scope byte followed by the prefix.
A 512 B membership block has an 8 B header and 24
slots of `13 B suffix + 8 B u64 ordinal` (504 B). A 512 B base page
is sorted and dense; base cuts name the first suffix of each page.
The route file holds the base cuts, live page pins and one pinned rule
file. Each rule is `source page id, 337*a+value, destination page id`
(12 B; 16 B rule header, at most 64 rules). Old pages are immutable.
An append batch is up to eight entries in one arena; every input is
absent on the prior cut and independently re-derived from the selected
real files and authoritative capsules; all new rules point at one
brand-new mixed pack and old rule records keep their original priority.
The predicate evaluates the 13 bytes as coefficients by Horner
at `a` modulo 337, chooses the first `a=0..336` differing from every
occupant of the terminal source page, and stores `337*a+value`.
There are at most 24 occupants and a nonzero difference of degree at most 12 has
at most 12 roots, so `24*12=288 < 337` leaves 49 slack coordinates.
Lookup selects the base page by cuts, follows the **first** matching
outgoing rule in oldest-first priority, and reads only the terminal
page for an exact membership check. A nonmember may
follow a false edge; a stale negative is never released. A hit reads
the sealed 96 B ordered answer and checks its exact name and scope.

Why it works: an old member either took an earlier edge which still
wins, or stopped on a page where every new outgoing predicate excludes
it. Each new name reaches its original terminal page before any new
test can affect it. If another rule in this batch matches it first,
the destination is still the same. [Lookup](../../crates/reference/tests/needle/lookup.rs)
makes one chronological pass because a destination cannot become a
source until a later publication. [Validation](../../crates/reference/tests/needle/validate.rs)
independently traces each name from the old cuts, checks the source
page, priority, input positions and candidate pack, then also compares
the canonical reconstruction. A forged rule pointing from a different
valid page is rejected even if it doesn't match any member there.

Empty arenas bootstrap directly to a dense base. If appending would
exceed 64 rules or 64 live pages, a checked local fold materializes
just that arena into a new dense base, resets only its rules, and
retires its old pages, route and rule files. The ordered answer tape
and positions are never rewritten. Arenas are limited to 64 and the
store to 1,024 live pages and 1,024 rules globally. Per-arena
footprints update the totals at selection without consulting other
arenas. These bounds are local safeguards, not a growth strategy.

## Ordinary work and controls

The reused Tenon/Shoal fixture has 107 rows, two scopes, 16 shared
suffixes across scopes, 8 nonwrites, 33,688 payload bytes and heads
32/20. All 107 name hits, 107 ordinal replays, cross-scope equal
suffixes, fresh negatives, 107 exact retries (zero writes) and 107
changed-intent refusals passed. Decision 52 was a miss for an old
reader and a stale-selector refusal after the read-only publication,
then a hit for a fresh reader.

| Ordinary 107 decisions | Count / bytes |
|---|---:|
| Batches (one fold occurred) | 107 |
| Logical inputs / rules | 107 / 105 |
| Page writes / readback | 110 / 56,320 B each way |
| Rule writes / readback | 108 / 31,896 B each way |
| Route writes / readback | 108 / 106,316 B each way |
| Tape writes / readback | 107 / 13,696 B each way |
| Retired files / bytes | 276 / 168,592 B |
| Failed earlier Twine coordinates / max | 107 / 4 |
| Predicate evals / lookup rule tests / matches | 5,000 / 3,238 / 320 |
| Inspected rule records in routing walks | 12,795 |
| Validation sets / pages / members / rules | 108 / 110 / 171 / 105 |
| Largest old + new replacement bytes in one submission | 38,730 B |

The ordinary-work counters include the decision-52 lookup checks,
one automatic fold and validation. Predicate counters cover rule
construction and routing, not CPU in the independent verifier. These
are file and logical field counts, not host memory or device timing.

After the 107 decisions the two arenas had 30 and 16 live pages (46
of 1,024; 978 remaining), 27 and 15 rules (42 of 1,024; 982
remaining), 3 and 1 base pages, and 62 of 64 arenas remained. Retained
trusted state was **4,487 B**: two route pins including counts (168 B),
107 answer pins (4,280 B), 8 B arena keys and 31 B scalars. The
trusted gate keeps no rules. Reopen kept this gate, including its
policy and reservations, and checked the ordered lengths without
reading membership or answers. Discarding all derived state and
then loading both present arenas cost **2,388 B**: two routes
(1,852 B) and two rule files (536 B). They can load independently.

From these loaded views, 107 hits read 107 membership pages and
107 ordered answers. Two populated misses read two pages and no
answers. Neither set reread the directory. The hits still visited
2,697 rule records, tested 571 predicates and followed 59 edges.
The noncached submission path pays for metadata and repeated
validation reads: **830** membership reads in the ordinary run.

The explicit shared-page control filled three distinct base pages
(24 slots each), then added one new entry from each source in one
batch. Three rules pointed at **one** new 512 B pack with 3 slots;
all three old page files were byte-identical afterwards. The private
per-source control would write 3 pages (1,536 B, 69 unused slots),
so the shared pack saved 2 pages / 1,024 B. This comparison only
counts the membership outputs. The shared switch also wrote 255 B
of route, 52 B of rules and 384 B of ordered evidence, read back
each output, and read nine membership pages including validation.
Folding the 75 members
wrote 4 dense base pages (2,048 B), retired 6 files, wrote no tape
bytes and left the last page at 3 slots.

## Faults, folds and limits

Revocation denied readers/writers, old readers stayed refused after
regrant, stale writers returned `stale-writer` and stale proposals
`old-proposal`. Missing page/rule/route gave `miss-page`/`miss-rules`/
`miss-route`, damage gave `*-proof` or `tape-seal`; ordinal replay
worked without route evidence. Re-sealed probes wrote nothing before
selection and refused with `wrong-input`, `wrong-page` (omission and
wrong position), `wrong-rules` (bad edge), `wrong-source`, `diverted-member`,
`priority` and `wrong-route`. Before-switch recovery rolled back three
abandoned files (889 B) and truncated 128 B of tape; after-switch
refused a missing seal, bad seal, missing new page and a missing or
damaged unchanged source of a new edge, then validated 1,577 B,
retired 2 old files (377 B), and fenced the old reader while
the fresh reader hit. `ninth` reserve/submit, a nine-member group and
release underflow were refused with zero writes.

Three repeated folds of arena `01 01 55 55` ran with arena `02 02 55 55`
withheld: zero reads of the other arena, unchanged other route pin
and files, ordinal replay while withheld still worked. Tape bytes and
answer positions were unchanged, cuts were recomputed across two
dense pages, a pre-fold proposal was refused, and a lagging replay
returned the old ordinal without writes. The identical full 128-bit
ID in scopes 1 and 2 remained distinct. All-zero and all-one full IDs
both survived, as did the two extreme suffixes in arena `02ffffff`.
The maximum coefficient 113,568
was accepted and `a=337` refused.

A multi-hop key followed base -> pack 1 -> pack 2 -> pack 3 in 3 hops
and hit exactly with all three preceding page files withheld.
The two earlier keys hit in 1 and 2 hops. One- and
two-hop false-edge nonmembers returned negative with zero tape reads.
A missing terminal page on a would-be miss refused. A fold
invalidated the loaded view and collapsed the key to 0 hops, one base page, no packs and
no rules with positions unchanged. The Twine geometry check verified
the finite-root and page bounds for high bits 16/24/32/40 and
6/8-byte ordinals; the 24-bit, 8-byte case is 24 slots, 504 B, degree
12, 288 max roots, 49 slack. Hard inputs differing in disjoint
coordinates passed.

The [separate capacity test](../../crates/reference/tests/needle/capacity.rs)
filled 1,024 rule slots with 1,023 pages. A new rule refused.
One more arena used the last page without a rule. Another page and
a 65th arena then refused. No refusal wrote data or advanced the
generation or ordinal. Folding one arena freed 58 pages and 64 rules.
The retried admission took position 1,089 and all 1,089 decisions
replayed both directions after reopen. This arm has separate meters.

## Limits and what this does not show

Every append rewrites that arena's bounded rule file and route file;
the route file grows with base cuts and live page pins until a fold
resets it. The measured route/rule write bytes above are file-level
bytes, not field-resolution publication costs. The rule record is
12 B with explicit endpoints, not the hypothetical eight-byte stream
in [Loom](loom.md). Each local page number is a checked `u32`.
The ordered file stops before `u64` byte-offset wrap. A real
installation still needs a paid, checked split and rollover before
any limit. Answer seals are deterministic SHA-256 seals from Tenon's
codec backed by in-process pins, not signatures; losing the trusted
selection is not recovered. Only bounded local folds, an in-process
gate, temporary files and synthetic rows were tested. No application
payload, multi-client concurrency, crash power loss, independent
custody, compaction of the answer tape or engine change is claimed.

Report: `QOREDB_NEEDLE` schema `qoredb-reference/needle/v1`,
protocol SHA-256 `36961c0e1e153ab8164a9530361e4a5729b7612c98543f19044219979f7baf26`,
`promotion`, `qualification_evidence`, `deployment_authorized` and
`hardware_timing` false, `synthetic` true. Check verdicts:
`protocol_cases`, `stale_miss_refused_at_52`, `diverted_member_refused`,
`resealed_omission_position_edge_refused`,
`interruption_recovery_both_sides`, `withheld_other_arena_isolated`,
`equal_suffix_scopes`, `multi_hop_lookup`, `false_edges_negative`,
`shared_page_control`, `dense_control`, `ninth_refused`,
`cold_refill_verified`, `write_readback_equal`, `twine_hard_inputs`
true; 107 ordinary, 9 fault, 36 fold and 7 multi-hop rows verified.
