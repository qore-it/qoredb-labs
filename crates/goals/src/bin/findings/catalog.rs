//! Read the public checkout, not an archive, a cache or the user's machine.
use qoredb_goals::{
    canonical::{is_sha256, sha256_hex},
    discovery::{DesignNote, Disposition},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

pub type Result<T> = std::result::Result<T, String>;
pub type Cards = BTreeMap<String, Card>;
pub const STATUSES: [&str; 6] = [
    "planned",
    "control",
    "pivot",
    "blocked",
    "equivalent",
    "refine",
];
const BASE: [&str; 4] = ["foundations", "architecture", "early", "recent"];
pub const TRACKS: &str = "docs/research-tracks.md";

#[derive(Serialize)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub goals: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub id: String,
    pub family: String,
    pub title: String,
    pub tracks: Vec<String>,
    pub goals: Vec<String>,
    pub terms: Vec<String>,
    pub control: String,
    pub disposition: String,
    #[serde(default)]
    pub finding: String,
    #[serde(default)]
    pub reopen_if: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub plan: String,
    #[serde(default)]
    pub prior: Vec<String>,
    #[serde(default)]
    pub changed_context: String,
    #[serde(skip)]
    pub detail: String,
    #[serde(skip)]
    pub historical: bool,
    #[serde(skip_deserializing)]
    pub location: String,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub architecture: Option<String>,
}

pub struct Catalog {
    pub tracks: Vec<Track>,
    pub cards: Cards,
    pub designs: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Label {
    id: String,
    title: String,
    tracks: Vec<String>,
    goals: Vec<String>,
    terms: Vec<String>,
    family: Option<String>,
}

pub fn slug(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

pub fn public_file(root: &Path, name: &str) -> Result<String> {
    let rel = Path::new(name);
    if !(name == "README.md" || name.starts_with("docs/"))
        || rel.components().any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err(format!("not a public repository path: {name}"));
    }
    let path = root.join(rel);
    let io = |e| format!("{name}: {e}");
    let meta = path.symlink_metadata().map_err(io)?;
    if !meta.is_file()
        || meta.nlink() != 1
        || meta.len() > 4 << 20
        || path.canonicalize().map_err(io)? != path
    {
        return Err(format!(
            "expected regular public file without symlinks, <=4 MiB: {name}"
        ));
    }
    let text = fs::read_to_string(path).map_err(io)?;
    if text.trim().is_empty() {
        return Err(format!("empty source: {name}"));
    }
    Ok(text)
}

pub fn files(root: &Path, dir: &str, ext: &str, nested: bool) -> Result<Vec<String>> {
    let mut out = vec![];
    let path = root.join(dir);
    if path.canonicalize().map_err(|e| format!("{dir}: {e}"))? != path {
        return Err(format!("linked directory: {dir}"));
    }
    for entry in fs::read_dir(&path).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let base = entry
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF8 file name")?;
        if base.starts_with('.') {
            continue;
        }
        let name = format!("{dir}/{base}");
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        if nested && ty.is_dir() {
            out.extend(files(root, &name, ext, true)?);
        } else if name.ends_with(ext) {
            out.push(name);
        }
    }
    out.sort();
    Ok(out)
}

fn json<T: serde::de::DeserializeOwned>(text: &str, path: &str) -> Result<T> {
    serde_json::from_str(text).map_err(|e| format!("{path}: {e}"))
}

fn labels(values: &[String], allowed: impl Fn(&str) -> bool) -> bool {
    !values.is_empty()
        && values.iter().all(|v| allowed(v))
        && values.iter().collect::<BTreeSet<_>>().len() == values.len()
}

pub fn goal(s: &str) -> bool {
    matches!(s.as_bytes(), [b'G', b'0', b'1'..=b'9'])
}

fn tracks(root: &Path) -> Result<Vec<Track>> {
    let doc = public_file(root, TRACKS)?;
    let mut out = vec![];
    for section in doc.split("\n## ").skip(1) {
        let mut lines = section.lines();
        let (id, name) = lines
            .next()
            .and_then(|line| line.split_once(' '))
            .ok_or("bad research track heading")?;
        let goals: Vec<_> = lines
            .find_map(|s| s.strip_prefix("Goals: "))
            .ok_or("missing track goals")?
            .split_whitespace()
            .map(String::from)
            .collect();
        if id != format!("R{}", out.len() + 1) || name.trim().is_empty() || !labels(&goals, goal) {
            return Err(format!("{TRACKS}: invalid track {id}"));
        }
        out.push(Track {
            id: id.into(),
            name: name.into(),
            goals,
        });
    }
    if out.len() != 7
        || out
            .iter()
            .flat_map(|t| &t.goals)
            .collect::<BTreeSet<_>>()
            .len()
            != 9
    {
        return Err("expected R1–R7 covering G01–G09".into());
    }
    Ok(out)
}

