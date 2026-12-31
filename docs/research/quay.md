# Quay: which replies survive an interrupted slot publisher?

**The largest readable pair was ahead of the selected position
in two of ten process exits.** In one case the extra pair was a
write. In the other it was a read-only decision at an unchanged
event head. Recovery had to follow the separately retained selection
in both cases. That selection is extra work, not something already
measured by the [Sluice comparison](sluice.md).

[Frozen protocol](quay-protocol.md) · [Finding](../findings/quay.json)
· [Quay module](../../crates/engine/src/backup/stillwater/mooring/capstan/quay.rs)

## Scope

A deterministic, synthetic process-exit study of a single writer publishing
into reused paired slots plus an independently retained selection file. It
keeps the earlier protected base, removes only the generated primary, and
restores a fresh private destination from the verified base package. It is
not power-loss evidence, hardware-timing evidence, or an independent custody
proof; no service, network, private input or real installation was used.

## Publisher order and tests

The publisher issues the ordinary transaction or consumer operation (`Gate::measured`),
then writes both slots with `Pair::persist` and readback, then retains the
expected selection with an explicit atomic temp file + file sync + rename +
parent-directory sync + readback under `selection/latest`, then exposes the
reply. Serial body-only and witness-only stores are deterministic fault
injections, never used for a success. The schedule runs slots 1..target and
folds each previous record into the private `Overlay`, leaving one
or two selected records unmerged at interruption.

Ten actual child-process exits (test exit code 73, private root mode/owner/
marker verified) cover at least two slot wraps around slot 25 write and slot
26 read-only at the same event head:

| case | target | mode | selection n | largest readable n | visible before selected | debt | old -> new replies |
|---|---:|---|---:|---:|---|---:|---|
| before_commit_25 | 25 | before_commit | 24 | 24 | false | 1 | 24 -> 26 |
| after_commit_25 | 25 | after_commit | 24 | 24 | false | 1 | 24 -> 26 |
| body_only_25 | 25 | body_only | 24 | 24 | false | 1 | 24 -> 26 |
| witness_only_25 | 25 | witness_only | 24 | 24 | false | 1 | 24 -> 26 |
| complete_unselected_25 | 25 | both_unselected | 24 | 25 | true | 1 | 24 -> 26 |
| selected_no_reply_25 | 25 | selected_no_reply | 25 | 25 | false | 2 | 24 -> 26 |
| after_reply_25 | 25 | after_reply | 25 | 25 | false | 2 | 25 -> 26 |
| complete_unselected_26 | 26 | both_unselected | 25 | 26 | true | 1 | 25 -> 27 |
| selected_no_reply_26 | 26 | selected_no_reply | 26 | 26 | false | 2 | 25 -> 27 |
| pending_after_reply_29 | 29 | after_reply | 29 | 29 | false | 2 | 29 -> 30 |

Commands from Labs, the same for Nushell and Bash:

```sh
direnv exec . cargo test -j 1 --locked --offline -p qoredb --lib backup::stillwater::mooring::capstan::quay -- --test-threads=1 --nocapture
direnv exec . cargo test -j 1 --locked --offline --release -p qoredb --lib backup::stillwater::mooring::capstan::quay -- --test-threads=1 --nocapture
```

Both profiles passed with the child entry ignored by default and zero
warnings after the final unused-import cleanup. The `QOREDB_QUAY` line is
byte-identical in debug and release.

## Report pins and evidence

* Protocol SHA-256: `83aa94f4e2e0b111de111cfd5f4da6288ec38ba1ce9d170966b3d1019de03abe`
* Structural report SHA-256 (digest of the exact `QOREDB_QUAY` JSON text):
  `ab02e2736719a471efed19462a7f6ab610fb93be7601a35b51fe5d71634bda7d`
* Schema: `qoredb-labs/quay/v1`; pinned flags `synthetic:true`,
  `hardware_timing:false`, `promotion:false`, `qualification_evidence:false`,
  `deployment_authorized:false`.

