# Former production handoff

**Retired 2027-01-02.** All references here to `../qoredb` identify the
removed production checkout. The new repository at that path has a
different history. Do not run the old `cargo peers` alias against it
or update `coordination.json` to make the new repository look like a peer.

## Choosing work

The former [campaign](campaign.md) distinguished exploratory work from
production decisions that could be made on existing evidence. The
production project pinned a product commit in `source.json`, a verifier
in `qualification/verifier.json` and a release plan in
`releases/candidate.json`. Its own revision identified the build recipe.
An immutable [source proposal](source-registry.md), acknowledgement
and release approval were separate decisions.

**Labs alone.** A model predicted faster durable writes but no matched storage
measurement supported it. The assumption was challenged in Labs; no production
build or scale trial was started on that prediction.

**Parallel work.** The 100 GB rehearsal in the removed sibling checkout,
`../qoredb/qualification/mixed.md`, measured an 11-minute catch-up pause.
Production could compare starting with an index against building it during
ingest on the same pinned release, given a suitable disposable host. Meanwhile
Labs could test how to catch up on an existing history without pausing writers,
comparing time to a searchable head and commit tails without weakening
durability or query correctness. Neither question required adopting an
experimental engine or moving straight to 1 TB.

## Check both sides

The old checker compared the two checkouts' declarations without executing
the other checkout's working code. Its recorded exit statuses meant:

* **0:** reviewed interfaces agreed and there were no pending blockers.
  `ready` described coordination, **not release qualification**.
* **3:** the operator inspected `blockers` and `production_holds`. A pending
  Labs review of production's own change was visible but did not grant Labs a
  vote over the production project. Production checked its own holds before
  building, qualifying, reviewing, recording release actions and packaging. It
  could still discover sources, log incidents, report rollback or close a case
  while blocked.
* **1:** the comparison could not be trusted. Paths, identities, anchors,
  schemas and inventories were checked. A missing peer was not a clean bill of
  health. Independent research did not require a production installation.

For continuous local observation, production formerly ran `cargo ops watch`,
which emitted the first report and changed reports, including failures,
checking every 60 seconds after the previous check. No daemon, network fetch or
remote notification was implicit. Separate machines delivered authenticated,
current checkouts or metadata snapshots first. Local checks could not see
unpublished changes.

## Which changes matter?

The former check classified changes as follows; these categories are historical.

1. **Source candidates.** `new_candidates` reported entries after production's
   last reviewed `source_head`. This was not an upgrade. The reviewer checked
   the archived [registry](source-registry.md), verified the exact source, then
   updated the owner's head even if it declined the candidate. A tested
   previous selection stayed available for rollback.
2. **Shared files.** `surfaces` listed each path, its SHA-256 and the digest of
   the sorted path-to-hash map. The [allowlists](../crates/goals/src/registry/coordination/surfaces.rs)
   covered the product contract, public entry points, verifier and release
   interfaces, production source selection, plans and control code. A changed
   digest required the **other** project to inspect the diff, test
   compatibility and record the reviewed value in its own
   `accepted_peer_sha256`. A hash was never copied just to silence a warning.
   Only these paths were watched automatically. An internal change with
   external consequences still needed a notice.
3. **Incidents and operations.** `installations` reported active releases, last
   actions, open cases and unseen counts per project. A regression on the
   selected source was a production hold when that workflow operated. Other
   releases' cases remained visible. The full [journal](source-registry.md#operator-workflow)
   was read before advancing `history_heads` in the owning file, keyed by
   installation. Acknowledging a journal head never cleared an incident.

The compatibility and review notes below are retained historical findings from
the former two-project workflow; they do not govern a current QoreDB.

### OPS-001: private service compatibility

Production's local supervisor uses P001's readiness JSON and Unix v1
`info`, `commit_stats`, `maintenance` and `shutdown`. It checks the same
connection before shutdown, distinguishes the reply from process exit,
and uses the offline store and backup reports. The [CLI lifecycle
test](../crates/cli/tests/service/lifecycle.rs) covers that sequence and
the maintenance field inventory. Review these interfaces, Unix credentials,
store layout and writer lock semantics before proposing a replacement.
Changing even an additive field in a strictly decoded response can require
a coordinated update.

The pinned peer checker covers `Cargo.toml`, `src/main.rs` and the
release interface but not the owner's new `src/service/` modules. Until
a coordinated verifier update, report operational or protocol changes
explicitly; a green check is not evidence of compatibility by itself.

### OPS-002 and OPS-003: mixed workload and index catch-up

The [service fixture](../crates/cli/tests/service/ops_mixed.rs) checks
P001's persistent commits and exact retries, full unconditional outcomes,
both members of a historical pair, ordered feed and exact ranked scores
before and after automatic indexing. It also starts with an empty index
and checks that writes maintain coverage without scan-based admission.
The [feed encoding test](../crates/cli/src/release_audit.rs) pins an
independently framed put, delete and restore history. Recheck these
contracts when changing the server, search or release-audit encoding;
the shared file inventory does not cover all implementations.