fn import(root: &Path, cards: &mut Cards) -> Result<usize> {
    let path = "docs/findings/designs.json";
    let raw: Vec<Label> = json(&public_file(root, path)?, path)?;
    let mut count = raw.len();
    let mut tags: BTreeMap<_, _> = raw.into_iter().map(|t| (t.id.clone(), t)).collect();
    if tags.len() != count {
        return Err(format!("{path}: duplicate design label"));
    }
    let mut evidence = BTreeMap::new();
    for name in files(root, "docs/research", ".json", true)? {
        let text = public_file(root, &name)?;
        let obj: serde_json::Value = json(&text, &name)?;
        if obj["schema"] != "qoredb-goals/design/v1" {
            continue;
        }
        let note: DesignNote = json(&text, &name)?;
        let id = name
            .strip_prefix("docs/research/")
            .unwrap()
            .strip_suffix(".json")
            .unwrap()
            .replace('/', "-");
        note.task.validate().map_err(|e| format!("{name}: {e}"))?;
        if !is_sha256(&note.evidence_sha256) || !is_sha256(&note.change.plan_sha256) {
            return Err(format!("{name}: malformed design pins"));
        }
        if let Some(old) = evidence.insert(note.evidence_sha256, id.clone()) {
            return Err(format!(
                "{id}: repeated design evidence from {old}; link it instead"
            ));
        }
        let disposition = match note.disposition {
            Disposition::Pivot => "pivot",
            Disposition::Blocked => "blocked",
            Disposition::Refine => "refine",
            Disposition::Equivalent => "equivalent",
        };
        let detail = format!(
            "{} {} {} {} {} {} {} {}",
            note.task.failure_family,
            note.hypothesis,
            note.change.mechanism,
            note.change.binding_constraint,
            note.change.displaced_work,
            note.change.stop_if,
            note.change.distinguishing_case,
            note.prior_art.join(" ")
        );
        let Some(tag) = tags.remove(&id) else {
            // New public v1 notes use the same per-experiment card and
            // prior-work checks as Markdown reports, not the legacy list.
            let c = cards
                .get_mut(&id)
                .ok_or_else(|| format!("unindexed public design: {name}"))?;
            if c.historical
                || c.source != name
                || c.disposition != disposition
                || c.control != note.change.strongest_control
                || !c.finding.is_empty()
                || !c.reopen_if.is_empty()
                || sha256_hex(public_file(root, &c.plan)?.as_bytes()) != note.change.plan_sha256
            {
                return Err(format!(
                    "{}: design must match card, plan and control; results come from the note",
                    c.id
                ));
            }
            c.finding = note.finding;
            c.reopen_if = note.reopen_if;
            c.detail = detail;
            c.location = name;
            count += 1;
            continue;
        };
        let card = Card {
            id: id.clone(),
            title: tag.title,
            tracks: tag.tracks,
            goals: tag.goals,
            terms: tag.terms,
            family: tag.family.unwrap_or(note.task.failure_family),
            control: note.change.strongest_control,
            disposition: disposition.into(),
            finding: note.finding,
            reopen_if: note.reopen_if,
            source: name.clone(),
            location: name,
            detail,
            historical: true,
            prior: vec![],
            changed_context: note
                .revisit
                .map(|r| r.changed_assumption)
                .unwrap_or_default(),
            plan: String::new(),
            architecture: None,
        };
        if cards.insert(id.clone(), card).is_some() {
            return Err(format!("duplicate ID {id}"));
        }
    }
    if !tags.is_empty() {
        return Err(format!("missing design source(s): {:?}", tags.keys()));
    }
    Ok(count)
}

fn section(arch: &str, code: &str) -> Result<(String, String, String)> {
    let marker = format!("## {code} — ");
    let mut lines = arch.lines().enumerate();
    let (n, title) = lines
        .find(|(_, s)| s.starts_with(&marker))
        .ok_or_else(|| format!("missing architecture section {code}"))?;
    let detail = lines
        .map(|(_, s)| s)
        .take_while(|s| !s.starts_with("## "))
        .collect::<Vec<_>>()
        .join(" ");
    Ok((
        format!("docs/architecture.md:{}", n + 1),
        title[3..].into(),
        detail,
    ))
}