Hash the compact JSON after the `QOREDB_QUAY ` prefix, excluding
the newline. `positions` is the sum of the ten target ordinals,
not one 256-operation history. The parent received the actual
exposed replies over the child's stdout. It checked local state
after the exit for diagnostic purposes before deleting the source.
It did not use that state to rebuild the target. The expected
retry cut came from the original schedule. The test checked for
presence or absence of the target outcome **before retrying**,
so a successful retry could not hide a missing selected outcome.

* All ten child exits were real exits (code 73) after two slot wraps; all
  ten generated primaries were removed by the parent only after private-root
  and child-status checks; all ten fresh restores verified the unchanged
  earlier base and exposed the selected prefix.
* A complete pair can be visible before it is selected: in both
  `both_unselected` cases the largest readable pair was 25/26 while the
  retained selection was 24/25 (`visible_before_selected:2`,
  `largest_differs:2`). Recovery followed the retained selection, ignored
  the unselected pair, and exact retry applied the missing effect once.
* `selected_no_reply` at 25 and 26 retained selections 25 and 26 at the
  same recovered head/events (11/21 in both cases).
  Exact double replay against the recovered Store returned the identical
  outcome with unchanged info; no write was duplicated. Before-local-commit
  25 had source head/events 10/19 and absent outcome, after-local-commit
  had source 11/21 and present outcome; recovered retry produced exactly
  11/21 once. For the other unselected cases the selected head
  excludes the target; the original intent can be tried on that
  recovered state. No missing reply is treated as proof of abort.
* The consumer offered at record 29 was replayed after recovery with the
  same token/delivery (`pending_replayed:1`); `acks:30` are all real acks,
  `fabricated_acks:0`. Old reply inventory 248, retried target replies 8,
  appended real polls 10, new inventory 266; old is an exact prefix of new.
* Recovery debt was at most 2 unmerged records (`max_unmerged:2`, limit 8);
  the ninth-record control was refused. Controls also refused two damaged
  selected-slot variants, a stale selection behind the applied checkpoint,
  a missing authority, a wrong base, two unverified destinations, and a
  second active Store on the recovered destination
  (`controls_unchanged:true`).

## Variable costs and digests

`QOREDB_QUAY_DETAIL` carries the per-run variable costs and digests
separately from the pinned report: `base_physical_bytes_total` 737280,
`restored_copy_bytes_total` 737280, `selection_last_bytes_total` 1560
(156 bytes per selected tip), variable `selected_payload_bytes_total`
(42,208 B debug and 42,016 B release across all ten final cases),
per-case selection/payload/base SHA-256 digests, and
the per-case outcome rows. Digests and payload sizes differ between runs
because each generated fixture has its own store identity; they are not
part of the pinned structural report.

Retaining the selection before exposing success cost, per selected
publication, one temp create/write, one file sync, one rename, one parent
directory sync and one readback. Across the ten cases that is 260 file
syncs, 270 directory syncs (including ten selection-directory creations),
260 renames and 260 selection readbacks, alongside 506 slot writes/readbacks.
These counts follow the executed case boundaries, including ten
initial selections. They do not include database-internal syncs or
measure service time. A reader can see a complete pair even before
the writer finishes retaining the selection.

## External assumptions and limits

* `Bank::store` assumes its fsync plus readback proves the slot bytes are
  durable after process exit. Device write caches and power loss remain
  external; these are process exits only.
* The atomic temp-file + sync + rename + parent sync assumes the same
  filesystem's ordering for cooperating processes. There is no hardware
  independence, cross-file atomicity, hostile-writer protection, or
  independent custody proof for the selection authority.
* The parent's expected reply inventory and expected selection ordinal are
  test-harness freshness authorities retained across the process boundary.
  A coherently older selection that still validates against the slots
  before the applied checkpoint is not self-detectable without an external
  freshness expectation; the study only refuses selection older than the
  checkpoint or mismatched with the parent's expectation.
* The private `Overlay` is an archive index, not a second serving Store.
  Exact retry semantics rely on the existing guarded request registry and
  a single writable Store; a second active Store was refused.
