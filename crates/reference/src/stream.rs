//! Bounded consumption. Only a successfully handled page advances the resume point.
use crate::{Result, checked};
use qoredb::{
    handoff::branches::{Cursor, Delivery, View},
    quorum::{Answer, Leader, Network, Read},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Next {
    First,
    Continue(Cursor),
    Follow(View),
    Drained,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subscription {
    actor: u32,
    view: View,
    next: Next,
}

impl Subscription {
    pub fn new(actor: u32, view: View) -> Self {
        Self {
            actor,
            view,
            next: Next::First,
        }
    }
    pub fn drained(&self) -> bool {
        self.next == Next::Drained
    }
    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn follow(&mut self, to: View) -> Result<()> {
        if !self.drained()
            || self.view.branch != to.branch
            || self.view.policy != to.policy
            || self.view.cut.domain != to.cut.domain
            || self.view.cut.through > to.cut.through
        {
            return Err("cannot advance an incomplete or changed subscription".into());
        }
        self.next = Next::Follow(std::mem::replace(&mut self.view, to));
        Ok(())
    }

    /// Empty pages must also be acknowledged: the limit counts positions, not matches.
    pub fn consume<N: Network>(
        &mut self,
        source: &Leader<N>,
        authenticated_actor: u32,
        limit: usize,
        accept: impl FnOnce(&[Delivery]) -> Result<()>,
    ) -> Result<()> {
        if authenticated_actor != self.actor {
            return Err("subscription belongs to another actor".into());
        }
        let query = match &self.next {
            Next::First => Read::Feed(self.view.clone(), None, limit),
            Next::Continue(c) => Read::Feed(self.view.clone(), Some(c.clone()), limit),
            Next::Follow(v) => Read::Follow(v.clone(), self.view.clone(), limit),
            Next::Drained => return Err("already drained".into()),
        };
        let Answer::Feed(page) = checked(source.read(self.actor, query))? else {
            return Err("not a feed".into());
        };
        if page.view != self.view
            || page.items.len() > limit
            || page
                .items
                .windows(2)
                .any(|p| p[0].position >= p[1].position)
            || page.items.iter().any(|d| {
                d.position > self.view.cut.through
                    || d.changes.is_empty()
                    || d.changes
                        .iter()
                        .enumerate()
                        .any(|(i, f)| f.id.transaction != d.position || f.id.ordinal as usize != i)
            })
        {
            return Err("incomplete or misplaced transaction".into());
        }
        accept(&page.items)?;
        self.next = page.next.map_or(Next::Drained, Next::Continue);
        Ok(())
    }
}
