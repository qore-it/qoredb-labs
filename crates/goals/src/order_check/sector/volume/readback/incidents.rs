use super::*;
use trial::Fault::*;

pub(super) fn verify(arm: &trial::Arm, x: &Layout, state: &mut State) -> Result<Vec<Value>> {
    let expected = if arm.kind == Pinned {
        trial::FAULTS.as_slice()
    } else {
        &[]
    };
    require(
        arm.incidents.len() == expected.len(),
        "readback incident: count",
    )?;
    let mut out = vec![];
    for (e, &fault) in arm.incidents.iter().zip(expected) {
        let ticket = matches!(fault, Standby | Donor | Revoke);
        let changed = matches!(fault, Standby | Donor);
        let mut phases = vec!["Reading", "Staged"];
        let mut selector = [0, 4096];
        let mut pending = None;
        if fault == Staged {
            let mut next = State {
                number: state.number,
                banks: state.banks,
                masks: state.masks,
            };
            next.advance(0, 1);
            pending = Some(sha256_hex(&x.page(&next)));
        } else {
            state.advance(0, 1);
            phases.extend(["Draining", "Locked", "Published"]);
            if fault != Published {
                phases.push("Serving");
            }
            selector = [8192, 4096];
        }
        if ticket {
            phases.push("Answered");
        }
        phases.push("Release");
        if !changed {
            phases.push("Checked");
        }
        let old = match fault {
            Staged => x.answer(0),
            Published => refusal("Unavailable"),
            _ => refusal("Stale"),
        };
        let current = match fault {
            Published => refusal("Unavailable"),
            Serving | Donor => refusal("Stale"),
            _ => x.answer(0),
        };
        let retry = match fault {
            Standby => Some("Unavailable"),
            Donor | Revoke => Some("Stale"),
            _ => None,
        };
        require(
            e.fault == fault
                && e.trace.iter().map(|p| p.0.as_str()).eq(phases)
                && e.trace.iter().all(|p| CLOCK.contains(&p.1))
                && e.trace.windows(2).all(|p| p[0].1 < p[1].1)
                && e.io == [pair::charge(x, 1), pair::charge(x, 2), selector]
                && e.first == if ticket { "Selected" } else { "Unavailable" }
                && e.peer == if changed { "Stale" } else { "Prepared" }
                && e.retry.as_deref() == retry
                && e.selected == sha256_hex(&x.page(state))
                && e.next == pending
                && e.old == old
                && e.current == current
                && e.stale_ticket.as_deref() == ticket.then_some("Stale")
                && e.wrong_pin
                && e.expired == refusal("Stale")
                && e.blocked
                && e.recovered == 6
                && e.restored == x.answer(0),
            "readback incident: interleaving, validation, grant or recovery",
        )?;
        out.push(json!({"fault":fault,"first":e.first,"peer":e.peer,"retry":e.retry,"io":e.io,"selected":e.selected,"recovered":e.recovered}));
    }
    Ok(out)
}
