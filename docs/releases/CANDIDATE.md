# QoreDB single-node release candidate

**Private review material, not a production approval.** This directory
contains a Linux `qoredb` executable, a plan, local test results and a
manifest. The manifest names the operator-supplied source revision.
Hashes detect changes; they are not signatures or build attestations.
Keep the original manifest SHA-256 separately. Do not run an untrusted
binary, even if the folder is internally consistent.

Use a trusted matching `qoredb-goals verify-release` with the separate
manifest pin before any trial. Do not put data, sockets or additional
reports inside this directory. The candidate requires a standalone
store, one trusted OS user, sync-honoring storage and offline backups.
No distributed availability, branch capacity, external tiers, unattended
upgrades or multi-PB qualification are implied.

Rehearse on a disposable copy first. Stop the writer for the audit,
backup and restore. Compare the source and restored main history and
test application queries. Keep an independently verified, recoverable
pre-upgrade backup and the previous executable. Do not downgrade by
opening a changed store with an older binary. Fence writes and reconcile
any newer acknowledged history before restoring or switching versions.

Release requires independent field evidence, review of the exact
configuration and an explicit owner decision. See `docs/production-releases.md`
in the source tree for the commands and review procedure.
