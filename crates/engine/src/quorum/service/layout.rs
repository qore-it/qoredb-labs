use super::*;

/// Independent switches for the bounded Complete-voter experiment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuorumLayout {
    pub slices: bool,
    pub joined: bool,
}

impl<N: Network> Leader<N> {
    pub fn elect_layout(
        config: Config,
        term: u64,
        network: N,
        layout: QuorumLayout,
    ) -> Result<Self> {
        if config.design != Design::Complete {
            return Err(Failure::Invalid);
        }
        let mut leader = Self::elect(config, term, network)?;
        leader.layout = layout;
        Ok(leader)
    }

    pub(super) fn granted_view(&self, actor: u32, branch: u32) -> Result<View> {
        if self.uncertain {
            return Err(Failure::Unknown);
        }
        let nonce = {
            let mut counter = self.view_nonce.lock().map_err(|_| Failure::Unavailable)?;
            *counter = counter.checked_add(1).ok_or(Failure::Limit)?;
            *counter
        };
        let mut agreed = None;
        for (member, reply) in
            self.round(ALL, Call::Grant(self.head.clone(), actor, branch, nonce))?
        {
            let Value::Granted(status, owner, ticket, view) = reply else {
                return Err(Failure::Corrupt);
            };
            if ticket != nonce
                || owner != actor
                || status.member != member
                || status.config != self.config
                || status.term != self.term
                || status.head != self.head
                || status.accepted.is_some()
                || status.sealed()
                || view.branch != branch
                || view.policy != self.head.policy
                || view.cut.domain != self.config.domain
                || view.cut.through != self.head.slot
                || agreed.as_ref().is_some_and(|v| v != &view)
            {
                return Err(Failure::Corrupt);
            }
            agreed = Some(view);
        }
        agreed.ok_or(Failure::NoQuorum)
    }
}
