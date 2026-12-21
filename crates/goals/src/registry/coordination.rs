//! Read-only exchange at the source/production boundary. No peer-supplied paths or commands.
use super::*;
use crate::canonical::digest_of;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

mod surfaces;
#[cfg(test)]
mod tests;

const LABS: &str = "qoredb-labs";
const OWNER: &str = "qoredb";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Peer {
    schema: String,
    project: String,
    peer: String,
    accepted_peer_sha256: Option<String>,
    source_head: String,
    history_heads: BTreeMap<String, String>,
    notices: Vec<Notice>,
    acknowledged: Vec<String>,
    resolved: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Notice {
    id: String,
    severity: Severity,
    area: String,
    summary: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Severity {
    Major,
    Critical,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    project: String,
    candidate: String,
    revision: String,
    source_sha256: String,
}

fn peer(root: &Path, project: &str, other: &str) -> Result<Peer> {
    let v: Peer = serde_json::from_slice(&surfaces::read(root, "coordination.json")?)?;
    check(
        v.schema == "qoredb/coordination/v1" && v.project == project && v.peer == other,
        "missing or incorrect peer identity",
    )?;
    check(
        v.accepted_peer_sha256.as_deref().is_none_or(digest) && digest(&v.source_head),
        "invalid coordination baseline",
    )?;
    check(
        v.notices.len() <= 256 && v.history_heads.len() <= 256,
        "too many notices or installations",
    )?;
    for (key, head) in &v.history_heads {
        validate_token("installation", key)?;
        check(digest(head), "invalid production head")?;
    }
    for pins in [&v.acknowledged, &v.resolved] {
        let mut seen = BTreeSet::new();
        check(
            pins.len() <= 256 && pins.iter().all(|h| digest(h) && seen.insert(h)),
            "invalid or repeated notice reference",
        )?;
    }
    Ok(v)
}

fn notices(
    issuer: &Peer,
    recipient: &Peer,
    blockers: &mut Vec<String>,
    labs_inbox: &mut Vec<String>,
) -> Result<Vec<Value>> {
    let mut ids = BTreeSet::new();
    let mut hashes = BTreeSet::new();
    let mut results = vec![];
    for note in &issuer.notices {
        validate_token("notice", &note.id)?;
        validate_token("area", &note.area)?;
        check(
            ids.insert(&note.id)
                && !note.summary.trim().is_empty()
                && note.summary.len() <= 500
                && !note.summary.chars().any(char::is_control),
            "duplicate notice or invalid summary",
        )?;
        let hash = digest_of(&("qoredb/notice/v1", &issuer.project, note))?;
        let acknowledged = recipient.acknowledged.contains(&hash);
        let resolved = issuer.resolved.contains(&hash);
        if !acknowledged {
            let inbox = if recipient.project == LABS {
                &mut *labs_inbox
            } else {
                &mut *blockers
            };
            inbox.push(format!(
                "{} must review {}:{}",
                recipient.project, issuer.project, note.id
            ));
        }
        if note.severity == Severity::Critical && !resolved {
            blockers.push(format!(
                "{} must resolve critical notice {}",
                issuer.project, note.id
            ));
        }
        results.push(json!({"from":issuer.project,"notice":note,"sha256":hash,"acknowledged":acknowledged,"resolved":resolved}));
        hashes.insert(hash);
    }
    if recipient
        .acknowledged
        .iter()
        .chain(&issuer.resolved)
        .any(|h| !hashes.contains(h))
    {
        blockers.push(format!(
            "{} has missing or rewritten notices",
            issuer.project
        ));
    }
    Ok(results)
}

fn anchor<T>(entries: &[Entry<T>], head: &str) -> Result<usize> {
    entries
        .iter()
        .position(|e| e.sha256 == head)
        .map(|i| i + 1)
        .ok_or_else(|| {
            GoalError::Invalid("reviewed journal head lost: truncation or divergence".into())
        })
}

fn history_dirs(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let history = root.join("history");
    check(
        history.symlink_metadata()?.is_dir(),
        "missing or linked history root",
    )?;
    let mut paths = BTreeMap::new();
    for item in fs::read_dir(&history)? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| GoalError::Invalid("invalid installation name".into()))?;
        if name == "README.md" && item.file_type()?.is_file() {
            continue;
        }
        validate_token("installation", &name)?;
        check(
            item.file_type()?.is_dir() && paths.len() < 256,
            "invalid or excessive history directories",
        )?;
        paths.insert(name, item.path());
    }
    Ok(paths)
}

