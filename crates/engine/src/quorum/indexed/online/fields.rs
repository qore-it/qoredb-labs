use super::*;
use crate::VersionId;
use branches::Document;
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize)]
pub struct Field {
    group: u8,
    ordinal: u8,
    key: u8,
    time: i64,
    start: u16,
    len: u16,
    digest: [u8; 32],
}

const _: () = assert!(size_of::<Field>() == 48);

impl Field {
    fn stamp(&self, id: u64, edit: &[u8]) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(b"Q73E");
        hash.update(id.to_be_bytes());
        hash.update([self.group, self.ordinal, self.key]);
        hash.update(self.time.to_be_bytes());
        hash.update(self.start.to_be_bytes());
        hash.update(self.len.to_be_bytes());
        hash.update(edit);
        hash.finalize().into()
    }

    fn route(&self) -> Key {
        Key(self.key, self.time, self.group.into(), self.ordinal.into())
    }

    fn read<'a>(&self, r: &'a Bound) -> Result<Pick<'a>> {
        let i = usize::from(self.group);
        let Entry(id, base, len, _, verdict) = r.index.requests.get(i).ok_or(Failure::Corrupt)?;
        let at = usize::from(self.start);
        let end = at + usize::from(self.len);
        require(
            *verdict == Verdict::Committed
                && at >= *base
                && base.checked_add(*len).is_some_and(|limit| end <= limit)
                && r.index.keys.binary_search(&self.route()).is_ok(),
        )?;
        let bytes = r.bytes.get(PAGE + at..PAGE + end).ok_or(Failure::Corrupt)?;
        require(self.stamp(*id, bytes) == self.digest)?;
        Ok(Pick {
            key: self.key,
            time: self.time,
            id: VersionId {
                transaction: r.index.parent.slot + i as u64 + 1,
                ordinal: self.ordinal.into(),
            },
            raw: std::str::from_utf8(bytes).map_err(|_| Failure::Corrupt)?,
        })
    }
}

pub(super) fn capture(verified: &Verified, inputs: &[tx::Input]) -> Result<Vec<Field>> {
    let mut fields = Vec::with_capacity(4 * WIDTH);
    let mut base = 0;
    for (i, t) in inputs.iter().enumerate() {
        let (raw, _) = verified.input(i);
        let end = base + raw.len();
        // Verified canonical inputs end in writes. Unescaped field names cannot occur in a string.
        let (_, mut rest) = raw.split_once(",\"writes\":[").ok_or(Failure::Corrupt)?;
        for (j, w) in t.writes.iter().enumerate() {
            let prefix = if j == 0 { "{\"edit\":" } else { ",{\"edit\":" };
            rest = rest.strip_prefix(prefix).ok_or(Failure::Corrupt)?;
            let (edit, tail) = rest.split_once(",\"key\":").ok_or(Failure::Corrupt)?;
            let mut field = Field {
                group: i as u8,
                ordinal: j as u8,
                key: w.key,
                time: w.time,
                start: u16::try_from(end - rest.len()).map_err(|_| Failure::Limit)?,
                len: u16::try_from(edit.len()).map_err(|_| Failure::Limit)?,
                digest: [0; 32],
            };
            field.digest = field.stamp(t.id, edit.as_bytes());
            fields.push(field);
            rest = tail
                .strip_prefix(&format!("{},\"time\":{}}}", w.key, w.time))
                .ok_or(Failure::Corrupt)?;
        }
        require(rest == "]}")?;
        base = end;
    }
    Ok(fields)
}

pub(super) fn select(fields: &mut Vec<Field>, record: &Bound) -> Result<()> {
    fields.retain(|f| record.index.requests[usize::from(f.group)].4 == Verdict::Committed);
    let mut routes = fields.iter().map(Field::route).collect::<Vec<_>>();
    routes.sort_unstable();
    require(routes == record.index.keys)
}

pub(super) struct Pick<'a> {
    pub key: u8,
    pub id: VersionId,
    pub time: i64,
    pub raw: &'a str,
}

impl Pick<'_> {
    fn document(self) -> Result<Document> {
        Ok(Document {
            key: self.key,
            id: self.id,
            previous: None,
            time: self.time,
            edit: serde_json::from_str(self.raw).map_err(|_| Failure::Corrupt)?,
        })
    }
}

pub(super) struct Group<'a> {
    pub position: u64,
    pub request: u64,
    pub edits: Vec<Pick<'a>>,
}

