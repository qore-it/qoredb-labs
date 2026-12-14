use super::*;
use qoredb_goals::{
    canonical::digest_of,
    temporal::{
        Choice,
        pages::{self, Request, Scan},
        reader::{Meter, Query, State},
    },
};
use std::collections::BTreeSet;

pub(super) fn mistake(shape: &str, facts: &[Fact]) -> Result<Value> {
    for key in 0..KEYS {
        let k = facts[key].key;
        for b in 0..3 {
            for cut in 10..=18 {
                for t in -1..=64 {
                    let Some(actual) = temporal::reference(facts, k, b, cut, Choice::Effective(t))
                    else {
                        continue;
                    };
                    let band = if t >= 30 { b as usize + 1 } else { 0 };
                    let naive = key * 4 + band;
                    let required = temporal::ordinal(shape, "Formula", key, actual.band.into());
                    if naive != required {
                        return Ok(json!({"key":k,"branch":b,"cut":cut,"t":t,"predicted":naive,
                            "required":required,"version":actual.version}));
                    }
                }
            }
        }
    }
    Err("failed to falsify invalid shortcut".into())
}

fn pages_of(
    r: &mut Reader,
    request: Request,
    fence: Fence,
    expected: &[Fact],
) -> Result<(usize, usize)> {
    let mut cursor = None;
    let mut items = vec![];
    let mut count = 0;
    let mut examined = 0;
    loop {
        let page = request.scan(r, fence, fence, cursor, 5)?;
        count += 1;
        if count > 256 || page.examined > 5 || page.items.len() > page.examined as usize {
            return Err("unbounded page".into());
        }
        examined += page.examined as usize;
        for row in page.items {
            items.push(row.selected.ok_or("unidentified range result")?);
        }
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    if expected != items {
        return Err("range selection was not complete and ordered".into());
    }
    Ok((count, examined))
}

fn controls(r: &mut Reader, shape: &str, facts: &[Fact], f: Fence) -> Result<Vec<&'static str>> {
    let q = Query {
        key: facts[0].key,
        branch: 1,
        cut: 18,
        page: 1,
        choice: Choice::Latest,
    };
    let last = r.point(q, f, f)?.selected.ok_or("missing branch head")?;
    let other = r
        .point(Query { branch: 2, ..q }, f, f)?
        .selected
        .ok_or("missing sibling head")?;
    let mut held = vec![];
    let mut require = |name, ok: bool| -> Result<()> {
        if !ok {
            return Err(format!("control failed: {name}").into());
        }
        held.push(name);
        Ok(())
    };
    require(
        "private",
        last.version != other.version && last.position == other.position,
    )?;
    for (name, new) in [
        ("revoked", Fence { branches: 1, ..f }),
        ("tenant", Fence { tenant: 0, ..f }),
        ("epoch", Fence { epoch: 5, ..f }),
        (
            "stale",
            Fence {
                anchor: [99; 32],
                ..f
            },
        ),
    ] {
        let denied = r.point(q, f, new)?;
        require(
            name,
            denied.state == State::Unauthorized
                && denied.payload.is_none()
                && denied.selected.is_none()
                && r.transaction(1, 18, f, new).is_err(),
        )?;
    }
    let purged = Fence {
        purged: Some(last.version),
        ..f
    };
    let missing = r.point(q, purged, purged)?;
    require(
        "purge",
        missing.state == State::NotRetained && !missing.hit() && missing.payload.is_none(),
    )?;
    require(
        "coverage",
        r.point(Query { cut: 19, ..q }, f, f)?.state == State::CoverageGap,
    )?;
    require(
        "sibling",
        r.point(
            Query {
                choice: Choice::Exact(other.version),
                ..q
            },
            f,
            f,
        )?
        .state
            == State::Absent,
    )?;
    require(
        "unknown",
        r.point(
            Query {
                choice: Choice::Exact(0),
                ..q
            },
            f,
            f,
        )?
        .state
            == State::Absent,
    )?;
    require(
        "absent_key",
        r.point(Query { key: 999, ..q }, f, f)?.state == State::NeverExisted,
    )?;
    let previous = r.point(
        Query {
            cut: 1,
            page: 0,
            ..q
        },
        f,
        f,
    )?;
    let next = r.point(
        Query {
            cut: 2,
            page: 0,
            ..q
        },
        f,
        f,
    )?;
    let old = previous.payload.ok_or("missing old value")?;
    let current = next.payload.ok_or("missing current value")?;
    let word = &old[..12];
    require(
        "selection_before_match",
        old.windows(12).any(|s| s == word)
            && !current.windows(12).any(|s| s == word)
            && previous.selected != next.selected,
    )?;
    let context = Request {
        branch: 1,
        cut: 18,
        page: 2,
        query: Scan::Keys {
            first: q.key,
            last: q.key + 1,
            choice: Choice::Latest,
            literal: true,
        },
    };
    require(
        "literal_absence",
        context.scan(r, f, f, None, 1)?.items.is_empty(),
    )?;
    let scan = Request {
        branch: 1,
        cut: 18,
        page: 1,
        query: Scan::All { key: q.key },
    };
    let page = scan.scan(r, f, f, None, 3)?;
    require(
        "cursor",
        page.next.is_some()
            && Request { branch: 2, ..scan }
                .scan(r, f, f, page.next, 3)
                .is_err()
            && Request { cut: 17, ..scan }
                .scan(r, f, f, page.next, 3)
                .is_err()
            && scan.scan(r, f, purged, page.next, 3).is_err(),
    )?;
    if matches!(shape, "Corrections" | "Gaps") {
        let bound = Choice::Effective(3);
        require(
            "late_insert",
            r.point(
                Query {
                    cut: 9,
                    choice: bound,
                    ..q
                },
                f,
                f,
            )?
            .state
                == State::NeverExisted
                && r.point(
                    Query {
                        cut: 10,
                        choice: bound,
                        ..q
                    },
                    f,
                    f,
                )?
                .selected
                .is_some_and(|v| v.position == 10),
        )?;
        let empty = Scan::Changes {
            key: q.key,
            recorded: false,
            lo: 0,
            hi: 4,
        };
        let before = pages_of(
            r,
            Request {
                cut: 9,
                query: empty,
                ..scan
            },
            f,
            &[],
        )?;
        let correction = facts[18 * KEYS];
        let after = pages_of(
            r,
            Request {
                cut: 10,
                query: empty,
                ..scan
            },
            f,
            &[correction],
        )?;
        require("empty_changes", before.1 == 9 && after.1 == 10)?;
    }
    if shape == "Gaps" {
        for cut in [13, 14] {
            if r.point(Query { cut, ..q }, f, f)?.state != State::Deleted {
                return Err("delete frontier regressed before restore".into());
            }
        }
        let hidden = r.point(Query { cut: 12, ..q }, f, f)?;
        require(
            "delete",
            hidden.state == State::Deleted && !hidden.hit() && hidden.payload.is_none(),
        )?;
        require(
            "restore",
            r.point(Query { cut: 15, ..q }, f, f)?.state == State::Live,
        )?;
    }
    Ok(held)
}

