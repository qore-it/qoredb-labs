use super::binding::{Partial, RepairAuthorization};
use super::plan::TrustedPlan;
use super::validation::{
    ExpectedPartial, check_binding, expected_partials, seal_target, validate_authority_shape,
};
use super::{RelayError, Result, Route, TARGET_ROWS, VerifiedTarget};

pub struct PartialReceiver {
    plan: TrustedPlan,
    authority: RepairAuthorization,
    route: Route,
    rotation: usize,
    expected: Vec<ExpectedPartial>,
    staged: Vec<Option<Partial>>,
    revoked: bool,
    aborted: bool,
    finished: bool,
    discarded: usize,
    partial_checks: usize,
    manifest_checks: usize,
}

impl PartialReceiver {
    pub fn new(
        plan: &TrustedPlan,
        authority: RepairAuthorization,
        route: Route,
        rotation: usize,
    ) -> Result<Self> {
        if route == Route::Direct {
            return Err(RelayError::Invalid(
                "direct route has no partial receiver".into(),
            ));
        }
        authority.matches_plan(plan)?;
        validate_authority_shape(&authority)?;
        let expected = expected_partials(&authority, route, rotation)?;
        let slots = expected.len();
        Ok(Self {
            plan: plan.clone(),
            authority,
            route,
            rotation,
            expected,
            staged: vec![None; slots],
            revoked: false,
            aborted: false,
            finished: false,
            discarded: 0,
            partial_checks: 0,
            manifest_checks: 0,
        })
    }

    pub fn accept(&mut self, partial: Partial) -> Result<()> {
        if self.revoked {
            return Err(RelayError::Revoked("receiver is revoked".into()));
        }
        if self.aborted {
            return Err(RelayError::Aborted("receiver was aborted".into()));
        }
        if self.finished {
            return Err(RelayError::Stale("receiver already finished".into()));
        }
        if partial.header.bytes != super::PACKET_BYTES {
            return Err(RelayError::Corrupt("changed partial packet width".into()));
        }
        check_binding(&self.authority, &partial.header)?;
        let index = self
            .expected
            .iter()
            .position(|expected| {
                expected.donor == partial.header.donor
                    && expected.contributors == partial.header.contributors
            })
            .ok_or_else(|| {
                RelayError::Unauthorized(
                    "partial donor or ordered contributors do not match the route".into(),
                )
            })?;
        if self.staged[index].is_some() {
            return Err(RelayError::Duplicate(format!(
                "partial {index} was already accepted"
            )));
        }
        self.partial_checks += 1;
        partial.verify()?;
        self.staged[index] = Some(partial);
        Ok(())
    }

    pub fn finish(&mut self) -> Result<VerifiedTarget> {
        if self.revoked {
            return Err(RelayError::Revoked("receiver is revoked".into()));
        }
        if self.aborted {
            return Err(RelayError::Aborted("receiver was aborted".into()));
        }
        if self.finished {
            return Err(RelayError::Stale("receiver already finished".into()));
        }
        for (index, slot) in self.staged.iter().enumerate() {
            if slot.is_none() {
                return Err(RelayError::Missing(format!("partial {index} is omitted")));
            }
        }
        let rows = match self.route {
            Route::OneCombiner => match self.staged[0].as_ref() {
                Some(partial) => partial.rows.clone(),
                None => return Err(RelayError::Missing("partial 0 is omitted".into())),
            },
            Route::SplitTwo => {
                let first = self.staged[0]
                    .as_ref()
                    .ok_or_else(|| RelayError::Missing("partial 0 is omitted".into()))?;
                let second = self.staged[1]
                    .as_ref()
                    .ok_or_else(|| RelayError::Missing("partial 1 is omitted".into()))?;
                let mut combined = first.rows.clone();
                for (destination, source) in combined.iter_mut().zip(&second.rows) {
                    for (byte, value) in destination.iter_mut().zip(source) {
                        *byte ^= *value;
                    }
                }
                combined
            }
            Route::Direct => {
                return Err(RelayError::Invalid(
                    "direct route has no partial receiver".into(),
                ));
            }
        };
        self.manifest_checks += TARGET_ROWS;
        let target = seal_target(&self.plan, &self.authority, rows)?;
        self.finished = true;
        self.clear_staged();
        Ok(target)
    }

    pub fn abort(&mut self) {
        if !self.revoked {
            let dropped = self.clear_staged();
            self.discarded += dropped;
        }
        self.aborted = true;
    }

    pub fn revoke(&mut self) {
        if !self.revoked {
            let dropped = self.clear_staged();
            self.discarded += dropped;
        }
        self.revoked = true;
        self.finished = false;
    }

    pub fn restart(&mut self, authority: RepairAuthorization) -> Result<()> {
        if self.revoked {
            return Err(RelayError::Revoked(
                "revoked receiver cannot restart".into(),
            ));
        }
        authority.matches_plan(&self.plan)?;
        validate_authority_shape(&authority)?;
        let prior = &self.authority;
        if authority.target_node != prior.target_node
            || authority.target != prior.target
            || authority.source != prior.source
            || authority.block != prior.block
            || authority.helpers != prior.helpers
        {
            return Err(RelayError::Unauthorized(
                "restart changed repair identity".into(),
            ));
        }
        if authority.cut < prior.cut
            || (authority.generation, authority.cut, authority.attempt)
                <= (prior.generation, prior.cut, prior.attempt)
        {
            return Err(RelayError::Stale("restart needs a fresh version".into()));
        }
        let expected = expected_partials(&authority, self.route, self.rotation)?;
        let dropped = self.clear_staged();
        self.discarded += dropped;
        self.authority = authority;
        self.expected = expected;
        self.staged = vec![None; self.expected.len()];
        self.aborted = false;
        self.finished = false;
        self.partial_checks = 0;
        self.manifest_checks = 0;
        Ok(())
    }

    fn clear_staged(&mut self) -> usize {
        let count = self.staged_count();
        self.staged.fill(None);
        count
    }

    pub fn staged_count(&self) -> usize {
        self.staged.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn discarded_partials(&self) -> usize {
        self.discarded
    }

    pub fn partial_checks(&self) -> usize {
        self.partial_checks
    }

    pub fn manifest_checks(&self) -> usize {
        self.manifest_checks
    }
}
