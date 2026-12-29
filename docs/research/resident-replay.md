# Replaying the resident history screen

Read the [residency protocol](resident-protocol.md), [contact challenge](resident-contact-protocol.md)
and [D071 native replay](native-replay.md) first. This Labs-only synthetic check is not a voting mode, field
benchmark, qualification or deployment authorization. No credentials, retained-artifact mutation or
production benchmark; run from the Labs root with locked, offline release tests.

## Inputs and pins

* Compiled pins: protocol `66bdd76e42635ab8cacc7d7020bf3ff0c70071af894c8dcfe1415c03ec38ee2c`,
  [D076 rows](intervals-078-rows.json) `ee482c7d4e071e5c18d238de55f64e4dd25665b15eaf6ed91a298dcf5790cd08`
  and [files fixture](../../crates/goals/tests/fixtures/resident-files.json) (strip one LF)
  `a6e566f1812282865567f5ae02b2f719973f3d9641e30e196d542182b46adae0`.
  Entry points: [resident.rs](../../crates/goals/tests/resident.rs),
  [resident_budget.rs](../../crates/goals/tests/resident_budget.rs),
  [model.rs](../../crates/goals/tests/resident_budget/model.rs),
  [report.rs](../../crates/goals/tests/resident_budget/report.rs),
  [mount_prefix.rs](../../crates/reference/tests/mount_prefix.rs),
  [contact.rs](../../crates/reference/tests/mount_prefix/contact.rs).
* The ignored D071 tests compile in `report.json` SHA-256
  `ba7964654b71db187be0e48d141c42337ae7cc5319bd82cded14c62feaee0918`. They require canonical,
  regular, single-link files opened read-only, and accept only `qoredb-reference/native-order/v1`
  with `qualification: "none"` and 20 samples. Of the retained tree's 20 archives they open only
  `Guarded-255-0.q71`, `Guarded-255-1.q71`, `Reply-255-0.q71` and `Reply-255-1.q71`, plus
  `report.json`; leave every retained file untouched. See [native replay](native-replay.md).

## Commands

These ordinary commands are identical in Nushell and Bash:

```nu
cargo test --locked --offline --release -p qoredb-goals --test resident -- --nocapture --test-threads 1
cargo test --locked --offline --release -p qoredb-goals --test resident_budget -- --nocapture --test-threads 1
cargo test --locked --offline --release -p qoredb-reference --test mount_prefix -- --nocapture --test-threads 1
```

The last command runs only ordinary mount-prefix checks. The ignored D071 tests
`retained_d071_mount_prefix_uses_only_checked_directories` and
`answer_verified_id_probes_without_a_second_caller_round` need explicit `QOREDB_MOUNT_SOURCE`;
replace `RETAINED_D071_DIR` literally with the absolute retained directory. Nushell:

```nu
with-env { QOREDB_MOUNT_SOURCE: "RETAINED_D071_DIR" } {
  cargo test --locked --offline --release -p qoredb-reference --test mount_prefix -- --ignored --nocapture --test-threads 1
}
```

Bash equivalent:

```sh
QOREDB_MOUNT_SOURCE="RETAINED_D071_DIR" cargo test --locked --offline --release -p qoredb-reference --test mount_prefix -- --ignored --nocapture --test-threads 1
```

## Extract reports

Require exit zero and the expected passed tests; keep failures and timeouts, and do not retry for a
different result. Keep raw stdout and stderr separate. From full stdout select lines beginning
exactly with one of five prefixes, each followed by a space: `QOREDB_RESIDENT_CUTS`,
`QOREDB_RESIDENT_BUDGET`, `QOREDB_RESIDENT_CONTACT_BUDGET`, `QOREDB_MOUNT_FILES` and
`QOREDB_RESIDENT_CONTACT`. Require exactly one complete matching line per emitted report, strip
the prefix and one final LF, and keep the JSON bytes unchanged with no trailing LF. Reject zero or
multiple matches, partial lines and extra bytes; never substring-match diagnostic prefixes.
The [decision](resident-history.md) uses these SHA-256 pins:

| Prefix | Compact report SHA-256 |
|---|---|
| `QOREDB_RESIDENT_CUTS` | `8c06cb0cff2ce6c5cd27a1d8b40540305de8c3f7e630a56e3e013d4fee178614` |
| `QOREDB_RESIDENT_BUDGET` | `2a15aff063d174d518b572b79ba0a7604de8cdcb9cac7e6e4099fbd15994caf2` |
| `QOREDB_MOUNT_FILES` | `a6e566f1812282865567f5ae02b2f719973f3d9641e30e196d542182b46adae0` |
| `QOREDB_RESIDENT_CONTACT` | `91cb128e0e860f7fdd251db60b883a05d5d940ac885d478225dc5e933f48bf8d` |
| `QOREDB_RESIDENT_CONTACT_BUDGET` | `036525189b3195427c1d064041f1dec9667429af4219db11e504c449a7112e52` |

The supplement's protocol pin is
`34ce72ccbe5894d8be060c60bc82bc41a45675a48dbfb15530387aafa8f5a162`.
If the original archives aren't available, the small fixture still permits
replaying the budget. That does not recheck the original files.

## Actual probes, model and assumptions

* [resident.rs](../../crates/goals/tests/resident.rs) is a synthetic state-machine enumeration over
  three eight-position windows, varying response pairs, values, omitted responses, final vote order,
  survivor pair and interruptions. It checks recovery, adoption, access and release facts without
  storage or timing.
* [resident_budget.rs](../../crates/goals/tests/resident_budget.rs) and
  [model.rs](../../crates/goals/tests/resident_budget/model.rs) are deterministic inverse-cost
  arithmetic over the pinned 56 D076 rows and [fixture](../../crates/goals/tests/fixtures/resident-files.json) maxima, not a live
  timing trial. `x` is unproven extra access ns per packet, not free. A fit requires finite
  bandwidth and reads within the original 31,232 B wire, 61,440 B verify-pass, 5,919 ns fixed
  elapsed and 3,920 ns fixed CPU reservations. Hot accounting uses a 65,536 B cap, 62,464 B base
  (`2 × 30,720 + 1,024`) plus 512 B control per read, and reuses the 30,720 B receive workspace.
  Retained startup is 16,000 ns; the D070 cold calendar is unchanged and not repriced. A single
  caller contact still pays two dependent local reads, rounded separately.
* The ignored tests in [mount_prefix.rs](../../crates/reference/tests/mount_prefix.rs) and
  [contact.rs](../../crates/reference/tests/mount_prefix/contact.rs) perform actual positional
  `read_exact_at` byte probes on the retained files: `Q71R`/`Q71S` framing, 4,096 B directories,
  request bodies, hashes, locators, scope, truncation, altered/wrong inputs and negative answers.
  Count only what the directory answers: a page does not prove a complete, fresh or authorized
  view, and absence in one window is not global absence. The contact budget in
  [resident_budget.rs](../../crates/goals/tests/resident_budget.rs) remains model arithmetic over
  fixture maxima, not a measured hardware fit or production benchmark.