pub(super) enum Selected<'a> {
    One(Option<Pick<'a>>),
    Many(Vec<Group<'a>>),
}

impl Selected<'_> {
    pub(super) fn point(self, view: &View, key: u8, select: Select) -> Result<Point> {
        let Self::One(doc) = self else {
            return Err(Failure::Corrupt);
        };
        Ok(Point {
            view: view.clone(),
            key,
            select,
            document: doc.map(Pick::document).transpose()?,
        })
    }

    pub(super) fn page(self, view: &View) -> Result<Page<Delivery>> {
        let Self::Many(groups) = self else {
            return Err(Failure::Corrupt);
        };
        let items = groups
            .into_iter()
            .map(|g| {
                Ok(Delivery {
                    branch: 0,
                    position: g.position,
                    request: g.request,
                    changes: g
                        .edits
                        .into_iter()
                        .map(Pick::document)
                        .collect::<Result<_>>()?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Page {
            view: view.clone(),
            items,
            query: None,
            next: None,
        })
    }
}

impl Live {
    pub(in crate::quorum) fn audit_fields(&self, state: &Status) -> Result<Vec<Vec<Field>>> {
        if self.mode != Serving::Fields
            || self.anchor.tip != state.head
            || self.anchor.term != state.term
            || self.accepted.is_some()
            || self.selected.is_empty()
        {
            return Err(Failure::Stale);
        }
        self.selected
            .iter()
            .map(|w| {
                let fields = w.fields.as_ref().ok_or(Failure::Corrupt)?;
                require(
                    fields.len() == w.record.index.keys.len()
                        && fields.windows(2).all(|pair| {
                            (pair[0].group, pair[0].ordinal) < (pair[1].group, pair[1].ordinal)
                        }),
                )?;
                for f in fields {
                    f.read(&w.record)?;
                }
                Ok(fields.clone())
            })
            .collect()
    }

    pub(super) fn field_point(&mut self, v: &View, key: u8, sel: Select) -> Result<Selected<'_>> {
        let route = self.keys.get(&key).copied();
        if route.is_none() {
            require(self.selected.iter().all(|w| {
                w.record
                    .index
                    .keys
                    .binary_search_by_key(&key, |k| k.0)
                    .is_err()
            }))?;
        }
        let end = self.selected.len().checked_sub(1).ok_or(Failure::Stale)?;
        let mut pick = None;
        let (at, j) = route.unwrap_or((end, 0));
        let w = self.selected.get_mut(at).ok_or(Failure::Corrupt)?;
        if route.is_some() {
            let route = w.record.index.keys.get(j).ok_or(Failure::Corrupt)?;
            require(route.0 == key)?;
            let field = w
                .fields
                .as_ref()
                .ok_or(Failure::Corrupt)?
                .iter()
                .find(|f| f.route() == *route)
                .ok_or(Failure::Corrupt)?;
            if !matches!(sel,Select::Effective(t) if field.time>t) {
                let doc = field.read(&w.record)?;
                require(doc.id.transaction <= v.cut.through)?;
                pick = Some(doc);
            }
        }
        w.stamp.points = w.stamp.points.saturating_add(1);
        w.stamp.point_bytes = w
            .stamp
            .point_bytes
            .saturating_add(pick.as_ref().map_or(0, |p| p.raw.len() as u64));
        Ok(Selected::One(pick))
    }

    pub(super) fn field_follow(&mut self, previous: &View, next: &View) -> Result<Selected<'_>> {
        let w = self.selected.last_mut().ok_or(Failure::Stale)?;
        let page = &w.record.index;
        require(previous.cut.through == page.parent.slot && next.cut.through == page.tip.slot)?;
        let fields = w.fields.as_ref().ok_or(Failure::Corrupt)?;
        require(fields.len() == page.keys.len())?;
        let mut cursor = fields.iter();
        let mut groups = vec![];
        let mut fetched = 0;
        for (i, entry) in page.requests.iter().enumerate() {
            if entry.4 != Verdict::Committed {
                continue;
            }
            let n = page.keys.iter().filter(|k| k.2 == i).count();
            require((1..=4).contains(&n))?;
            let mut edits = Vec::with_capacity(n);
            for j in 0..n {
                let f = cursor.next().ok_or(Failure::Corrupt)?;
                require(usize::from(f.group) == i && usize::from(f.ordinal) == j)?;
                let pick = f.read(&w.record)?;
                fetched += pick.raw.len() as u64;
                edits.push(pick);
            }
            groups.push(Group {
                position: page.parent.slot + i as u64 + 1,
                request: entry.0,
                edits,
            });
        }
        require(cursor.next().is_none())?;
        w.stamp.follows = w.stamp.follows.saturating_add(1);
        w.stamp.follow_bytes = w.stamp.follow_bytes.saturating_add(fetched);
        Ok(Selected::Many(groups))
    }
}
