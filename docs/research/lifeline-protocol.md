# Lifeline: what may the writer acknowledge during a live copy?

Labs `0eeeb0fe`. A small correctness falsifier for
[Towline](towline.md), not a scale result. [Breakwater](breakwater-protocol.md)
owns the separate 100 GB screen. Share at most two Labs build jobs,
one test thread per arm, one large disposable fixture, no private
inputs, network, deployment, live service or release changes.

## Change the acknowledgement boundary

The older replay test supplied the complete decision file after
the fact. Start at an actual [Stillwater](stillwater.md) snapshot
under a single serialized owner. Capture requests and receipts
while staging is in progress. Protect each later acknowledged
decision before the harness can return success. This adds at least
one ordered persistence dependency and can block the next writer.
Do not let the reader use the source to reconstruct missing records.

Predict a loss after the ordinary commit and before capturing its
record will distinguish an eager reply from a gated reply. The gated
case must either reconcile every exposed result or explicitly refuse
recovery. The first base is not protected until the image itself
is recoverable. Expose that case: a suffix alone cannot make it so.
Do not equate a missing reply with an abort. A same-disk file is
not protection against device failure.

## Checks

* Start with an ordinary generated main store, an older client pin,
  and a pending delivery. Use the live image, **not** a second open
  on its source file. Include a guarded multi-event write, a stale
  conflict, a read-only decision and acknowledgement of the pending
  delivery. At least one request must use a pre-snapshot base.
* Bind a separately checked, ordered, bounded suffix to its exact
  base image and a retained count and digest. Check each request
  and outcome, store identity and consumer checkpoint. Reject gaps,
  reordered/changed records, wrong base and lost tip even at an equal
  business head. Limit to eight entries and test the next refusal.
* Interrupt before commit, after local commit, after protected
  publication before reply, and after reply. Include a capture
  failure. Exercise actual file writes, syncs and reopen; distinguish
  controlled stops from process death and power loss. Never expose
  an unchecked destination. Verify eventual recovery on a disposable
  path with no source reads, including exact retries and feed.
* Show where the old control loses a reply's effect. Stop on a
  missing acknowledged effect, fabricated result, silently ignored
  corruption, duplicate event or uncharged assumption. Count suffix
  bytes, syncs, blocked replies and replay actions. Separate consumer
  checkpoint durability from downstream effects. No field or latency
  inference. No public hook or changed P001 command.

Emit exactly one compact `QOREDB_LIFELINE` JSON line, identical
in debug and release. Include `protocol_sha256`, `synthetic:true`,
and false `hardware_timing`, `promotion`, `qualification_evidence`,
`deployment_authorized`. Separate variable bytes from the pin.
