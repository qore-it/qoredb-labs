use super::*;
use indexed::{Image, Serving, Stamp, online::Live};

impl Replica {
    pub fn native_queries(&self) -> Option<u64> {
        self.online
            .as_ref()
            .filter(|i| i.mode.policy().is_some())
            .map(|i| i.queries)
    }

    pub(super) fn page_current(
        &mut self,
        actor: u32,
        v: &View,
        q: &Query,
        c: Option<&Cursor>,
        limit: usize,
    ) -> Result<Page<Hit>> {
        if c.is_none()
            && (1..=64).contains(&limit)
            && q.select == Select::Latest
            && q.text.is_some()
            && q.start < q.end
            && let Some(index) = &mut self.online
            && index.mode.policy().is_some()
            && index.covers(&self.state, actor, v)
        {
            self.view.authorize_indexed(actor, v)?;
            if let Some(page) = index.rank(v, q, limit)? {
                return Ok(page);
            }
        }
        Ok(self.view.page(actor, v, q, c, limit)?)
    }

    /// Start at genesis. Unsupported writes retire this optional projection.
    pub fn enable_online_index(&mut self, mode: Serving) -> Result<()> {
        if self.failed || self.online.is_some() || !self.closure.carry() {
            return Err(Failure::Invalid);
        }
        self.online = Some(Box::new(Live::new(&self.state, mode)?));
        Ok(())
    }

    /// Compare an independently reconstructed image without returning payload.
    pub fn audit_online_index(&self, image: &Image) -> Result<Vec<Stamp>> {
        if self.failed || self.state.sealed() || self.state.accepted.is_some() {
            return Err(Failure::Stale);
        }
        self.online
            .as_ref()
            .ok_or(Failure::Unavailable)?
            .audit(image)
    }

    /// Diagnostic export of applied records. No evidence from tentative offers or votes.
    pub fn audit_construction(&self) -> Result<Vec<indexed::Construction>> {
        self.selected_native()?.construction(&self.state)
    }

    pub fn audit_terminal(&self) -> Result<Vec<u8>> {
        self.selected_native()?.terminal(&self.state)
    }

    /// Applied edit offsets, relative to the start of each input body.
    pub fn audit_fields(&self) -> Result<Vec<Vec<indexed::Field>>> {
        self.selected_native()?.audit_fields(&self.state)
    }

    fn selected_native(&self) -> Result<&Live> {
        if self.failed || self.state.sealed() || self.state.accepted.is_some() {
            return Err(Failure::Stale);
        }
        self.online.as_deref().ok_or(Failure::Unavailable)
    }

    pub(super) fn retain_index(&mut self) {
        if self
            .online
            .as_mut()
            .is_some_and(|online| !online.retain(&self.state))
        {
            self.online = None;
        }
    }

    fn project(&mut self, f: impl FnOnce(&mut Live, &Status) -> Result<()>) -> Result<()> {
        let Some(online) = &mut self.online else {
            return Ok(());
        };
        match f(online, &self.state) {
            Ok(()) => Ok(()),
            Err(Failure::Invalid | Failure::Limit | Failure::Stale) => {
                self.online = None;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    pub(super) fn stage_index(
        &mut self,
        mode: CutMode,
        name: &str,
        inputs: &[tx::Input],
        addresses: &[String],
        verified: Option<&indexed::Verified>,
    ) -> Result<()> {
        self.project(|online, state| online.stage(state, mode, name, inputs, addresses, verified))
    }

    pub(super) fn bind_index(&mut self, name: &str, batch: &Batch, tip: &Head) -> Result<()> {
        self.project(|online, state| online.bind(state, name, batch, tip))
    }

    pub(super) fn learn_indexed(&mut self, tip: Head, votes: [u8; 2]) -> Result<Value> {
        let result = self.learn_run(tip, votes)?;
        if let Value::Closed(head, receipts) = &result {
            self.project(|online, state| online.activate(state, votes, head, receipts))?;
        }
        Ok(result)
    }

    pub(super) fn point_source(
        &mut self,
        actor: u32,
        v: &View,
        key: u8,
        sel: Select,
    ) -> Result<Option<&mut Live>> {
        if key != 255
            && matches!(sel, Select::Latest | Select::Effective(_))
            && let Some(index) = &mut self.online
            && index.covers(&self.state, actor, v)
        {
            self.view.authorize_indexed(actor, v)?;
            return Ok(Some(index));
        }
        Ok(None)
    }

    pub(super) fn observe_current(
        &mut self,
        actor: u32,
        v: &View,
        key: u8,
        sel: Select,
    ) -> Result<Point> {
        if let Some(index) = self.point_source(actor, v, key, sel)? {
            return index.point(v, key, sel);
        }
        Ok(self.view.tx_point(actor, v, key, sel)?)
    }

    pub(super) fn read_current(
        &mut self,
        actor: u32,
        v: &View,
        key: u8,
        sel: Select,
    ) -> Result<Point> {
        if let Some(index) = self.point_source(actor, v, key, sel)? {
            return index.point(v, key, sel);
        }
        Ok(self.view.point(actor, v, key, sel)?)
    }

    pub(super) fn follow_source(
        &mut self,
        actor: u32,
        prior: &View,
        next: &View,
        limit: usize,
    ) -> Result<Option<&mut Live>> {
        if limit == MAX_TAIL as usize
            && prior.branch == next.branch
            && prior.cut.checkpoint <= next.cut.checkpoint
            && prior.cut.through.checked_add(MAX_TAIL) == Some(next.cut.through)
            && let Some(index) = &mut self.online
            && index.covers(&self.state, actor, next)
        {
            self.view.authorize_indexed(actor, prior)?;
            self.view.authorize_indexed(actor, next)?;
            return Ok(Some(index));
        }
        Ok(None)
    }

    pub(super) fn follow_current(
        &mut self,
        actor: u32,
        prior: &View,
        next: &View,
        limit: usize,
    ) -> Result<Page<Delivery>> {
        if let Some(index) = self.follow_source(actor, prior, next, limit)? {
            return index.follow(prior, next);
        }
        Ok(self.view.follow(actor, prior, next, limit)?)
    }
}
