# Rank bridge: fixed prefix and independent suffix

**Result: the checked composite matched ordinary search on the generated
profile, including checked file presence, but did not beat the fully
covered index on query work.** A fixed prefix through transaction 3 and
an independently materialized suffix of 62 transactions joined exactly
for `latest` and `all` with adequate work limits.
[Frozen protocol](rank-bridge-protocol.md) ·
[test](../../crates/reference/tests/rank_bridge.rs).

## What ran

The test builds a real file-backed Store through 65 transactions and
checks a later transaction 66. The generated history includes a
nonmatching edit that changes an untouched score, an edit removing a
hit, a tombstone, a restore, an empty live value, ties across the split,
multi-term conjunction and 59 dense `red` documents. Prefix and suffix
contain postings by term, per-entity supersession chains, version
documents and per-transaction corpus totals. The suffix also records
the prefix-latest documents and tokens it supersedes. A query reads only
the queried term files, chains for matching entities, and documents for
the returned page; it never receives the Store or a full candidate copy.

Presence and absence are bound by per-file lengths and SHA-256 content
digests in an external manifest computed when building, covering all
part files including `meta.json` and `totals.json`. The manifest is
verified against its external pinned SHA-256 at open. A file expected by
the pinned inventory that is missing or changed refuses with `Gap`;
`latest_id` and postings never treat an expected missing file as empty.
Meta and totals are checked at open; queried postings, chains and
documents are checked on each access. The manifest is not trusted as an
unaccounted cold map: open reports its files, probes, read/resident bytes
and entries built.

Results agree with the ordinary full indexed path and a separate
uncovered authority scan at cuts 2, 3, 4, 5, 6 and 65, for `latest` and
`all`, across 398 score components. Paged comparisons cover page
continuations; reopening gives identical results. Across 66 transactions
and 83 events, 4 exact retries preserve outcomes. A late transaction 66
leaves the pin at 65 matching; the unextended suffix refuses cut 66.
Rebuilding the suffix through 66 restores agreement.

## Work and cold startup

Bridge `examined` counts examined posting entries, chain entries and
loaded documents. Native Store `examined` counts are a different
denominator and are not treated as equivalent; they are listed only for
context.

| Case at cut 65 | Bridge examined | Postings | Chains | Docs | Bytes | File reads / probes |
|---|---:|---:|---:|---:|---:|---:|
| Selective `zephyr` (`latest`) | 3 | 1 | 1 | 1 | 302 | 3 / 5 |
| Dense `red` (`latest`, rows 20) | 159 | 68 | 71 | 20 | 12,965 | 93 / 156 |

`zephyr` passes at bridge limit 8 and refuses at limit 2; `red` refuses
at limit 8 and passes at limit 10,000. Native index counters were 1 and
68; the authority scan counter was 81. Thus this profile shows no paid
query improvement over the covered index. A bounded eight-examination
scan of the 62-transaction tail covered only 8 transactions, leaving 54
and refusing.

Cold startup read 6 files through 6 probes for 35,261 bytes, retained
26,426 resident manifest bytes and built 178 manifest entries. Work
limits charge whole JSON lengths read before an examined refusal:
refusing dense `red` at limit 8 examined 8 postings and read the complete
5,634 bytes of the two red posting files (2 file reads, 2 probes, zero
chains/documents). Selective refusal at limit 2 examined 2 entries and
read 146 bytes.

## Construction and manifest work

Prefix construction wrote 3 transactions, 13 events, 16 postings and 13
entity chains (33 files, 4,632 bytes); its manifest scanned/hashed those
4,632 bytes, hashed 33 entries, wrote 1 manifest file and 4,978 manifest
bytes. Suffix construction wrote 62 transactions, 68 events, 68
postings and 67 entity chains (145 files, 28,630 bytes), reading 10
prefix files / 1,071 bytes in 72 probes while materializing 6
invalidations and removing 5 prefix-latest documents (6 tokens); its
manifest hashed 28,630 bytes over 145 entries (1 file, 21,448 bytes).
Extending through 66 rewrote 63 suffix transactions / 70 events (151
files, 29,450 bytes; manifest 22,390 bytes over 151 entries).

## Required counterexamples

The untouched `m/keep` version kept the same identity, but its exact
score changed from `68/124` to `64/116` after a nonmatching suffix
insertion. Reusing old totals gave `68/124`, which is wrong. Naive
merging of independently ranked prefix and suffix latest lists produced
7 hits at cut 4 instead of the correct 3, including 4 suppressed prefix
hits (`edit/hit`, `tomb/hit`, `empty/live`, `restore/hit`), while `all`
retains them. Ties `tie/a`, `tie/b`, `tie/c` share exact scores and
order by entity.

Inventory negatives all refuse: deleting the only suffix posting for
`zephyr`; deleting the suffix chain for tombstone `tomb/hit` (which would
otherwise resurrect its prefix `red` hit); changing a remaining suffix
`red` posting; tampering with the external manifest while retaining its
pin; using a non-genesis prefix starting at transaction 2; missing a
document; changing the suffix boundary to start at transaction 5; and
querying cut 66 after only covering 65. Pin 65 and the extended suffix
still match.

## Residual assumptions and limits

The external manifest pin is trusted: an actor able to replace both the
manifest and the pin is outside this check. Expected absence comes from
the pinned inventory, not a scan of the directory; unexpected untracked
files are ignored. Meta, totals and the manifest are verified at open;
a damaged or missing file that is never queried is detected only when
accessed. Resident bytes report retained raw manifest bytes, not
allocator, parsed-map or OS-cache overhead. This is one synthetic
single-host semantic and logical-work test, supporting only `latest` and
`all`, whole-file JSON materialization, trusted local files and no
authorization. It makes no hardware-timing, writer-latency,
concurrent-service freshness, recovery-time, physical-scale or deployment
claim. No engine code changed and no production or qualification
inference follows.

## Reproduce

From Labs, with a fresh `TMPDIR` (same in Nushell and Bash):

```sh
cargo test --locked --offline -p qoredb-reference --test rank_bridge -- --nocapture
cargo test --locked --offline --release -p qoredb-reference --test rank_bridge -- --nocapture
cargo clippy --locked --offline -p qoredb-reference --test rank_bridge -- -D warnings
```

The test emits one compact `QOREDB_RANK_BRIDGE` line after a leading
newline with `protocol_sha256`
`5d419337821d8723c4bfdcef89d28a29d9783010d33ebfc88a9a042807fcc844`,
`schema`, `synthetic:true`, `hardware_timing:false`,
`qualification_evidence:false`, `promotion:false` and
`deployment_authorized:false`. Debug/release output was identical.
