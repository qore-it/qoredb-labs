use super::*;

#[derive(Debug, Clone, Copy, Serialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Op {
    Caller,
    PriorReads,
    Setup,
    Transfer,
    VerifyTransfer,
    ReplayInput,
    InstallParent,
    Transport,
    Wire,
    Canonical,
    Offer,
    Fact(u8, Source),
    Shadow(u8),
    Journal { voter: u8, sides: u8 },
    Pull,
    Compile,
    Template,
    BindEvidence,
    PublishTurn,
    SelectOrder,
    Validate(u8),
    PrepareImages,
    CloseOwners,
    ProtectEffects,
    Vote(Seal),
    ReadBack,
    BindDirectory,
    Materialize,
    Apply,
    Learn,
    Acknowledge,
    CurrentReads,
    FieldAccess,
    Deliver,
    ExactRetry,
    NativeHistory,
    Observe,
    Terminal,
    Support,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Node {
    pub op: Op,
    pub after: Vec<usize>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub(super) struct Graph {
    pub nodes: Vec<Node>,
}

impl Op {
    pub fn units(self) -> u64 {
        match self {
            Self::Fact(_, source) if source != Source::Replica => 1,
            Self::Shadow(_) | Self::Vote(Seal::Inputs) => 1,
            Self::PrepareImages => 4,
            _ => 0,
        }
    }
}

impl Graph {
    fn push(&mut self, op: Op, after: Vec<usize>) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node { op, after });
        id
    }
    fn then(&mut self, op: Op) -> usize {
        self.push(op, self.nodes.len().checked_sub(1).into_iter().collect())
    }

    pub fn compile(p: Plan, lanes: u8, parallel: bool) -> Result<Self> {
        use Op::*;
        let mut g = Self::default();
        for op in [PriorReads, Caller, Setup, Transfer, VerifyTransfer] {
            g.then(op);
        }
        if p.seal == Seal::Inputs {
            g.then(ReplayInput);
        }
        for op in [InstallParent, Transport, Wire, Canonical] {
            g.then(op);
        }
        if !p.fold {
            g.then(Offer);
        }
        let mut replay = 0;
        for (side, lane) in p.lanes.iter().enumerate() {
            if lane.gap == Repair::Replay {
                replay |= 1 << side;
            }
            if lane.gap == Repair::Shadow {
                g.then(Shadow(side as u8));
            }
        }
        if replay != 0 {
            for voter in 0..2 {
                g.then(Journal {
                    voter,
                    sides: replay,
                });
            }
        }
        if p.lanes.iter().any(|l| l.source == Source::Symbol) {
            g.then(Compile);
            g.then(Template);
        }
        for (i, l) in p.lanes.iter().enumerate() {
            if matches!(l.source, Source::Early | Source::Symbol) {
                g.then(Fact(i as u8, l.source));
            }
        }
        g.then(SelectOrder);
        if p.lanes.iter().any(|l| l.source == Source::Pull) {
            g.then(Pull);
        }
        for (i, l) in p.lanes.iter().enumerate() {
            if !matches!(l.source, Source::Early | Source::Symbol) {
                g.then(Fact(i as u8, l.source));
            }
        }
        g.then(BindEvidence);
        let bound = g.then(PublishTurn);
        let a = g.then(Validate(0));
        let b = g.push(Validate(1), vec![if lanes == 1 { a } else { bound }]);
        let mut join = if lanes == 1 { vec![b] } else { vec![a, b] };
        if p.seal == Seal::Effects {
            g.push(PrepareImages, join);
            g.then(CloseOwners);
            join = vec![g.then(ProtectEffects)];
        }
        if p.seal == Seal::Inputs {
            let deps = if parallel { vec![bound] } else { join.clone() };
            let vote = g.push(Vote(p.seal), deps);
            join.push(vote);
            g.push(ReadBack, join);
        } else {
            g.push(Vote(p.seal), join);
        }
        g.then(BindDirectory);
        if !p.fields && p.seal != Seal::Effects {
            g.then(Materialize);
        }
        for op in [Apply, Learn, Acknowledge, CurrentReads] {
            g.then(op);
        }
        if p.fields {
            g.then(FieldAccess);
        }
        for op in [
            Deliver,
            ExactRetry,
            NativeHistory,
            Observe,
            Terminal,
            Support,
        ] {
            g.then(op);
        }
        audit::verify(&g, p, lanes, parallel)?;
        Ok(g)
    }

    pub fn wire(&self) -> u64 {
        self.nodes.iter().map(|n| n.op.units()).sum::<u64>() * 256
    }
}
