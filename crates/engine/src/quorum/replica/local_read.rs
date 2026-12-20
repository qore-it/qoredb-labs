use super::*;
use std::time::Instant;

impl Packet {
    pub fn is_read(&self) -> bool {
        matches!(self.call, Call::Read(..) | Call::Observe(..))
    }
}

impl Replica {
    pub(super) fn check_target(&self, packet: &Packet) -> Result<()> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        if self.state.sealed()
            || self.state.member >= 3
            || packet.config != self.state.config
            || packet.member != self.state.member
            || packet.term == 0
            || (!matches!(packet.call, Call::Promise) && packet.term != self.state.term)
        {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    pub(super) fn reset_exchange(&mut self) {
        self.last_vote = None;
        self.last_check = None;
        self.cut_work = CutWork::default();
        self.waves.last = None;
    }

    pub(super) fn finish_exchange(&mut self, value: Result<Value>) -> Response {
        self.retain_index();
        if matches!(value, Err(Failure::Unknown | Failure::Corrupt)) {
            self.failed = true;
        }
        Response {
            member: self.state.member,
            term: self.state.term,
            config: self.state.config,
            value,
        }
    }

    fn selected_wire(&mut self, packet: &Packet) -> Result<Option<(String, Instant)>> {
        if !self
            .online
            .as_ref()
            .is_some_and(|l| l.mode == indexed::Serving::Fields)
        {
            return Ok(None);
        }
        self.check_target(packet)?;
        match &packet.call {
            Call::Observe(head, actor, v, k, s) | Call::Read(head, actor, Read::Point(v, k, s)) => {
                self.serving(head)?;
                self.point_source(*actor, v, *k, *s)?
                    .map(|index| index.point_wire(packet, v, *k, *s))
                    .transpose()
            }
            Call::Read(head, actor, Read::Follow(prior, next, limit)) => {
                self.serving(head)?;
                self.follow_source(*actor, prior, next, *limit)?
                    .map(|index| index.follow_wire(packet, prior, next))
                    .transpose()
            }
            _ => Ok(None),
        }
    }

    /// Trusted peer transport only. The leader still performs its own current-term barrier.
    pub fn read_wire(&mut self, packet: Packet) -> Result<(String, Instant)> {
        if !packet.is_read() {
            return Err(Failure::Invalid);
        }
        self.reset_exchange();
        let value = match self.selected_wire(&packet) {
            Ok(Some(reply)) => {
                self.retain_index();
                return Ok(reply);
            }
            Ok(None) => self.dispatch(packet),
            Err(e) => Err(e),
        };
        let response = self.finish_exchange(value);
        let selected = Instant::now();
        Ok((encode(&response)?, selected))
    }
}
