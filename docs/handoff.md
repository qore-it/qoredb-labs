# Working with QoreDB production

`qoredb-labs` develops and tests the engine. The sibling `../qoredb` is a
different repository: it pins a product commit in `source.json`, a separate
verifier commit in `qualification/verifier.json`, and a plan and release ID
in `releases/candidate.json`. Its own VCS revision identifies the build
recipe. P001 is older than the tool that verifies it.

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
