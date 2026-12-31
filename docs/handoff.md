# Working with QoreDB production

`qoredb-labs` develops and tests the engine. The sibling `../qoredb` is a
different repository: it pins a product commit in `source.json`, a separate
verifier commit in `qualification/verifier.json`, and a plan and release ID
in `releases/candidate.json`. Its own VCS revision identifies the build
recipe. P001 is older than the tool that verifies it.

## Choosing work

**Start in Labs. Run production work in parallel only when it can change
a decision.** For an open-ended request or “continue”, read the
[campaign](campaign.md), [check both sides](#check-both-sides) and look
at `../qoredb/ROADMAP.md` and any new operational evidence. A specific
production request or incident goes directly to the production owner;
it need not wait for an experiment.

1. **Choose the next Labs experiment.** What assumption matters most?
   Name the strongest alternative, what result would distinguish the two
   and when to stop. Keep speculative ideas, prototypes and negative
   results here. A promising model alone is not a production task.
2. **Ask what production could decide today.** Can we name the
   benefit or risk, the evidence behind it, and a bounded
   test or fix with a clear pass or stop condition? Can the production
   owner do it with reviewed inputs, available resources and permission,
   without assuming the pending experiment succeeds? If not, name what
   would reopen the question and **continue in Labs alone**. Do not
   schedule a production task just to keep both repositories active.
3. **If yes, start the production task in parallel.** State the decision, evidence,
   exact baseline and acceptance check. Work from that project's root
   under its own instructions. Labs can keep experimenting while
   production tests a candidate, closes a recovery gap or addresses a
   regression on its existing pin. Keep changes and evidence separate.
   Sequence dependent steps. Avoid accidental interference from
   other experiments or builds during a measurement. This is not
   permission to omit the [required concurrent workload](shared-host.md)
   or to stop the owner's processes.
4. **Use the result to choose what comes next.** Keep research decisions
   in the campaign and production decisions in the production roadmap
   and evidence. Link to the result rather than maintaining two backlogs.
   Report what changed, what failed and what evidence would change the
   decision. When either task ends, reassess without waiting for the other.
   Run the paired check before handoff. Production can go idle again.

For an engine change, show a reproducible advantage over the control or
a demonstrated correctness fix, including costs, compatibility impact and
remaining risks. Propose a tested, immutable [source revision](source-registry.md),
not a Labs binary. Production may decline it, or independently select,
build and qualify it. A proposal, a peer acknowledgement and release
approval are three separate decisions.

**Labs alone.** A model predicts faster durable writes but no matched
storage measurement supports it. Challenge the assumption in Labs;
do not start a production build or scale trial on that prediction.

**Parallel work.** The 100 GB rehearsal in
`../qoredb/qualification/mixed.md` measured an 11-minute catch-up pause.
Production can compare starting with an index against building it during
ingest on the same pinned release, given a suitable disposable host.
Meanwhile Labs can test how to catch up on an existing history without
pausing writers. Compare time to a searchable head and commit tails
without weakening durability or query correctness. Neither question
requires adopting an experimental engine or moving straight to 1 TB.

## Check both sides

In either root, with its Rust toolchain and cached dependencies, run
the same command in Nushell and Bash:

```sh
cargo peers
```

Production first builds the vetted verifier with `cargo ops prepare`.
Labs runs its own working verifier. Neither side needs to execute the
other checkout's working code to read shared state. Keep the checkouts
adjacent or pass both paths explicitly from Labs (Nushell and Bash):

```sh
cargo run --locked --offline -p qoredb-goals --bin qoredb-goals -- project-status --labs . --production PRODUCTION_ROOT --json
```

* **0:** reviewed interfaces agree and there are no pending blockers.
  `ready` describes coordination, **not release qualification**.
* **3:** inspect `blockers` and `production_holds`. A pending Labs
  review of production's own change is visible but does not grant Labs
  a vote over the production project. Production checks its own holds
  before building, qualifying, reviewing, recording release actions and
  packaging. It can still discover sources, log incidents, report
  rollback or close a case while blocked.
* **1:** the comparison could not be trusted. Check paths, identities,
  anchors, schemas and inventories. A missing peer is not a clean bill
  of health. Independent research does not require a production installation.

For continuous local observation, run `cargo ops watch` in production.
It emits the first report and changed reports, including failures,
checking every 60 seconds after the previous check. Stop it with Ctrl-C.
No daemon, network fetch or remote notification is implicit. For separate
machines, deliver authenticated, current checkouts or metadata snapshots
first. Local checks cannot see unpublished changes.

## Which changes matter?

1. **Source candidates.** `new_candidates` reports entries after
   production's last reviewed `source_head`. This is not an upgrade.
   Review the [registry](source-registry.md), verify the exact source,
   then update the owner's head even if it declines the candidate.
   Keep a tested previous selection available for rollback.
2. **Shared files.** `surfaces` lists each path, its SHA-256 and the
   digest of the sorted path-to-hash map. The [allowlists](../crates/goals/src/registry/coordination/surfaces.rs)
   cover the product contract, public entry points, verifier and release
   interfaces, production source selection, plans and control code. A
   changed digest requires the **other** project to inspect the diff,
   test compatibility and record the reviewed value in its own
   `accepted_peer_sha256`. Never copy a hash just to silence a warning.
   Only these paths are watched automatically. An internal change with
   external consequences still needs a notice.
3. **Incidents and operations.** `installations` reports active releases,
   last actions, open cases and unseen counts per project. A regression on
   the selected source is a production hold. Other releases' cases remain
   visible. Read the full [journal](source-registry.md#operator-workflow)
   before advancing `history_heads` in your own file, keyed by installation.
   Acknowledging a journal head never clears an incident.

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

In your **own** `coordination.json`, append an object to `notices`.
For example, for a hypothetical incompatible backup format:

```json
{
  "id": "LABS-042",
  "severity": "critical",
  "area": "backup",
  "summary": "Restore now needs a format migration. Verify both upgrade and rollback before use."
}
```

Use `major` for a change that needs review, `critical` for a risk that
must also be resolved. Use a stable ID and a sanitized summary. Never put
credentials, paths to private files, commands, customer data or personal
information in messages.

1. Run the check. Send the change through the normal reviewed VCS process.
2. The recipient verifies the impact and appends the exact reported notice
   `sha256` to **its own** `acknowledged` list. Editing the message changes
   its digest. Reusing an ID or silently removing a referenced notice fails.
3. For a critical issue, the issuer verifies the remedy and appends the
   notice digest to **its own** `resolved` list. Retain the original notice
   and the evidence of the decision. Rerun both checks.

Both files are versioned declarations, not an authentication service.
Use repository permissions, retain trusted heads separately, review changes
to the declarations themselves and never accept a rewritten history.
The check does not run migrations, fence a writer, sign a build or deploy.
