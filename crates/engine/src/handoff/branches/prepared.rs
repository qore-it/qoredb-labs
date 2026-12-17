use super::*;
use crate::handoff::{Call, Node, suffix::Tail};

/// The ordinary checked serving suffix, held outside the readable publisher.
pub(crate) struct Draft {
    parent: Pin,
    state: State,
    tail: Tail,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image<'a> {
    parent: Pin,
    state: State,
    rows: std::borrow::Cow<'a, [crate::CommitRequest]>,
    objects: [Vec<String>; 2],
}

impl Draft {
    pub(crate) fn image(&self) -> Result<String> {
        let keys = self
            .tail
            .objects
            .each_ref()
            .map(|lane| lane.iter().map(|o| digest(o)).collect());
        Ok(encode(&Image {
            parent: self.parent.clone(),
            state: self.state.clone(),
            rows: std::borrow::Cow::Borrowed(&self.tail.rows),
            objects: keys,
        })?)
    }

    pub(crate) fn objects(&self) -> &[Vec<String>; 2] {
        &self.tail.objects
    }
}

impl<T: Transport> BranchStore<T> {
    pub(crate) fn transport(&self) -> &T {
        &self.publisher.transport
    }

    pub(crate) fn draft(
        &mut self,
        commands: &[(u32, &Request, &str)],
    ) -> Result<(Draft, Vec<Receipt>)> {
        self.draft_with(commands, None)
    }

    pub(crate) fn draft_with(
        &mut self,
        commands: &[(u32, &Request, &str)],
        permit: Option<tx::Permit>,
    ) -> Result<(Draft, Vec<Receipt>)> {
        if self.pending() != 0
            || commands.is_empty()
            || commands
                .iter()
                .any(|(_, r, _)| !matches!(r.action, Action::Checked(_)))
        {
            return Err(Error::Invalid);
        }
        let p = &mut self.publisher;
        let original = p.tail.take().ok_or(Error::Invalid)?;
        p.tail = Some(Tail::new(original.base));
        let prior = p.state.clone();
        let heat = self.heat.clone();
        let built = match permit {
            Some(proof) => proof.apply(self, commands),
            None => commands
                .iter()
                .map(|&(actor, request, tag)| self.apply_replicated(actor, request, tag))
                .collect::<Result<Vec<_>>>(),
        };
        self.heat = heat;
        let p = &mut self.publisher;
        let state = std::mem::replace(&mut p.state, prior);
        let tail = p.tail.replace(original).ok_or(Error::Gap)?;
        let receipts = built?;
        if tail.rows.len() != commands.len() {
            return Err(Error::Gap);
        }
        Ok((
            Draft {
                parent: p.pin(),
                state,
                tail,
            },
            receipts,
        ))
    }

    pub(crate) fn activate(&mut self, draft: Draft) -> Result<()> {
        let p = &mut self.publisher;
        let live = p.tail.as_ref().ok_or(Error::Gap)?;
        if draft.parent != p.pin()
            || !live.rows.is_empty()
            || live.base != draft.tail.base
            || draft.tail.rows.is_empty()
            || draft.tail.rows.len() as u64 > super::super::MAX_REPLAY
            || draft
                .parent
                .through
                .checked_add(draft.tail.rows.len() as u64)
                != Some(draft.state.pin.through)
        {
            return Err(Error::Stale);
        }
        p.state = draft.state;
        p.tail = Some(draft.tail);
        self.heat.clear();
        Ok(())
    }

    /// Only called with an image key from a learned certificate.
    pub(crate) fn recover_image(&mut self, key: &str) -> Result<()> {
        let get = |node, key: String| {
            self.publisher
                .transport
                .exchange(node, Call::Get { key })
                .map_err(Fault::from)
        };
        let bytes = get(Node::B, key.into())?;
        if digest(&bytes) != key {
            return Err(Error::Gap);
        }
        let image: Image<'_> = parse(&bytes)?;
        let mut tail = Tail::new(self.publisher.tail.as_ref().ok_or(Error::Gap)?.base);
        for (lane, nodes) in image.objects.into_iter().enumerate() {
            let node = if lane == 0 { Node::A } else { Node::B };
            for id in nodes {
                let value = get(node, id.clone())?;
                if digest(&value) != id {
                    return Err(Error::Gap);
                }
                tail.objects[lane].push(value);
            }
        }
        tail.rows = image.rows.into_owned();
        self.activate(Draft {
            parent: image.parent,
            state: image.state,
            tail,
        })
    }
}
