# QoreDB production review evidence

**Private review material, not a production approval.** This directory
contains a plan, local test results and a manifest. It contains **no
executable**. The manifest names a QoreDB Labs source revision,
its registry pin and a separately built production executable.

Hashes detect changes; they are not signatures or build attestations.
Keep the original manifest SHA-256 separately. Verify with a trusted
matching `qoredb-goals verify-release --bundle DIR --sha256 PIN --bin FILE
--registry DIR` that hashes the separately trusted executable without
executing it. General verification of a source checkout is separate from
packet verification.

The candidate requires a standalone store, one trusted OS user,
sync-honoring storage and offline backups. No distributed availability,
branch capacity, external tiers, unattended upgrades or multi-PB
qualification are implied.

Rehearse on a disposable copy first. Stop the writer for the audit,
backup and restore. Compare the source and restored main history and
test application queries. Keep an independently verified, recoverable
pre-upgrade backup and the previous executable. Do not downgrade by
opening a changed store with an older binary. Fence writes and reconcile
any newer acknowledged history before restoring or switching versions.

Release requires independent field evidence, review of the exact
configuration and an explicit owner decision. See `docs/production-releases.md`
in QoreDB Labs for the commands and review procedure.