pub(super) fn exercise(
    path: &Path,
    shape: &str,
    layout: &str,
    facts: &[Fact],
    fence: Fence,
) -> Result<Value> {
    let mut r = Reader::new(path, layout, fence.anchor, false)?;
    let mut versions = BTreeSet::new();
    let mut fingerprint = vec![];
    let mut transactions = 0;
    let mut pages = 0;
    let mut examined = 0;
    let mut exact = 0;
    for branch in 0..3 {
        let replay = pages::replay(&mut r, branch, 18, fence)?;
        for (i, rows) in replay.iter().enumerate() {
            let expected: Vec<_> = facts
                .iter()
                .copied()
                .filter(|v| v.visible(branch, 18) && v.position as usize == i + 1)
                .collect();
            if *rows != expected {
                return Err("feed missing a transaction member".into());
            }
            transactions += 1;
            versions.extend(rows.iter().map(|r| r.version));
            fingerprint.push(digest_of(rows)?);
        }
    }
    if versions.len() != 576 {
        return Err("wrong immutable identity count".into());
    }
    let feed = r.meter;
    r.meter = Meter::default();
    for (k, head) in facts.iter().take(KEYS).enumerate() {
        for band in 0usize..4 {
            let branch = band.saturating_sub(1) as u8;
            let family = temporal::source(shape, k, band)?;
            for slot in 0..9 {
                let v = facts[(band * 9 + slot) * KEYS + k];
                for page in 0..edge::PAGES {
                    let query = Query {
                        key: head.key,
                        branch,
                        cut: 18,
                        choice: Choice::Exact(v.version),
                        page,
                    };
                    let answer = r.point(query, fence, fence)?;
                    if answer.selected != Some(v)
                        || answer.payload.as_deref()
                            != (!v.deleted).then(|| family.page(slot, page))
                    {
                        return Err("on-disk version differs from reference".into());
                    }
                    exact += 1;
                }
            }
        }
    }
    let exact_cost = r.meter;
    r.meter = Meter::default();
    for branch in 0..3 {
        for cut in [0, 9, 10, 12, 15, 18] {
            let request = |query| Request {
                branch,
                cut,
                page: 1,
                query,
            };
            for v in &facts[..KEYS] {
                let key = v.key;
                for scan in [
                    Scan::All { key },
                    Scan::Changes {
                        key,
                        lo: 3,
                        hi: 14,
                        recorded: false,
                    },
                    Scan::Changes {
                        key,
                        lo: 3,
                        hi: 14,
                        recorded: true,
                    },
                ] {
                    let items: Vec<_> = facts
                        .iter()
                        .copied()
                        .filter(|v| {
                            v.key == key
                                && v.visible(branch, cut)
                                && match scan {
                                    Scan::Changes { recorded, .. } => {
                                        (3..14).contains(&if recorded {
                                            v.position as i64
                                        } else {
                                            v.effective
                                        })
                                    }
                                    _ => true,
                                }
                        })
                        .collect();
                    let (n, m) = pages_of(&mut r, request(scan), fence, &items)?;
                    pages += n;
                    examined += m;
                    fingerprint.push(digest_of(&items)?);
                }
            }
            for choice in [Choice::Latest, Choice::Effective(3), Choice::Effective(17)] {
                let items: Vec<_> = facts[..KEYS]
                    .iter()
                    .filter_map(|v| temporal::reference(facts, v.key, branch, cut, choice))
                    .filter(|v| !v.deleted)
                    .collect();
                let query = Scan::Keys {
                    first: 0,
                    last: facts[KEYS - 1].key + 2,
                    choice,
                    literal: false,
                };
                let (n, m) = pages_of(&mut r, request(query), fence, &items)?;
                pages += n;
                examined += m;
                fingerprint.push(digest_of(&items)?);
            }
        }
    }
    let range = r.meter;
    r.meter = Meter::default();
    let held = controls(&mut r, shape, facts, fence)?;
    Ok(
        json!({"answers":digest_of(&fingerprint)?,"transactions":transactions,"feed":feed,"exact":exact,
        "exact_cost":exact_cost,"pages":pages,"examined":examined,"range":range,"controls":held,"control_io":r.meter}),
    )
}
