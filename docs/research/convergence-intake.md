# Convergence research intake

A deterministic, **non-promoting** index of reviewed primary-source notes for
`qoredb.multi-pb`. It extracts mechanistic phrases with provenance, groups them
by the fixed vocabulary, emits explicit local falsifiers, and ranks relevant
architecture decisions from supplied `qoredb-goals/design/v1` history. It does
not fetch URLs, run benchmarks, mutate an archive, authorize promotion, create
labels, or transfer published evidence to QoreDB.

## Command

The syntax is identical in Nushell and Bash:

```sh
qoredb-goals research-intake --sources PATH --json
qoredb-goals research-intake --sources PATH --archive ARCHIVE --json
```

`--sources` is the strict intake JSON file. With `--archive`, the CLI
reads `Archive.designs`; otherwise it uses nine published decisions
compiled into the tool. Scope each private archive to a single permitted
organisation. The library indexes only entries whose `note.task.task`
equals the intake task. Unknown flags and extra JSON fields
are rejected. Exit 0 means "indexed", not "validated science" or "safe to
promote".

## Input

Top-level and source objects deny unknown fields:

```json
{
  "schema": "qoredb-goals/research-intake/v1",
  "task": "qoredb.multi-pb",
  "sources": [
    {
      "id": "example-history-note",
      "title": "Example primary source",
      "url": "https://example.com/paper.pdf",
      "section": "Section 4, retention",
      "reviewed": "2026-12-18",
      "finding": "Paraphrase of the history retention mechanism and what the authors observed.",
      "limit": "The experiment used one workload and excluded remote failure.",
      "test": "A local counterexample that would falsify the claimed benefit."
    }
  ]
}
```

Each source is one reviewed note, not a product claim. All fields are required,
non-blank, free of control characters, and bounded:

| Field | Bound |
|---|---:|
| `id` | lowercase slug, at most 64 bytes |
| `title` | 160 bytes |
| `url` | 384 bytes, ASCII `https://` with a domain or address |
| `section` | 128 bytes |
| `reviewed` | exact Gregorian `YYYY-MM-DD` |
| `finding` | 384 bytes |
| `limit` | 256 bytes |
| `test` | 256 bytes |

At most 32 sources, raw JSON at most 512 KiB, result JSON at most 512 KiB.
Duplicate `id` values and duplicate `(url, section)` pairs are rejected (the
same URL may have distinct reviewed sections). Paths, local schemes, plain
HTTP, userinfo and traversal-like URLs are rejected. Other tasks, unknown
fields, malformed JSON and oversized values return an error without panicking.
All strings are untrusted data.

### Example result excerpt

```json
{
  "schema": "qoredb-goals/research-index/v1",
  "task": "qoredb.multi-pb",
  "non_promoting": true,
  "promotion_authorized": false,
  "raw_sha256": "<64 hex>",
  "sources_digest": "<64 hex>",
  "history_digest": "<64 hex>",
  "vocabulary": ["ordering", "cells", "disaggregation", "fencing", "history", "indexing", "repair", "automation"],
  "missing_coverage": ["ordering", "cells", "disaggregation", "fencing", "indexing", "repair", "automation"],
  "unmechanized_source_ids": [],
  "sources": [{
    "id": "example-history-note",
    "title": "Example primary source",
    "url": "https://example.com/paper.pdf",
    "section": "Section 4, retention",
    "reviewed": "2026-12-18",
    "finding": "Paraphrase of the history retention mechanism and what the authors observed.",
    "limit": "The experiment used one workload and excluded remote failure.",
    "test": "A local counterexample that would falsify the claimed benefit.",
    "mechanisms": ["history"],
    "mechanism_status": "matched",
    "match_count": 4,
    "matches_truncated": true,
    "matches": [
      {"mechanism": "history", "term": "retention", "kind": "keyword", "field": "section", "snippet": "Section 4, retention"},
      {"mechanism": "history", "term": "history retention", "kind": "phrase", "field": "finding", "snippet": "Paraphrase of the history retention mechanism and what the authors observed."}
    ],
    "source_digest": "<64 hex>"
  }],
  "challenges": [{
    "source_id": "example-history-note",
    "test": "A local counterexample that would falsify the claimed benefit.",
    "conditions": [
      "source limit is not transferred: The experiment used one workload and excluded remote failure.",
      "Verify retained history, version visibility, snapshots and reclamation locally.",
      "local evidence is required; reviewed primary-source notes are not automatically transferable"
    ],
    "likely_axes": ["history"],
    "evidence_transferable": false,
    "non_promoting": true,
    "status": "unverified_local_test_required",
    "source_digest": "<64 hex>",
    "challenge_digest": "<64 hex>"
  }],
  "history": {
    "task": "qoredb.multi-pb",
    "state": "no_prior",
    "no_prior": true,
    "no_mechanism": false,
    "scoped_entries": 0,
    "scoped_families": 0,
    "ranked_count": 0,
    "ranked_omitted": 0,
    "earlier_count": 0,
    "decision_digest": "<64 hex>",
    "ranked": []
  }
}
```