fn histories(
    owner: &Path,
    peers: [&Peer; 2],
    sources: &[Entry<Proposal>],
    selection: &Selection,
    blockers: &mut Vec<String>,
) -> Result<BTreeMap<String, Value>> {
    let dirs = history_dirs(owner)?;
    for p in peers {
        check(
            p.history_heads.keys().all(|name| dirs.contains_key(name)),
            "reviewed installation missing",
        )?;
    }
    let mut views = BTreeMap::new();
    for (name, path) in &dirs {
        let (state, events) = apply_history(&journal::read(path)?, sources, None)?;
        check(
            state.installation.as_ref() == Some(name),
            "installation identity differs from directory",
        )?;
        let mut unseen = BTreeMap::new();
        for p in peers {
            let after = p
                .history_heads
                .get(name)
                .map(|pin| anchor(&events, pin))
                .transpose()?
                .unwrap_or(0);
            unseen.insert(&p.project, events.len() - after);
        }
        let mut open = vec![];
        for (id, r) in &state.releases {
            for (case, pin) in &r.open_regressions {
                open.push(json!({"release":id,"source_sha256":r.source_sha256,"case":case,"evidence_sha256":pin}));
                if r.source_sha256 == selection.source_sha256 {
                    blockers.push(format!(
                        "{name}/{id}: open regression {case} on selected source"
                    ));
                }
            }
        }
        let last = events
            .last()
            .ok_or_else(|| GoalError::Invalid("empty installation".into()))?;
        views.insert(name.clone(),json!({"head":last.sha256,"total":events.len(),"unseen":unseen,
            "active":state.active,"last_release":last.item.release,"last_action":last.item.action,"open_regressions":open}));
    }
    check(
        dirs == history_dirs(owner)?,
        "production histories changed during read",
    )?;
    Ok(views)
}

/// Compare both owners' reviewed snapshots, immutable source references and operational signals.
pub fn status(labs: &Path, production: &Path) -> Result<Value> {
    let labs = labs.canonicalize()?;
    let production = production.canonicalize()?;
    check(
        !labs.starts_with(&production) && !production.starts_with(&labs),
        "project roots must be disjoint",
    )?;
    let l = peer(&labs, LABS, OWNER)?;
    let p = peer(&production, OWNER, LABS)?;
    let labs_surface = surfaces::summarize(&labs, surfaces::LABS_FILES)?;
    let production_surface = surfaces::summarize(&production, surfaces::PRODUCTION_FILES)?;
    let source: Selection = production_surface.parse(&production, "source.json")?;
    let registry = labs.join("registry");
    let entries = validate_sources(&journal::read(&registry)?, None)?;
    let selection = anchor(&entries, &source.source_sha256)?;
    let selected = &entries[selection - 1].item;
    check(
        source.project == LABS
            && source.candidate == selected.name
            && source.revision == selected.source.revision,
        "production source.json does not match the registered source",
    )?;
    let labs_seen = anchor(&entries, &l.source_head)?;
    let prod_seen = anchor(&entries, &p.source_head)?;
    let mut blockers = vec![];
    let mut labs_inbox = vec![];
    if prod_seen < selection {
        blockers.push("production has not reviewed the selected registry entry".into());
    }
    for (owner, observed, inbox) in [
        (&p, &labs_surface, &mut blockers),
        (&l, &production_surface, &mut labs_inbox),
    ] {
        if owner.accepted_peer_sha256.as_ref() != Some(&observed.sha256) {
            inbox.push(format!(
                "{} must review the shared files in {}",
                owner.project, owner.peer
            ));
        }
    }
    let mut issues = notices(&l, &p, &mut blockers, &mut labs_inbox)?;
    issues.extend(notices(&p, &l, &mut blockers, &mut labs_inbox)?);
    let installs = histories(&production, [&l, &p], &entries, &source, &mut blockers)?;
    let candidate = surfaces::candidate(
        &production,
        &production_surface,
        &source,
        &selected.source.version,
        &mut blockers,
    )?;
    let head = &entries.last().expect("selected entry").sha256;
    check(
        digest_of(&l)? == digest_of(&peer(&labs, LABS, OWNER)?)?
            && digest_of(&p)? == digest_of(&peer(&production, OWNER, LABS)?)?,
        "peer declarations changed during review",
    )?;
    let production_holds = blockers.clone();
    blockers.extend(labs_inbox);
    Ok(
        json!({"schema":"qoredb/project-status/v1","ready":blockers.is_empty(),"blockers":blockers,
        "production_holds":production_holds,
        "source":source,"candidate":candidate,"registry_head":head,"unseen_sources":{LABS:entries.len()-labs_seen,OWNER:entries.len()-prod_seen},
        "new_candidates":entries[prod_seen..].iter().map(|e|json!({"name":e.item.name,"sha256":e.sha256,"revision":e.item.source.revision})).collect::<Vec<_>>(),
        "surfaces":{LABS:labs_surface,OWNER:production_surface},"notices":issues,"installations":installs,
        "production_approved":false,"deployment_authorized":false}),
    )
}
