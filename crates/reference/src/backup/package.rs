//! Package layout: copy, read-only re-derivation, and structural checks.
//!
//! `qoredb::backup` reads evidence with a read-only database handle, but the
//! engine's `Store` opens for writing and may rewrite a store file on open. No
//! package or evidence store is therefore opened directly: every probe, audit and
//! replica check runs on a private copy restored inside the operation.

use std::fs;
use std::path::Path;

use qoredb::backup::{self, BackupOptions, Report};
use qoredb::quorum::{Config, Head};
use qoredb::{PageLimits, Selector, Store, StoreId, StoreOptions};

use super::layout::{Member, STORES, expect_entries};
use super::seal::{Costs, MemberSeal, SEAL_SCHEMA, Seal, StoreSeal};

pub(super) const COPY: BackupOptions = BackupOptions {
    max_bytes: super::MAX_BYTES,
};
const AUDIT_CACHE: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};
/// The engine's durable quorum status row. It is read only to prove membership
/// and that no member is parked mid-transfer; it is never authority for content.
const STATUS: &str = "quorum/v1";
const STATUS_MAX_BYTES: usize = 64 * 1024;

/// The durable facts one ledger reports about itself.
pub(super) struct Probe {
    pub(super) config: Config,
    pub(super) member: u8,
    pub(super) term: u64,
    pub(super) head: Head,
    pub(super) pending: bool,
    pub(super) enrolled: Option<u64>,
}

/// One store package as `qoredb::backup` verified it, read-only.
pub(super) struct Fact {
    pub(super) member: &'static str,
    pub(super) store: &'static str,
    pub(super) id: StoreId,
    pub(super) sha256: String,
    pub(super) bytes: u64,
    pub(super) frames: u64,
}

/// Copy every visible store of every member into a fresh package.
pub(super) fn copy(root: &Path, plan: &[Member], package: &Path) -> crate::Result<u64> {
    let members = package.join("members");
    super::io(fs::create_dir(&members))?;
    let mut total = 0u64;
    for m in plan {
        let dir = members.join(m.name);
        super::io(fs::create_dir(&dir))?;
        super::io(fs::create_dir(dir.join("data")))?;
        for name in STORES {
            let report = backup::backup(&root.join(m.name).join(name), &dir.join(name), COPY)
                .map_err(|error| format!("copy member {} {name}: {error}", m.name))?;
            total = charge(total, report.physical_bytes, m.name)?;
        }
        super::layout::sync(&dir.join("data"))?;
        super::layout::sync(&dir)?;
    }
    super::layout::sync(&members)?;
    super::layout::sync(package)?;
    Ok(total)
}

/// Restore every store package into a tree shaped like a quorum root.
pub(super) fn restore_tree(
    package: &Path,
    plan: &[Member],
    dest: &Path,
) -> crate::Result<Vec<Report>> {
    let mut reports = Vec::with_capacity(plan.len() * STORES.len());
    for m in plan {
        let dir = dest.join(m.name);
        super::io(fs::create_dir(&dir))?;
        super::io(fs::create_dir(dir.join("data")))?;
        for name in STORES {
            let report = backup::restore(
                &package.join("members").join(m.name).join(name),
                &dir.join(name),
                COPY,
            )
            .map_err(|error| format!("restore member {} {name}: {error}", m.name))?;
            reports.push(report);
        }
        super::layout::sync(&dir.join("data"))?;
        super::layout::sync(&dir)?;
    }
    super::layout::sync(dest)?;
    Ok(reports)
}

