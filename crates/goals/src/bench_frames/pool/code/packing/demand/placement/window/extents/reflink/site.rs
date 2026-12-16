//! The verified victim file, its pieces and the offline pages that reach them.
use super::super::*;
use crate::bench_frames::pool::code::recovery::Member;
use std::{
    fs::File as Handle,
    io::{Read, Seek, SeekFrom},
};

#[derive(Clone, Copy)]
pub(super) struct Span {
    pub index: usize,
    pub offset: u64,
    pub len: u64,
}

pub(super) struct Extent {
    pub extent: usize,
    pub slot: usize,
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub spans: Vec<Span>,
}

pub(super) fn target(t: &Trial<'_>, extent: usize, slot: usize) -> Result<Extent> {
    let groups = media::groups(t.inv)?;
    let group = groups
        .get(extent)
        .ok_or_else(|| GoalError::Invalid("damaged extent is missing".into()))?;
    let mut offset = 0u64;
    let mut spans = Vec::new();
    for (i, item) in t
        .items
        .iter()
        .enumerate()
        .skip(group.first)
        .take(group.count)
    {
        if roles(item).contains(&slot) {
            let len = item.bytes.div_ceil(2);
            spans.push(Span {
                index: i,
                offset,
                len,
            });
            offset += len;
        }
    }
    ensure(
        !spans.is_empty() && offset == group.lengths[slot],
        "extent length disagrees with its verified pieces",
    )?;
    Ok(Extent {
        extent,
        slot,
        name: group.name.clone(),
        path: t.slot(slot).join(&group.name),
        bytes: group.lengths[slot],
        spans,
    })
}

#[derive(Clone, Copy)]
pub(super) struct Page {
    pub start: usize,
    pub end: usize,
    pub after: u64,
}

pub(super) fn pages(t: &Trial<'_>, page: usize) -> Result<Vec<Page>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for end in media::boundaries(t.inv, page)? {
        let after = if start == 0 {
            0
        } else {
            t.items[start - 1].end
        };
        rows.push(Page { after, start, end });
        start = end;
    }
    Ok(rows)
}

pub(super) fn expected(
    t: &Trial<'_>,
    page: Page,
    target: &Extent,
    case: Case,
    spans: &[Span],
) -> Result<Value> {
    let chunk = &t.items[page.start..page.end];
    let mut members = [Member::default(); 8];
    for item in chunk {
        for slot in roles(item) {
            members[slot].checked += 1;
            members[slot].read_bytes += item.bytes.div_ceil(2);
        }
    }
    let mut rejected = 0;
    if case != Case::Unexamined {
        let bad = &mut members[target.slot];
        bad.written_bytes = target.bytes;
        bad.readback_bytes = target.bytes;
        if matches!(case, Case::WrongLength | Case::Missing) {
            bad.read_bytes = bad
                .read_bytes
                .checked_sub(target.bytes)
                .ok_or_else(|| GoalError::Invalid("target outside repair page".into()))?;
            if case == Case::Missing {
                bad.missing = target.spans.len() as u64;
                bad.created = 1;
            } else {
                bad.damaged = target.spans.len() as u64;
                bad.repaired = 1;
            }
        } else {
            bad.damaged = spans.len() as u64;
            bad.repaired = 1;
            for span in spans {
                let order = roles(&t.items[span.index]);
                rejected += match order.iter().position(|&s| s == target.slot) {
                    Some(0) => 3,
                    Some(1) => 1,
                    Some(_) => 0,
                    None => return Err(GoalError::Invalid("unassigned fault".into())),
                };
            }
        }
    }
    let through = chunk.last().map_or(page.after, |x| x.end);
    Ok(
        json!({"store_id":t.id,"head":t.case.plan.total_commits(),"external_through":t.inv.transactions,
        "external_ranges":t.inv.ranges,"external_bytes":t.inv.object_bytes,"after":page.after,"through":through,
        "next":(through<t.inv.transactions).then_some(through),"group":null,"withhold":null,
        "scanned_ranges":chunk.len(),"shard_bytes":share(chunk),"source_read_bytes":0,
        "pair_checks":chunk.len()+rejected,"pair_rejections":rejected,"members":members}),
    )
}

pub(super) fn apply(case: Case, path: &Path, spans: &[Span]) -> Result<()> {
    match case {
        Case::Missing => {
            fs::remove_file(path)?;
            Ok(())
        }
        Case::WrongLength => {
            let bytes = fs::read(path)?;
            ensure(!bytes.is_empty(), "cannot truncate an empty extent")?;
            fs::write(path, &bytes[..bytes.len() - 1])?;
            Ok(())
        }
        _ => {
            let mut bytes = fs::read(path)?;
            for span in spans {
                let at = usize::try_from(span.offset)
                    .map_err(|_| GoalError::Invalid("damage offset overflow".into()))?;
                ensure(
                    at < bytes.len(),
                    "damage offset outside the verified extent",
                )?;
                bytes[at] ^= 1;
            }
            fs::write(path, bytes)?;
            Ok(())
        }
    }
}

pub(super) fn restored(t: &Trial<'_>, target: &Extent, before: &[u8]) -> Result<()> {
    measure::unchanged(t)?;
    ensure(
        fs::read(&target.path)? == before,
        "repair did not restore the exact verified extent",
    )
}

pub(super) fn reread(handle: &mut Handle) -> Result<Vec<u8>> {
    handle.seek(SeekFrom::Start(0))?;
    let mut out = Vec::new();
    handle.read_to_end(&mut out)?;
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Eligible,
    Multi,
    AllBad,
    WrongLength,
    Missing,
    Unexamined,
}

impl Case {
    pub(super) const ALL: [Self; 6] = [
        Self::Eligible,
        Self::Multi,
        Self::AllBad,
        Self::WrongLength,
        Self::Missing,
        Self::Unexamined,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Eligible => "eligible",
            Self::Multi => "multi",
            Self::AllBad => "all_bad",
            Self::WrongLength => "wrong_length",
            Self::Missing => "missing",
            Self::Unexamined => "unexamined",
        }
    }
}
