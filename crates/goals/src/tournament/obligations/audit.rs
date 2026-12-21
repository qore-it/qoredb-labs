use super::{
    graph::{Graph, Op::*},
    *,
};

/// Check required producers and reachability independently of the scheduler and prices.
pub(super) fn verify(g: &Graph, p: Plan, lanes: u8, parallel: bool) -> Result<()> {
    ensure(
        (1..=2).contains(&lanes) && (1..=63).contains(&g.nodes.len()),
        "invalid graph size or lane count",
    )?;
    let mut ancestors = [0u64; 64];
    let mut ops = vec![];
    for (i, node) in g.nodes.iter().enumerate() {
        ensure(
            !ops.contains(&node.op) && (i == 0) == node.after.is_empty(),
            "duplicate or disconnected work",
        )?;
        ops.push(node.op);
        for &parent in &node.after {
            ensure(parent < i, "edge not in causal order")?;
            ancestors[i] |= ancestors[parent] | (1 << parent);
        }
    }
    let find = |op| {
        ops.iter()
            .position(|&v| v == op)
            .ok_or_else(|| GoalError::Invalid(format!("missing {op:?}")))
    };
    let precedes = |a, b| -> Result<bool> { Ok(ancestors[find(b)?] & (1 << find(a)?) != 0) };
    let edge = |a, b| ensure(precedes(a, b)?, "missing obligation dependency");
    let required = [
        PriorReads,
        Caller,
        Setup,
        Transfer,
        VerifyTransfer,
        InstallParent,
        Transport,
        Wire,
        Canonical,
        SelectOrder,
        BindEvidence,
        PublishTurn,
        BindDirectory,
        Apply,
        Learn,
        Acknowledge,
        CurrentReads,
        Deliver,
        ExactRetry,
        NativeHistory,
        Observe,
        Terminal,
        Support,
    ];
    for pair in required.windows(2) {
        edge(pair[0], pair[1])?;
    }
    let mut covers = required.to_vec();
    let vote = Vote(p.seal);
    covers.extend([vote, Validate(0), Validate(1)]);
    edge(PublishTurn, vote)?;
    edge(vote, BindDirectory)?;
    for i in 0..2 {
        edge(PublishTurn, Validate(i))?;
        edge(Validate(i), BindDirectory)?;
        ensure(
            precedes(Validate(i), vote)? == (!parallel || p.seal != Seal::Inputs)
                && !precedes(vote, Validate(i))?,
            "unearned validation overlap",
        )?;
    }
    ensure(
        precedes(Validate(0), Validate(1))? == (lanes == 1) && !precedes(Validate(1), Validate(0))?,
        "incorrect validator resource order",
    )?;
    if !p.fold {
        covers.push(Offer);
        edge(Canonical, Offer)?;
        edge(Offer, SelectOrder)?;
    }
    if p.seal == Seal::Inputs {
        covers.extend([ReplayInput, ReadBack]);
        edge(VerifyTransfer, ReplayInput)?;
        edge(ReplayInput, InstallParent)?;
        for parent in [vote, Validate(0), Validate(1)] {
            edge(parent, ReadBack)?;
        }
        edge(ReadBack, BindDirectory)?;
    }
    if p.seal == Seal::Effects {
        covers.extend([PrepareImages, CloseOwners, ProtectEffects]);
        for v in 0..2 {
            edge(Validate(v), PrepareImages)?;
        }
        edge(PrepareImages, CloseOwners)?;
        edge(CloseOwners, ProtectEffects)?;
        edge(ProtectEffects, vote)?;
    }
    if p.fields {
        covers.push(FieldAccess);
        edge(CurrentReads, FieldAccess)?;
        edge(FieldAccess, Deliver)?;
    } else if p.seal != Seal::Effects {
        covers.push(Materialize);
        edge(BindDirectory, Materialize)?;
        edge(Materialize, Apply)?;
    } else {
        edge(PrepareImages, Apply)?;
    }
    let sides = p
        .lanes
        .iter()
        .enumerate()
        .filter(|(_, l)| l.gap == Repair::Replay)
        .fold(0, |bits, (i, _)| bits | (1 << i));
    if sides != 0 {
        for voter in 0..2 {
            covers.push(Journal { voter, sides });
        }
    }
    if p.lanes.iter().any(|l| l.source == Source::Symbol) {
        covers.extend([Compile, Template]);
        edge(Canonical, Compile)?;
        edge(Compile, Template)?;
    }
    if p.lanes.iter().any(|l| l.source == Source::Pull) {
        covers.push(Pull);
        edge(SelectOrder, Pull)?;
    }
    for (n, l) in p.lanes.iter().enumerate() {
        let i = n as u8;
        let fact = Fact(i, l.source);
        covers.push(fact);
        edge(Canonical, fact)?;
        edge(fact, BindEvidence)?;
        if matches!(l.source, Source::Early | Source::Symbol) {
            edge(fact, SelectOrder)?;
        } else {
            edge(SelectOrder, fact)?;
        }
        if l.source == Source::Pull {
            edge(Pull, fact)?;
        }
        if l.source == Source::Symbol {
            edge(Template, fact)?;
        }
        if l.gap == Repair::Shadow {
            covers.push(Shadow(i));
            edge(InstallParent, Shadow(i))?;
            edge(Shadow(i), fact)?;
        }
        if l.gap == Repair::Replay {
            for voter in 0..2 {
                let scan = Journal { voter, sides };
                edge(InstallParent, scan)?;
                edge(scan, fact)?;
            }
        }
    }
    ensure(
        ops.len() == covers.len() && covers.iter().all(|op| ops.contains(op)),
        "extra, missing or wrongly shared work",
    )?;
    // Only the two validation lanes and the input vote may be unordered.
    for (i, &a) in ops.iter().enumerate() {
        for &b in &ops[i + 1..] {
            if !matches!(
                (a, b),
                (Validate(_), Validate(_) | Vote(_)) | (Vote(_), Validate(_))
            ) {
                edge(a, b)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn obligations_cannot_be_erased_or_shared_out_of_scope() {
        for code in [
            [0, 0, 0, 1, 2, 2, 3, 3],
            [1, 0, 1, 1, 3, 3, 4, 4],
            [2, 1, 0, 0, 1, 1, 3, 3],
        ] {
            let p = parse(code).unwrap();
            let g = Graph::compile(p, 2, true).unwrap();
            for i in 0..g.nodes.len() {
                let mut bad = g.clone();
                bad.nodes.remove(i);
                assert!(verify(&bad, p, 2, true).is_err());
            }
            let mut bad = g.clone();
            let ack = bad.nodes.iter_mut().find(|n| n.op == Acknowledge).unwrap();
            ack.after = vec![0];
            assert!(verify(&bad, p, 2, true).is_err());
            if p.seal == Seal::Inputs {
                assert!(verify(&g, p, 2, false).is_err());
            }
            let mut bad = g.clone();
            if let Some(scan) = bad
                .nodes
                .iter_mut()
                .find(|n| matches!(n.op, Journal { .. }))
            {
                scan.op = Journal { voter: 1, sides: 1 };
                assert!(verify(&bad, p, 2, true).is_err());
            }
        }
    }
}
