# Score bands: exact grouping by frequency and length

**Result: the bounded score-band model matched the ordinary Store, an
independent logical rerank and the short-page/full-enumeration controls for
exact components, identity, ties and paged cursors.** A repeated-score first
page parsed 8 of 41 members in 19 model work units against 45 covered-index
examinations; an adversarial distinct-input term enumerated all 23 groups for
8 rows (39 units) against 23 covered-index examinations, giving the advantage
back. [Frozen protocol](score-bands-protocol.md) ·
[test](../../crates/reference/tests/score_bands.rs).

## What ran

The test builds a real file-backed ordinary Store through 65 transactions,
then publishes a late transaction 66. Transactions 1–3 are a prefix; the model
is reopened from serialized state and extended by 62 incremental transactions
(4–65), then by transaction 66. The history includes a nonmatching replacement
(`edit/red`), deletion (`tomb/red`), restore (`restore/red`), empty live value
(`empty/red`), changing corpus totals, same-class ties (`tie/a`, `tie/b`,
`tie/c`), a cross-group rational tie (`z/a` and `z/b` in a separate fixture),
a 39-member dense repeated class (`red`, frequency 1, length 1), 23 singleton
adversarial classes (`adv`, different lengths), and multi-term conjunction
(`alpha beta`). The model stores ordered members in groups keyed by term,
view and exact `(frequency, length)`, with per-cut corpus totals, entity
history, version documents, transaction logs, append-only term keys and
immutable per-cut group snapshot files. Group changes rewrite only touched
groups; queries recompute every group's exact score from the selected cut's
totals and never cache winners.

## Manifest binding and trust

Every update appends a paid record to `manifest.jsonl` (one append per
transaction, never a full manifest rewrite): transaction
digest, document digests, entity-state digests, ordered key publications,
ordered per-group publication cuts with byte length and SHA-256, totals
digest and metadata digest. `Model::open` requires an external manifest
SHA-256 pin held outside the model files. It loads and validates the
append-only manifest into an in-memory map, checks its digest against the
pin, checks metadata against its published digest, validates coverage and
key/group consistency against metadata, and verifies every published group
snapshot's length and digest at cold admission. That cold check read 217
group files / 109,080 bytes and is billed in startup (219 files / 197,034
bytes / 219 probes including manifest 87,674 bytes and metadata 280 bytes).

Queries binary-search the selected publication cut in the in-memory ordered
group publication list and open that exact path; no directory file found by
`read_dir` ever chooses a fallback version. Missing newest, middle or
suppressed/empty snapshots therefore refuse rather than returning an older
or removed membership. Runtime header parsing still checks view, frequency,
length, count and truncation; totals, entity state, transaction logs and
returned documents are verified against their manifest digests using the
bytes already read on access. After cold admission, immutable group bytes
are trusted except for the parsed header and count checks; per-query work
does not re-verify unchanged group bytes or re-read the manifest. Term keys
are compared as an ordered publication list against the in-memory manifest on
each queried term; deletions and omitted key lines refuse.

## Correctness and controls

The model matched the covered Store index, Store authority scan
(`scan: true`, the rank-bridge control), an independent transaction replay
(the branches-style oracle), and an equally grouped full-enumeration control
across 107 model calls/pages and 492 checked hit components, cuts 2–65 and the
late cut 66, both `latest` and `all`. Checks include exact score numerator and
denominator, version identity/body, order, corpus documents/tokens, page
continuations, reopen equality and cursor repeats. `alpha beta` is handled by
a paid exact fallback over all stored transactions (83 versions, 65 files);
it is not answered from single-term groups. A small fallback cap refused after
one file and 3 versions with bytes charged. Unsupported selectors (`oldest`,
etc.) refuse.

| Case at cut 65 | Model examined | Groups / members parsed | Covered index | Authority scan | Full-enum control |
|---|---:|---:|---:|---:|---:|
| Selective `zephyr`, 20 rows | 5 | 1 / 2 | 2 | 83 | — |
| Dense repeated `red`, 8 rows (41 hits) | 19 | 3 / 8 | 45 | 83 | 52 (41 members) |
| Adversarial `adv`, 8 rows (23 hits) | 39 | 23 / 8 | 23 | 83 | 54 (23 members) |
| `alpha beta` fallback, 20 rows (1 hit) | 83 | 0 / 0, 65 files | 3 | 83 | — |

Model `examined` is its own logical denominator
(`groups_enumerated + members_parsed + docs_read + policy_versions +
fallback_versions`); Store `examined` counts are shown separately and are not
equated with model counters. `members_parsed` counts parsed member lines,
including skipped denied and cursor-skipped lines. `bytes_read` counts logical
bytes of headers, parsed member lines and whole files; `BufReader` readahead
from the OS is not counted. Term-key parsing and publication comparisons
are separate counters, not bounded by `examined`; the query still reads
the whole key file for that term. Small caps refused rather than truncating:
selective limit 2, dense limit 8 (3 groups, 3 members, 2 docs), adversarial
limit 8 (8 groups), fallback limit 3. An empty group was enumerated and
charged in the `alpha` probe (7 units including 2 parsed members and 2 docs).

