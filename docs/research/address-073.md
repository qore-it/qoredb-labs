# D073 · Serve the selected edit, not the entire request

**Fields fetched 23.61% fewer input bytes than Index in the later
windows. It encoded responses faster in all 24 pairs, but finished the
whole window sooner in only 12. None of the 144 windows met budget.**
Keep materialized serving and the Complete ledger as controls. Keep
direct field delivery opt-in. Do not tune the encoder or train a selector.

[Plan](address-plan.json) · [Protocol](address-protocol.md) ·
[Sources](address-sources.md) · [Replay](address-replay.md) ·
[Decision](address-073.json) · [Verification](../verification.md#addressed-reads-and-physical-inventory--2026-12-20)

## What changed

The caller supplies eight canonical inputs. The [courier](../../crates/engine/src/quorum/parcel/source.rs)
holds the original strings through completion. Member 0 shares them,
while members 1 and 2 each receive a checked copy, including the
member that returns no vote. The compact header binds the actual
origin and input boundaries. Voters still validate the inputs and
write Q69 ballots with the actual verdicts. No private bytes vote.

The [field directory](../../crates/engine/src/quorum/indexed/online/fields.rs)
addresses each canonical **edit**, including JSON escaping, relative
to the input body. The digest binds request, group, ordinal, key,
time, extent and raw edit. Binding discards noncommitting fields and
requires the surviving routes to agree with the decision directory.
Activation checks the selected record and receipts. The fast path
is only for a covered current cut with fresh majority confirmation
and live authorization. A point miss requires coverage. A changed
or missing selected edit fences the voter.

The [wire writer](../../crates/engine/src/quorum/indexed/online/wire.rs)
copies the checked token into an ordinary response without decoding
and re-escaping the string. The caller still decodes the response.
There is no borrowed page in the reply. Newer policy, an overwrite,
unsupported history and loss of coverage require ordinary checked
service or refusal. Rotation tests are separate from timing.

## Does the design have a joint price?

Reproduce D072's handoff and keep its two losses, seven calendars,
term loads, reserve, support CPU, transfer before voting and final
closure. Replace its read estimate with three passes over **both**
directions of each local exchange. Keep all nine local Views on
later Reply, even with pending arrivals. Model the same local ownership
for the strongest View and Index alternatives.

| Proposed reader on the fused record | Best common local protection per stage, ns |
|---|---:|
| Materialized View | 1,051 |
| Decode whole entries (Index) | 726 |
| Fields with a local transport copy | 522 |
| Fields with local ownership | 1,002 |
| Fields with one additional body traversal | 618 |
| Wider escaped values | Not even at zero |

Only View and owned Fields clear the 1,000 ns minimum. Each has one
scalar price across both losses: 100 Gbit/s, 32 B/ns, 500 ns flight,
500 ns check and write overhead, 16 µs protected vote. Pending has
the same fit. The 50 Gbit/s calendar still fails growth.

On the binding sustained row, later Guarded uses H = 16,384 B.
Local ownership removes one 20,480 B transport copy. The replacement
read cost is `3 × (H + 1024) + H + 3 × 1536 = 73,216` pass-bytes
against D072's 42,208. At 12,563 decisions the proposed Fields
path consumes 799,966,109 of 800,000,000 ns. **64 extra pass-bytes
per decision fit; 65 do not.** View has 2,176 spare. That is a
conditional service requirement, not a demonstrated implementation.
The real voter still builds the table separately, copies input into
the indexed record and pays for the Complete projection. It cannot
claim that fused price.

## Measured results

Four repeats, rotating arm position for each caller. Each arm ran
12 histories, each containing three eight-position windows. The
144 windows fit the read **byte** bounds. The same local requests
and responses cost 797,456 B per arm over all 36 windows. Across
the three canonical arms, 108 compact offers each shared locally
and copied to both remotes. The physical checker read the closed
ballots; direct delivery did not eliminate the stored ledger.

Medians in ns, 24 later windows per arm. Data is the point when
required plus the complete Follow; it excludes the View exchanges.
Data total includes request encoding and decoding, selection,
response encoding, consumption and trace. Complete also includes
caller dependencies, confirmation, acceptance, application, verification,
drain and accounting. Medians of components are not additive.

| Arm | Data execution | Response encoding | Data total | Complete |
|---|---:|---:|---:|---:|
| Typed input, materialized View | 564,622 | 16,986 | 616,407 | 24,928,653.5 |
| Canonical input, materialized View | 558,927 | 16,586.5 | 610,313 | 25,437,633 |
| Canonical Index | 189,219.5 | 18,668.5 | 243,422.5 | 24,946,791.5 |
| Canonical Fields | 170,990 | 7,216 | 214,223 | 25,452,726.5 |

* Index → Fields: 434,128 → 331,616 addressed input bytes over
  later windows, not storage traffic. Data total won 16/24; median
  within-pair change −22,831.5 ns. Median paired completion changed
  by **+313,701.5 ns**. Against typed View, data won 24/24 but
  completion won 10/24.
* Results differ by caller. Later Guarded data median was 210,762.5
  → 167,644.5 ns; sequential Reply **249,562.5 → 268,747.5**;
  pending Reply 250,579 → 227,453. The pooled improvement is not a
  universal speedup. The first-window Index and Fields data medians
  were 116,761 and 83,485 ns respectively.
* Across all 36 windows per arm, typed ledger frames grew 1,308,496 B
  against 1,331,404 B for each canonical arm, **1.75% more**.
  Projection growth was identical at 5,745,532 B. No savings on
  device traffic, energy or power-loss-safe latency are inferred.

## The read codec is not the bottleneck to pursue

Take each later window separately. Even stripping representation and
tracing, no sum of local View, point and Follow **execution** fit the
whole clock. Separately, subtract every local read, all Offer preparation,
the slower voter's ledger interval and everything after the read from
that same window. The last column is the smallest such residual across
arms, not a new timing or a prediction for another design.

| Caller | Whole budget, ns | Fastest local execution, ns | Smallest residual, ns |
|---|---:|---:|---:|
| Guarded | 75,520 | 107,197 | 290,221 |
| Sequential Reply | 120,832 | 673,005 | 553,558 |
| Pending Reply | 120,832 | 678,542 | 433,901 |

The two problems are independent. Making storage alone free cannot
rescue the existing reader, and a free reader cannot rescue the
existing agreement and application path. The [campaign](../campaign.md)
therefore asks whether the applied root itself can serve authorization,
validation and recovery without a second installation.

## Two rejected evidence paths

1. The first run pinned the local source but also made a local copy.
   Retain it as a diagnostic only. The corrected v2 manifest requires
   a distinct local operation and remote-only copy mask. A pointer
   identity test checks every local segment, not just its content.
   Rewriting the diagnostic header does not pass.
2. The initial v2 verifier reported the inventory digest but did not
   require it. An altered unused byte left the logical frames intact
   and was accepted. **Only `verify-address/v3` is authoritative.**
   It checks the independently retained pre-challenge inventory pin
   as well as the manifest pin. The original and XFS clone reproduced
   the same receipt without rerunning any timings. Trust still rests
   on the supplied pins, not on a hash read from an untrusted copy.