`coverage` and `by_mechanism` contain one entry per vocabulary mechanism; the
excerpt illustrates an empty history supplied to the library, not the default CLI.

## Vocabulary and extraction

The only mechanism IDs are, in canonical order:

`ordering`, `cells`, `disaggregation`, `fencing`, `history`, `indexing`,
`repair`, `automation`.

Extraction is lexical and deterministic over `title`, `section`, `finding`,
`limit` and `test` separately (a phrase cannot span two fields or two
`prior_art` entries). ASCII alphanumeric tokens are lowercased; fixed phrases
and single keywords are matched on token boundaries. Substrings such as
"prehistorical" do not match `history`, and negation is not interpreted.
Each match records `mechanism`, `term`, `kind` (`phrase` or `keyword`),
`field` and a bounded provenance `snippet` from the original field.

Detailed matches are capped at 8 per source (round-robin, at most two per
mechanism); `match_count` is the untruncated match count and
`matches_truncated` flags omission. `mechanisms` still reports every matched
mechanism. `mechanism_status` is `matched` or `no_mechanism`.

## Output shape

The JSON value has:

- `schema`: `qoredb-goals/research-index/v1`; `task`: `qoredb.multi-pb`.
- `non_promoting`: `true`; `promotion_authorized`: `false`.
- `raw_sha256` (digest of the exact input bytes), `sources_digest` (canonical
  digest of sources sorted by ID), `history_digest` (canonical digest of all
  in-scope design entries, including superseded ones).
- `vocabulary`: the eight IDs above.
- `coverage`: one object per vocabulary ID with `mechanism`, `covered`,
  `source_ids` (sorted); `missing_coverage`: IDs with no source;
  `unmechanized_source_ids`: sorted IDs whose note matched no mechanism.
- `by_mechanism`: one group per vocabulary ID with `mechanism`, `covered`,
  sorted `source_ids`, and `matches` carrying `source_id`, `term`, `kind`,
  `field`, `snippet` in deterministic order.
- `sources`: sorted by `id`. Each object includes the exact input fields
  `id`, `title`, `url`, `section`, `reviewed`, `finding`, `limit`, `test`,
  plus `mechanisms` (vocabulary order), `mechanism_status`,
  `matches` (`mechanism`, `term`, `kind`, `field`, `snippet`),
  `match_count`, `matches_truncated`, and `source_digest` (canonical digest of
  that source record).
- `challenges`: one per source, sorted by `source_id`: `source_id`, exact
  `test` falsifier, `conditions` (the non-transferred `limit` plus matched
  mechanism conditions and a local-evidence requirement), `likely_axes`
  (matched mechanism IDs), `evidence_transferable: false`,
  `non_promoting: true`, `status: "unverified_local_test_required"`,
  `source_digest`, and `challenge_digest`.
- `history`: `task`, `state` (`no_prior`, `no_mechanism`, or `prior`),
  `no_prior`, `no_mechanism`, `scoped_entries`, `scoped_families`,
  `ranked_count`, `ranked_omitted`, `earlier_count`, `decision_digest`, and
  `ranked`. Each ranked entry has `family`, `sequence`, `run_id`,
  `disposition`, clipped `finding` / `reopen_if` with `*_truncated` flags,
  `earlier_count` for that family, `decision_digest` of the entry,
  `matched_mechanisms`, `matched_terms` (`{mechanism, term}` objects), and
  counts.

### History semantics

Only supplied entries with `note.task.task == task` are considered; other
tasks are ignored and do not contribute entries to the report or digests.
Task scoping is not organisation isolation: keep private archives separate.
Within each `(task, failure_family)`, the newest
entry by `(sequence, run_id)` is ranked; earlier entries contribute only
`earlier_count` (per family and total), while their canonical bytes remain in
`history_digest`. Ranking uses actual extracted overlap: shared term count
descending, shared mechanism count descending, then newer `sequence`, then
`family` ascending, then `run_id` ascending. Finding and reopening text
contribute vocabulary, not a success score. Disposition has no weight.
`no_prior` means no in-scope entries; `no_mechanism` means
in-scope entries exist but share no mechanism with the sources. At most 16
ranked decisions are emitted; `ranked_omitted` counts the rest. Finding and
reopen text are clipped at 192 characters for output, while full text is
extracted and digested.

## Receipt binding and limitations

Changing any source field changes `source_digest` (and therefore
`challenge_digest` when conditions include it), `sources_digest` and
`raw_sha256`; changing any in-scope decision changes `decision_digest` and
`history_digest`. `raw_sha256` binds the exact byte order, so reordering
otherwise identical sources changes only that receipt field; sorted semantic
output is order-independent. Digests detect drift; they are not signatures,
attestations, or proof of human review. URL validity is syntactic only — nothing is fetched.
Lexical matching is a candidate axis assignment, not proof of analogy or
transferability; the operator must read the cited section, check the stated
limit, and run the falsifier locally. Reviewed dates and paraphrases are
trusted as supplied notes; empty history is distinct from history with no
mechanistic overlap.