For the eight-row `red` page the reader parsed six term keys and
made nine publication comparisons in addition to the 19 examined
units. The corresponding `adv` costs were 46 and 23. Logical bytes
were 2,193 and 5,728 respectively. Reducing member visits did not
bound the cost of enumerating classes or reopening the history.

## Maintenance, state and growth

Prefix construction wrote 3 transactions, 15 events, 26 groups and 96 files
(23,707 bytes), including 4 manifest appends / 92 entries / 10,963 bytes.
Extending through 65 wrote 62 transactions, 68 events, 673 files (241,959
bytes), touched 185 group snapshots, read 81 prior snapshots, and rewrote
1,816 group members; it appended 62 manifest records / 611 entries / 74,585
bytes without rebuilding the manifest or full suffix. The rank-bridge-style
suffix-rebuild control replayed 1,953 transactions (2,324 events, 2,599 term
entries, 372 removals) over the same window. The late transaction touched 6
groups and 88 members, wrote 18 files, and appended 17 manifest entries.

Retained state at cut 66 was 530 files / 257,521 bytes: 1 manifest file
(87,674 bytes, 720 entries: 134 groups, 217 group publications, 134 keys over
15 terms, 79 entity states, 85 documents, 66 transactions, 66 totals, 67
metadata digests), 66 per-cut totals, 66 transaction logs, 85 version
documents, 79 entity history files, 15 term key files (7,353 bytes), 217
group snapshot files (109,080 bytes), and metadata (280 bytes), with 67
current latest groups / 106 members, 67 current all groups / 112 members, 2
current empty groups and a largest group of 44. Transient startup cost
includes the 197,034-byte cold admission read above. Per-cut totals/logs/
documents, versioned group snapshots and manifest append records grow with
cuts and retained pins; term keys grow with distinct classes. Touched-group
copy-on-write rewrites the affected group's members per update, so dense-
class maintenance grows with that class's size, and empty snapshots are
retained and charged.

## Required counterexamples and refusals

- A shortcut that removes an old latest match only when the replacement also
  contains the term returned 3 suppressed hits (`edit/red`, `empty/red`,
  `tomb/red`); the correct latest view excludes them and `all` retains their
  versions. Reusing cut-3 totals for `keep/nonterm` gave `80/145` against the
  current `1432/2018`.
- Denying `bulk/010` at cut 65 removed it and changed untouched `tie/a` from
  `1432/2018` to `1428/2010`, matched an independent replay, and refused the
  old open-policy cursor. Denying `restore/red` matched the `all` replay.
- Denied-tail continuation checks: `zephyr` rows 1 with `select/zephyr` denied
  returned one item and no continuation after parsing 2 members (including
  the denied tail). `red` rows 39 with lower-band members `restore/red` and
  `conj/both` denied returned 39 items and no continuation after parsing all
  41 members. No spurious empty continuation was emitted.
- Fail-closed negatives all refuse: missing totals, term keys, omitted key
  line, missing published group (newest and middle with earlier/later still
  present), missing transaction, missing metadata, missing manifest, wrong
  manifest pin, tampered manifest, changed metadata digest, changed/cold
  verified group digest, missing cold group, missing suppressed/empty group,
  wrong-scope header, truncated header, changed totals, missing/changed
  policy state, denied unknown entity, unsupported selector, and tampered,
  wrong-query, wrong-cut and wrong-policy cursors. Cut 66 before publication
  refused with `Coverage{66,65}`. Pin 65 still matched after publication
  and a fresh open at cut 66.

## Limits

This is a local serialized synthetic model, not engine code. The external
manifest pin is trusted: an actor able to replace both manifest and pin is
outside this check. Group contents are verified once at cold admission and
then trusted as immutable; header/count checks still run on access, and
totals/entities/documents/transactions are digest-checked against the
manifest using bytes read on access. Policy adjustment scans denied
entities' stored histories and refuses unknown or missing state; multi-term
conjunction pays a full transaction-log fallback with digest checks;
single-term queries pay group-key enumeration, group-header reads and
charged lookahead when denied tails require proving no continuation exists.
No writer latency, concurrent service, hardware timing, device, qualification
or production claim follows, and model counters are not native Store costs.

## Reproduce

The same commands work in Nushell and Bash:

```sh
cargo test --locked --offline -p qoredb-reference --test score_bands -- --nocapture
cargo clippy --locked --offline -p qoredb-reference --test score_bands -- -D warnings
```

The test emits one compact `QOREDB_SCORE_BANDS` line after a leading newline
with `protocol_sha256`
`13e217f263b9da66715a866ad2d4720a03a7d23394c35812d2b92570d5dac0a3`,
`schema`, `synthetic:true`, `hardware_timing:false`,
`qualification_evidence:false`, `promotion:false` and
`deployment_authorized:false`. It reports full metadata, startup and work
dimensions with separate model and Store counters. See the
[combined replay](second-growth-replay.md) for profile comparisons.
