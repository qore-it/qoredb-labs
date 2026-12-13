# Roots 016 — is a preinstalled cut actually usable after loss?

Freeze after the [model](../../tools/roots-model.nu), before implementation.
One disposable candidate per fresh domain, no old history to scan,
generated Linux files, local processes and separate directories on a
single filesystem. Honest components, sync-honoring surviving storage,
no hidden rollback of votes or the bootstrap configuration. A serialized
publisher, a fixed loss during takeover and exclusive local enrollment.
No clock or client-held outcome as authority. This is not a cluster,
physical fault, multi-generation or throughput qualification.

## What could change the decision?

[Origin 015](origin-015.md) granted direct access to every intermediate
root. An index at the right height can still omit a key, a route, an
abort or a posting. A new selector can name bytes never made durable.
Conversely, paying to install the last eight positions might be
unnecessary. Test both claims against actual bytes rather than treating
an index height, constant-size pointer or lookup in a model as evidence.

Given a proven floor L, possible tip U and an index through I, count
all positions from `min(L,I)` to U, including those re-adopted and
replayed, once each. Never charge just the number of records in a
selector. Maximum **eight positions across the domain**. Enumerate
positive and missing masks for the last possible step. For a 32-position
candidate this requires at least 24 positions installed, unless the
authority step itself leaves more than eight uncertain, in which case
no index suffices. A wider *physically* atomic operation may instead
have no externally ambiguous positions if its authority survives.

Model input: verified Origin packet SHA-256
`f796b1e21bfd5f1c007fb8bccae464a93d5dbb95a0cf45cd4916791c43cd8f1d`.
Model output: `5307f760d587e52411efe972b0497c3842f0060db9309721c6f7441e7f47606d`.

## Controls and alternatives

Three copies of a complete immutable ordered command pack. Validate
all decisions, build the serving indexes and prepare copies before
the first irreversible endorsement. Overlap writes across owners and
across witnesses within each step. Give all paths the same pack and
serving choices. Every endorsement binds the domain, candidate,
interpretation, generation, release rule and step. The first step
does not authorize the whole candidate by implication. Require fresh
agreement on recovery and matching applied state on a majority before
external success. Lost responses are unknown, never proof of abort.

| Authority | What becomes inevitable | Loss cover |
|---|---|---|
| Ordered | Pipelined complete log with prebuilt projections. Five of nine marks choose one consecutive group of eight; carry proof of its completion into the next group. | Any four missing. |
| Grants | A single wave over nine witnesses. Five marks choose eight positions; each additional mark chooses eight more up to the candidate length. | One missing. Recovery may not proceed on just five. |
| Zones | Same nine witnesses grouped in three zones; apply the width that survives an entire missing zone. | One of masks 7, 56 or 448, including submasks. |
| Selector | One conditional durable root, tied to the expected previous state. Select the whole candidate in one local transaction. | No selector loss. Destroy it separately; packs must not become a vote. |

Ordered and Zones can wait for a completed prior round before issuing
the next. Count those dependencies and their actual cost. **Wide**
is a negative control: independently replacing nine selectors and
taking five for all 32 leaves a surviving four positives and one
missing indistinguishable from a chosen replacement. Reject it before
relying on an eight-position bound. A local conditional write does
not give that atomicity across stores.

**Full** installs a covering index through all positions. **Tail**
indexes through `width − 8`, explicitly reserving the final inputs
for replay. Share indexed history through cut filters, not copies of
every prefix. A missing planned index is not a permitted replay mode.
Protect successful and failed receipts, point absence, recorded and
effective history, full-range and term coverage, current policy, and
transaction-aligned delivery. Verify semantic coverage before sealing;
on reopen check the selected indexes against their protected identity
before trusting a negative. Verify payload references on use. Price
stage verification and later reads separately from reopening. Do not
claim checked unread bytes, physical erasure or production search.

## Failure and workload

- Include a joint write, two writers relying on the same empty
  interval (one abort), a read-only decision, a time tie, a late
  correction, restricted data and a final erasure. Inputs observe the
  protected empty parent, not a future version. Use repeated and
  distinct keys. Compare every intermediate cut and exact outcome,
  including redaction on older cuts and feed pages, against a separate
  replay. Fork from the first position under current policy and write
  privately. A changed intent must not borrow the old receipt.
- Interrupt after preparation alone, during voting with ambiguous
  survivors, during takeover, and before or after the ACK. Use process
  death without destructor publication. Remove one complete pack
  owner; also remove witness 8 for Grants or 6–8 for the other replicated
  arms. Require recovery from the surviving stores without supplying a
  cut, body, decision or receipt. A failed takeover must retain its
  lower-bound evidence for reentry.
- Challenge incomplete observations and indexes, including a plausible
  hash of a semantically incomplete projection. Corrupt or remove a
  required component, lose a route, substitute a rival, interrupt an
  unpublished suffix, retry stale authority and exceed the declared
  loss. Missing coverage must not turn into an empty result. Separate
  proof of absence from evidence that an answer is unavailable.

## Screen

One measured release comparison. Cross four authorities, Full/Tail,
8/32 positions and 1,000/500 **useful value bytes per position**
including zero-value outcomes in the denominator. Rotate the authority
order left one per block. Count all bytes, positions, marks, waves,
backend commit waits, foreground verification, takeover, replay, first
read and index costs available to the harness. Preserve all misses.

Screen maximum healthy stage-to-ACK at 40 ms and process recovery to
ready at two seconds. Separately compare the measured durable dependency
to `0.8 × useful bytes / 100 MB/s`, including all waves. A single
batch is not sustained load. A promising bound needs room for the
other work too; do not promote any arm on latency alone. Refuse any
semantic mismatch, hidden debt or missing failure coverage. If even
zero-cost staging and perfect layout choice cannot meet the capacity
screen at unchanged authority costs, stop that line; no selector
training or local writer refinement. Report the hardware or architecture
change that would make another experiment decisive.