/// Re-derive a seal from the package without ever opening a package store.
pub(super) fn seal(package: &Path, plan: &[Member], config: &Config) -> crate::Result<Seal> {
    check_tree(package, plan)?;
    let facts = facts(package, plan, config.domain)?;

    // The scratch copy lives outside the evidence and package parents: opening a
    // store may rewrite it, and verification must not touch either directory.
    let check = super::scratch::Cleanup::create(&std::env::temp_dir(), "backup-check")?;
    let restored = restore_tree(package, plan, check.path())?;
    expect_reports_facts(&restored, plan, &facts)?;

    let mut members = Vec::with_capacity(plan.len());
    let mut head: Option<Head> = None;
    let mut costs = Costs::default();
    for (index, m) in plan.iter().enumerate() {
        let dir = check.path().join(m.name);
        let probe = probe(&dir.join("ledger"))?;
        if probe.config != *config {
            return Err(format!(
                "member {} carries a different configuration or domain",
                m.name
            ));
        }
        if probe.member != m.id {
            return Err(format!(
                "member {} stores member id {} in its own ledger",
                m.name, probe.member
            ));
        }
        if probe.pending {
            return Err(format!(
                "member {} holds an unlearned ballot: the quorum is not closed",
                m.name
            ));
        }
        if let Some(generation) = probe.enrolled
            && generation != config.generation
        {
            return Err(format!(
                "member {} is enrolled for generation {generation}, not {}: interrupted transfer",
                m.name, config.generation
            ));
        }
        if !m.voter && probe.term != 0 {
            return Err(format!(
                "the preserved learner must be a nonvoter at term 0, not term {}",
                probe.term
            ));
        }
        if m.voter {
            match &head {
                Some(existing) if *existing != probe.head => {
                    return Err("voting members disagree about the head".into());
                }
                Some(_) => {}
                None => head = Some(probe.head.clone()),
            }
        }
        let mut stores = Vec::with_capacity(STORES.len());
        let mut member_costs = Costs::default();
        for (offset, &name) in STORES.iter().enumerate() {
            let fact = &facts[index * STORES.len() + offset];
            let audit = audit(&dir.join(name))?;
            member_costs.merge(audit);
            stores.push(StoreSeal {
                name: name.to_owned(),
                store: fact.id,
                sha256: fact.sha256.clone(),
                bytes: fact.bytes,
                frames: fact.frames,
                audit,
            });
        }
        costs.merge(member_costs);
        members.push(MemberSeal {
            name: m.name.to_owned(),
            member: probe.member,
            voter: m.voter,
            term: probe.term,
            head: probe.head,
            stores,
        });
    }
    let head = head.ok_or("package holds no voting member")?;
    let stores = members.iter().map(|member| member.stores.len()).sum();
    let mut sealed = Seal {
        schema: SEAL_SCHEMA.to_owned(),
        config: *config,
        head,
        sha256: String::new(),
        bytes: facts.iter().map(|fact| fact.bytes).sum(),
        stores,
        members,
        costs,
    };
    sealed.sha256 = super::seal::digest(&sealed)?;
    super::check::validate(check.path(), plan, &sealed)?;
    Ok(sealed)
}

/// Verify each store package read-only and prove the identities are unique and
/// the views all carry the trusted domain.
fn facts(package: &Path, plan: &[Member], domain: StoreId) -> crate::Result<Vec<Fact>> {
    let mut facts = Vec::with_capacity(plan.len() * STORES.len());
    let mut identities: Vec<StoreId> = Vec::new();
    let mut total = 0u64;
    for m in plan {
        for name in STORES {
            let dir = package.join("members").join(m.name).join(name);
            let report = backup::verify(&dir, COPY)
                .map_err(|error| format!("verify member {} {name}: {error}", m.name))?;
            total = charge(total, report.physical_bytes, m.name)?;
            if name == "view" {
                if report.store.store_id != domain {
                    return Err(format!(
                        "member {} view carries a foreign domain: mixed or swapped store",
                        m.name
                    ));
                }
            } else {
                if identities.contains(&report.store.store_id) {
                    return Err(format!(
                        "store identity reused at member {} {name}: swapped or copied store",
                        m.name
                    ));
                }
                identities.push(report.store.store_id);
            }
            facts.push(Fact {
                member: m.name,
                store: name,
                id: report.store.store_id,
                sha256: report.sha256,
                bytes: report.physical_bytes,
                frames: report.store.stored_frame_bytes,
            });
        }
    }
    Ok(facts)
}

/// Restored or copied reports must equal the sealed store entries.
pub(super) fn expect_reports(
    reports: &[Report],
    plan: &[Member],
    seal: &Seal,
) -> crate::Result<()> {
    if reports.len() != plan.len() * STORES.len() || reports.len() != seal.stores {
        return Err("store package count does not match the seal".into());
    }
    for (index, report) in reports.iter().enumerate() {
        let member = &seal.members[index / STORES.len()];
        let store = &member.stores[index % STORES.len()];
        if report.sha256 != store.sha256
            || report.physical_bytes != store.bytes
            || report.store.store_id != store.store
        {
            return Err(format!(
                "restored member {} {} does not match the sealed store",
                member.name, store.name
            ));
        }
    }
    Ok(())
}

fn expect_reports_facts(reports: &[Report], plan: &[Member], facts: &[Fact]) -> crate::Result<()> {
    if reports.len() != facts.len() || reports.len() != plan.len() * STORES.len() {
        return Err("restored store count does not match the package".into());
    }
    for (index, report) in reports.iter().enumerate() {
        let fact = &facts[index];
        if report.sha256 != fact.sha256
            || report.physical_bytes != fact.bytes
            || report.store.store_id != fact.id
        {
            return Err(format!(
                "restored member {} {} does not match its package",
                fact.member, fact.store
            ));
        }
    }
    Ok(())
}