fn attach(root: &Path, c: &mut Card, arch: &str) -> Result<()> {
    if c.disposition == "planned" {
        if !c.finding.is_empty() || !c.source.is_empty() || !c.reopen_if.is_empty() {
            return Err(format!("{}: plan cannot claim a result", c.id));
        }
        c.location = c.plan.clone();
    } else if !c.historical && c.source.ends_with(".json") {
        // Resolved by import, which also checks the original plan digest.
        return Ok(());
    } else {
        if c.finding.trim().is_empty() || c.reopen_if.trim().is_empty() {
            return Err(format!("{}: missing finding or reopening test", c.id));
        }
        c.location = c.source.clone();
    }
    if let Some(code) = c.location.strip_prefix("docs/architecture.md#") {
        (c.location, _, c.detail) = section(arch, code)?;
    } else {
        if !c.location.ends_with(".md") {
            return Err(format!("{}: expected Markdown source", c.id));
        }
        c.detail = public_file(root, &c.location)?;
    }
    Ok(())
}

pub fn load(root: &Path) -> Result<Catalog> {
    let tracks = tracks(root)?;
    let mut cards = Cards::new();
    let arch = public_file(root, "docs/architecture.md")?;
    for file in files(root, "docs/findings", ".json", false)? {
        let stem = file
            .trim_start_matches("docs/findings/")
            .strip_suffix(".json")
            .unwrap();
        if stem == "designs" {
            continue;
        }
        let text = public_file(root, &file)?;
        let historical = BASE.contains(&stem);
        if !historical && !json::<serde_json::Value>(&text, &file)?["prior"].is_array() {
            return Err(format!(
                "{file}: declare prior IDs (an empty array only for a new family)"
            ));
        }
        let entries: Vec<Card> = if historical {
            json(&text, &file)?
        } else {
            vec![json(&text, &file)?]
        };
        for mut entry in entries {
            if !historical && entry.id != stem {
                return Err(format!("{file}: ID must match filename"));
            }
            entry.historical = historical;
            attach(root, &mut entry, &arch)?;
            let id = entry.id.clone();
            if cards.insert(id.clone(), entry).is_some() {
                return Err(format!("{file}: duplicate ID {id}"));
            }
        }
    }
    let designs = import(root, &mut cards)?;
    // Freeze only the IDs in the migration, not their text or the number
    // of later results. A dropped legacy file must not make an idea look new.
    let legacy = cards
        .values()
        .filter(|c| c.historical)
        .map(|c| c.id.as_str())
        .collect::<Vec<_>>()
        .join(",");
    if sha256_hex(legacy.as_bytes())
        != "0386f240dd7cff5ba43f2bb6c69e6ada8daa3a560e3c5d3c6c56367e34eedb4e"
    {
        return Err(
            "legacy inventory changed: restore the original 148 IDs; add new work in its own file"
                .into(),
        );
    }
    // Later architecture sections are commentary on the same numbered
    // study, not another result. Attach both sources without double-counting.
    for n in 60..=77 {
        let code = format!("D{n:03}");
        let (location, title, body) = section(&arch, &code)?;
        let card = cards
            .values_mut()
            .find(|c| c.historical && c.terms.contains(&code) && c.id != "lifecycle-logical-070")
            .ok_or_else(|| format!("missing associated design for {code}"))?;
        card.architecture = Some(location);
        card.terms.extend([title, format!("arch-d{n:03}")]);
        card.detail.push(' ');
        card.detail.push_str(&body);
    }
    for (id, c) in &cards {
        if !slug(id)
            || c.location.is_empty()
            || !slug(&c.family)
            || !STATUSES.contains(&c.disposition.as_str())
            || [&c.title, &c.control].iter().any(|s| s.trim().is_empty())
            || !labels(&c.tracks, |r| tracks.iter().any(|t| t.id == r))
            || !labels(&c.goals, goal)
            || !labels(&c.terms, |s| !s.trim().is_empty())
        {
            return Err(format!(
                "{id}: invalid name, family, status, control, terms, tracks or goals"
            ));
        }
    }
    for n in 1..=59 {
        let id = format!("arch-d{n:03}");
        if cards
            .get(&id)
            .is_none_or(|c| c.source != format!("docs/architecture.md#D{n:03}"))
        {
            return Err(format!("missing or misdirected architecture record {id}"));
        }
    }
    for src in files(root, "docs/studies", ".md", true)? {
        if !cards.values().any(|c| c.source == src) {
            return Err(format!("unindexed study: {src}"));
        }
    }
    super::lineage::validate(root, &cards)?;
    Ok(Catalog {
        tracks,
        cards,
        designs,
    })
}