OPS-003 describes a capacity question, not a correctness failure.
Prebuilding on an empty store and catching up on an existing history
are different decisions. The [review](verification.md#mixed-service-compatibility)
does not accept a new source, release or field limit.

### OPS-004: preparing an empty index

Production's optional `mixed-prepare` requires `index --status` on a
fresh store to report `null`, then `index` and the status recheck to
report the same complete zero-head index. In automatic maintenance mode,
new writes must maintain it without background text batches or adaptive
admission scans. The [prebuilt fixture](../crates/cli/tests/service/ops_mixed.rs)
checks these responses and the ranked paths on historical and current
cuts. An already populated store is a separate case.

### OPS-005: no planned writer shutdown for backup

Production `325f3b57` records the requirement; `2aa14cb7` reports
the gap. The [offline package](backup.md#locking-and-source-safety)
locks a closed store for a reason. Do not use a raw copy of an open
authority. Review two guarantees separately: writing can continue
during a coherent copy, and an independent restoration can account
for all acknowledged outcomes after its cut, including nonwrites.
Acknowledging the notice does not change P001, approve data access
or establish either guarantee.

### OPS-006: capacity planning is not a run

Production `e0316dca` added the read-only `mixed-plan` command;
`1e4c6b4f` separated estimated space from runner admission. The
input is an explicitly pinned scenario, not a directory scan or
approval. Repeated volume IDs must share capacity, and different
IDs cannot prove independent failure domains. At 100 GB the current
runner already needs 601,073,741,824 B of free store space **plus**
the configured reserve. A scenario can fit the supplied estimates
and still fail that check. At 1 TB the schedule and receipt limits
also fail. Do not change a verifier limit to make the plan pass.

### OPS-007: validating large receipt streams

Production `0fb170b8` introduced `mixed-receipts`; `7799b5a2`
exercises file replacement and mutation at the pinned recheck.
The standalone verifier accepts the collector's 12-byte records
for 31,250–3,125,000 cycles. Receipts may interleave writers, but
each writer's arrival indexes must be consecutive and publication
positions increasing. That lets four bits per position recover
the full order. The older verifier checks the sequence order,
not file arrival order. Do not silently substitute one for the
other or count a receipt shape as a database run.

The new path does not lift the 100 GB mixed-screen gate. The
existing order and replay consumers and their limits remain
separate. Neither validator establishes that every post-backup
nonwrite and checkpoint will survive.

### OPS-008: checking receipt and latency statistics together

Production `909e81e2` added `mixed-statistics`. A pinned manifest
identifies the receipt stream, latency arrays, schedule, policy
and claimed summaries. The verifier checks all seven sample counts
and verifies each claimed nearest rank by counting values strictly
below and at most equal to it. The arrays need not be sorted or
held in memory. Receipt order still costs four bits per position.

`7b0fa874` checks both paired policies and rejects exchanging their
five-search inventory with the legacy schedule. Counts alone cannot
tell prebuilt from on-demand. This is evidence consistency, not
provenance, a completed service run or a replacement for the field
verifier. The original 100 GB runner gate remains.

### Streaming the existing mixed evidence

Production `8ef3e4bc` moved the receipt and latency checks used by
`mixed-verify` and `mixed-restore` to a pinned streaming reader.
The two commands still accept the original receipt ordering and
JSON key rules. They share the rank test with OPS-008, **not**
the stricter collector admission rules or the larger size range.
The live runner still collects latency samples in memory. The
legacy verifier retains a 32-bit order entry per transaction.

Production `f006812f` also streams the pinned `samples.ndjson`
through the same verification path. It reads 64 KiB at a time but
still decodes one complete line, including ignored fields. A single
accepted line can approach the 128 MiB file limit. The generated
60,000-row check did not measure concurrent collection, feed
validation or a running service. Bound those costs together before
considering a larger run.

### Streaming the collector's final writes and reads

Labs reviewed production `72cc53e1` and `b7be4fbc` against
`f006812f`. Only `src/files.rs` changed among the 18 shared
files. The collector writes the latency map in the same order
before sorting, using a private sibling file, mode 0400 on
completion, file sync, no-replace rename and parent sync. A
failed serialization cannot leave a partial final file. Final
receipt, latency and telemetry digests still reread disk bytes,
now through the pinned reader. The release paths still use the
original helpers. No schema, size gate or P001 change.

The maximum legacy generated shape reproduced all 26,298,627
pretty JSON bytes and the old digest. This avoids duplicating
the serialized map, not retaining the values for collection,
merging worker vectors, or storing the replay order. Check the
entire live path before attempting a larger schedule.

### OPS-009: performance on a shared machine

Production `44162a26` and `2eecb191` require [both host conditions](shared-host.md)
for proposed cold open, sustained mix, maintenance, unclean restart,
full restore and fenced rollback evidence. The 20 proposed cases
retain their IDs, owners, safety coverage, metrics and modes. Keep
deliberately isolated fault tests isolated. A stopped-writer P001
drill cannot meet this application's continued-write requirement
in either condition. These are evidence requirements, not new
capabilities, field permissions, changed thresholds or approval.

## Report a major change

Formerly, a project appended an object to `notices` in its **own**
`coordination.json`. For example, for a hypothetical incompatible backup format:

```json
{
  "id": "LABS-042",
  "severity": "critical",
  "area": "backup",
  "summary": "Restore now needs a format migration. Verify both upgrade and rollback before use."
}
```

`major` marked a change that needed review; `critical` marked a risk that had
to be resolved too. IDs were stable and summaries sanitized. Credentials,
paths to private files, commands, customer data and personal information were
never placed in messages.

The former steps were:

1. The check ran and the change went through the normal reviewed VCS process.
2. The recipient verified the impact and appended the exact reported notice
   `sha256` to **its own** `acknowledged` list. Editing the message changed its
   digest. Reusing an ID or silently removing a referenced notice failed.
3. For a critical issue, the issuer verified the remedy and appended the notice
   digest to **its own** `resolved` list. The original notice and the evidence
   of the decision were retained. Both checks ran again.

Both files were versioned declarations, not an authentication service.
Repository permissions, separately retained trusted heads and review of changes
to the declarations themselves were used; a rewritten history was never
accepted. That check did not run migrations, fence a writer, sign a build or
deploy. These files remain historical coordination records and are not updated
from archived Labs.