/// Read one ledger's own durable status, without repair and without writing.
pub(super) fn probe(ledger: &Path) -> crate::Result<Probe> {
    let store = Store::open_without_full_repair(ledger, AUDIT_CACHE)
        .map_err(|error| format!("open ledger {}: {error}", ledger.display()))?;
    let cut = store
        .pin(None)
        .map_err(|error| format!("read {}: {error}", ledger.display()))?;
    let version = store
        .point(cut, STATUS, Selector::Latest)
        .map_err(|error| format!("read quorum status in {}: {error}", ledger.display()))?
        .ok_or_else(|| format!("{} holds no quorum status row", ledger.display()))?;
    let payload = version
        .operation
        .payload()
        .ok_or_else(|| format!("{} quorum status is a deletion", ledger.display()))?;
    if payload.len() > STATUS_MAX_BYTES {
        return Err(format!("{} quorum status is too large", ledger.display()));
    }
    let value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|_| format!("{} quorum status is not readable JSON", ledger.display()))?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{} quorum status is not an object", ledger.display()))?;
    let field = |name: &str| {
        object
            .get(name)
            .ok_or_else(|| format!("{} quorum status has no {name}", ledger.display()))
    };
    let config: Config = serde_json::from_value(field("config")?.clone()).map_err(|_| {
        format!(
            "{} quorum status has no usable configuration",
            ledger.display()
        )
    })?;
    let member = u8::try_from(as_u64(field("member")?, ledger, "member")?).map_err(|_| {
        format!(
            "{} quorum status has an unusable member id",
            ledger.display()
        )
    })?;
    let term = as_u64(field("term")?, ledger, "term")?;
    let head: Head = serde_json::from_value(field("head")?.clone())
        .map_err(|_| format!("{} quorum status has no usable head", ledger.display()))?;
    let pending = object
        .get("accepted")
        .is_some_and(|accepted| !accepted.is_null());
    let enrolled = match object.get("enrollment") {
        None => None,
        Some(value) if value.is_null() => None,
        Some(value) => {
            let generation = value
                .get("generation")
                .ok_or_else(|| format!("{} enrollment has no generation", ledger.display()))?;
            Some(as_u64(generation, ledger, "enrollment generation")?)
        }
    };
    Ok(Probe {
        config,
        member,
        term,
        head,
        pending,
        enrolled,
    })
}

fn as_u64(value: &serde_json::Value, ledger: &Path, what: &str) -> crate::Result<u64> {
    value
        .as_u64()
        .ok_or_else(|| format!("{} quorum status has no usable {what}", ledger.display()))
}

/// One full read-only audit walk over an entire store.
pub(super) fn audit(dir: &Path) -> crate::Result<Costs> {
    let store = Store::open_without_full_repair(dir, AUDIT_CACHE)
        .map_err(|error| format!("open {}: {error}", dir.display()))?;
    let cut = store
        .pin(None)
        .map_err(|error| format!("read {}: {error}", dir.display()))?;
    let mut after = 0u64;
    let mut costs = Costs::default();
    loop {
        let page = store
            .audit_page(cut, after, PageLimits::default())
            .map_err(|error| format!("audit {}: {error}", dir.display()))?;
        costs.transactions += page.transactions as u64;
        costs.events += page.events as u64;
        costs.logical_payload_bytes += page.logical_payload_bytes;
        costs.decoded_bytes += page.decoded_bytes as u64;
        match page.next {
            Some(next) if next > after => after = next,
            Some(_) => {
                return Err(format!(
                    "audit {} could not advance past a page budget",
                    dir.display()
                ));
            }
            None => break,
        }
    }
    Ok(costs)
}

fn charge(total: u64, bytes: u64, member: &str) -> crate::Result<u64> {
    let total = total
        .checked_add(bytes)
        .ok_or_else(|| "package byte count overflow".to_string())?;
    if total > super::MAX_BYTES {
        return Err(format!(
            "package exceeds the {} byte sealed limit at member {member}",
            super::MAX_BYTES
        ));
    }
    Ok(total)
}

/// The package holds exactly the sealed members, stores and backup files.
fn check_tree(package: &Path, plan: &[Member]) -> crate::Result<()> {
    super::layout::ensure_real_dir(package)?;
    expect_entries(package, &["members"], "package")?;
    let members = package.join("members");
    super::layout::ensure_real_dir(&members)?;
    let mut expected: Vec<&str> = plan.iter().map(|m| m.name).collect();
    expected.sort_unstable();
    expect_entries(&members, &expected, "package members")?;
    for m in plan {
        let member = members.join(m.name);
        super::layout::ensure_real_dir(&member)?;
        expect_entries(&member, &["data", "ledger", "view"], "package member")?;
        expect_entries(&member.join("data"), &["a", "b"], "package member data")?;
        for name in STORES {
            let store = member.join(name);
            expect_entries(&store, &["manifest.json", "store.qdb"], "store package")?;
            for file in ["manifest.json", "store.qdb"] {
                let path = store.join(file);
                let meta = super::io(fs::symlink_metadata(&path))?;
                if !meta.file_type().is_file() || meta.file_type().is_symlink() {
                    return Err(format!("{} is not a regular file", path.display()));
                }
            }
        }
    }
    Ok(())
}
